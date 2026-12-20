"""Atomic, physically checked literal-plane batches in retained box drawings."""
from copy import deepcopy
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'sdk/python'))
from mesh import build_drawing, check_delivery_receipt
from mold._legacy import mesh_box_face_edit as edits
from mold._legacy.mesh_dimension_policy import read_saved_dimension_target
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_material_intervals import check_material_intervals
from mold._legacy.mesh_source_edit import ProgramSourceDocument

BINARY = Path(os.environ.get('MESH_TEST_BINARY', ROOT/'target/release/mesh-cli')).resolve()


def change(operand, axis, side, old, value, count=1):
    return dict(operand=operand, axis=axis, side=side, old=old, value=value, count=count)


class BoxFacesEditTests(unittest.TestCase):
    def setUp(self):
        if not BINARY.is_file():
            self.skipTest('existing release mesh-cli required')
        local = ROOT/'artifacts/local'
        local.mkdir(exist_ok=True)
        directory = tempfile.TemporaryDirectory(prefix='box-faces-edit-', dir=local)
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name)
        self.options = dict(binary=BINARY, reference=True)
        self.spec = dict(kind='box_difference',
                         boxes=[dict(min=[0, 0, 0], max=[4, 3, 1])],
                         cutters=[dict(min=[1, 1, -1], max=[2, 2, 2])],
                         tolerance=1e-6, volume_tolerance=1e-6,
                         max_triangles=2000, grid_panels=True)

    def build(self):
        return Path(build_drawing(self.spec, out=self.path/'original',
                                  **self.options)['paths']['native'])

    def edit(self, source, changes, name='edited'):
        return edits.edit_box_faces(source, changes=changes, out=self.path/name,
                                    **self.options)

    def test_coupled_planes_match_frozen_original_and_move_physical_hole(self):
        source = self.build()
        immutable = source.read_bytes()
        changes = [change('cutters', 'x', 'min', 1, 2),
                   change('cutters', 'x', 'max', 2, 3)]
        requests = deepcopy(changes)
        result = self.edit(source, changes)
        self.assertEqual(changes, requests)
        self.assertEqual(source.read_bytes(), immutable)
        with Client(BINARY, reference=True) as client:
            snapshot = ProgramSourceDocument(client).load(result['paths']['native'])
            target = read_saved_dimension_target(client, snapshot)['target']
        self.assertEqual(target['cutters'][0]['min'], [2, 1, -1])
        self.assertEqual(target['cutters'][0]['max'], [3, 2, 2])
        self.assertEqual(target['boxes'], self.spec['boxes'])
        report = check_material_intervals(result['paths']['obj'], tolerance=1e-6, probes={
            'through_hole': dict(axis='X', at=[1.5, .5], expected=[[0, 2], [3, 4]]),
            'uncut_stock': dict(axis='X', at=[.5, .5], expected=[[0, 4]])})
        self.assertTrue(report['ok'], report)
        self.assertTrue(check_delivery_receipt(result['paths']['receipt'])['ok'])
        self.assertTrue(result['verification']['submitted_export_from_second_fresh_process'])

    def test_count_original_value_and_late_invalid_change_reject_atomically(self):
        source = self.build()
        immutable = source.read_bytes()
        valid = change('cutters', 'x', 'max', 2, 2.5)
        for rejected in [change('boxes', 'x', 'max', 4, 4.5, count=2),
                         change('cutters', 'y', 'max', 99, 2.5),
                         change('cutters', 'y', 'max', 2, .5),
                         change('cutters', 'z', 'min', -1, -1+1e-12)]:
            with self.subTest(rejected=rejected), self.assertRaises(ValueError):
                self.edit(source, [valid, rejected], name='rejected')
            self.assertFalse((self.path/'rejected').exists())
            self.assertEqual(source.read_bytes(), immutable)

    def test_shared_stock_and_cutter_plane_requires_complete_batch(self):
        self.spec['cutters'][0]['max'][2] = 1
        source = self.build()
        immutable = source.read_bytes()
        stock = change('boxes', 'z', 'max', 1, 1.5)
        cutter = change('cutters', 'z', 'max', 1, 1.5)
        with self.assertRaisesRegex(ValueError, 'shared'):
            self.edit(source, [stock], name='incomplete')
        self.assertFalse((self.path/'incomplete').exists())
        result = self.edit(source, [stock, cutter])
        self.assertEqual(source.read_bytes(), immutable)
        report = check_material_intervals(result['paths']['obj'], tolerance=1e-6, probes={
            'raised_stock': dict(axis='Z', at=[.5, .5], expected=[[0, 1.5]]),
            'clear_opening': dict(axis='Z', at=[1.5, 1.5], expected=[])})
        self.assertTrue(report['ok'], report)
        self.assertTrue(check_delivery_receipt(result['paths']['receipt'])['ok'])

    def test_exterior_cutter_edit_without_material_change_rejects(self):
        source = self.build()
        immutable = source.read_bytes()
        with self.assertRaisesRegex(ValueError, 'material unchanged'):
            self.edit(source, [change('cutters', 'z', 'min', -1, -2)], name='rejected')
        self.assertFalse((self.path/'rejected').exists())
        self.assertEqual(source.read_bytes(), immutable)

    def test_revised_attribute_tamper_rejects_before_publication(self):
        source = self.build()
        immutable = source.read_bytes()
        real_patch = edits.patch_source
        def tamper(*args, **kwargs):
            check = kwargs['_check_revised']
            def checked(before, after):
                after['mesh']['face_details'][0]['corner_uvs'][0] = [.5, .25]
                return check(before, after)
            kwargs['_check_revised'] = checked
            return real_patch(*args, **kwargs)
        with patch('mold._legacy.mesh_box_face_edit.patch_source', side_effect=tamper):
            with self.assertRaisesRegex(ValueError, 'attributes'):
                self.edit(source, [change('cutters', 'x', 'max', 2, 2.5)], name='rejected')
        self.assertFalse((self.path/'rejected').exists())
        self.assertEqual(source.read_bytes(), immutable)

    def test_source_change_after_audit_rejects_before_publication(self):
        source = self.build()
        real_patch = edits.patch_source
        def race(*args, **kwargs):
            source.write_bytes(source.read_bytes()+b'\n')
            return real_patch(*args, **kwargs)
        with patch('mold._legacy.mesh_box_face_edit.patch_source', side_effect=race):
            with self.assertRaisesRegex(ValueError, 'Source changed'):
                self.edit(source, [change('cutters', 'x', 'max', 2, 2.5)], name='rejected')
        self.assertFalse((self.path/'rejected').exists())


if __name__ == '__main__':
    unittest.main()
