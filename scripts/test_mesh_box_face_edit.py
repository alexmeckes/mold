"""Physical extent, provenance and rejection checks for a retained box union."""
from copy import deepcopy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'sdk/python'))
from mesh import (ProgramDocument, build_drawing, check_delivery_receipt,
                  compare_revisions, compile_drawing, edit_box_face)
from mold._legacy.mesh_box_face_edit import _native_revised
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_material_intervals import check_material_intervals

BINARY = Path(os.environ.get('MESH_TEST_BINARY', ROOT/'target/release/mesh-cli')).resolve()


class BoxFaceEditTests(unittest.TestCase):
    def setUp(self):
        if not BINARY.is_file():
            self.skipTest('existing release mesh-cli required')
        local = ROOT/'artifacts/local'
        local.mkdir(exist_ok=True)
        directory = tempfile.TemporaryDirectory(prefix='box-face-edit-', dir=local)
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name)
        self.options = dict(binary=BINARY, reference=True)
        self.boxes = [dict(min=[0, 0, 0], max=[1, 1, 1]),
                      dict(min=[1, .25, .25], max=[2, .75, .75])]

    def spec(self):
        return dict(kind='box_union', boxes=self.boxes, tolerance=1e-6,
                    volume_tolerance=1e-6, max_triangles=1000, grid_panels=True)

    def build(self, **kwargs):
        spec = self.spec()
        return build_drawing(spec, out=self.path/'original', **kwargs, **self.options)

    def test_local_plane_cli_and_fresh_native_comparison(self):
        built = self.build()
        source = Path(built['paths']['native'])
        original = source.read_bytes()
        run = subprocess.run([sys.executable, '-m', 'mesh', 'edit-box-face', '--box', '1',
                              '--face', 'max-x', '--expect', '2', '--to', '2.5',
                              '--source', str(source), '--out', str(self.path/'edited'),
                              '--reference', '--binary', str(BINARY)],
                             env=os.environ | {'PYTHONPATH': str(ROOT/'sdk/python')},
                             cwd=ROOT, capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        result = json.loads(run.stdout)
        self.assertEqual(source.read_bytes(), original)
        self.assertEqual(result['document_id'], built['document_id'])
        self.assertEqual(result['revision'], built['revision'] + 1)
        self.assertTrue(result['verification']['submitted_export_from_second_fresh_process'])
        locality = result['edit_receipt']['drawing_changes']
        self.assertEqual(locality['total_changes'], 1)
        self.assertEqual(locality['changes'][0]['path'], ['boxes', 1, 'max', 0])
        self.assertTrue(check_delivery_receipt(result['paths']['receipt'])['ok'])
        self.assertTrue(compare_revisions(source, result['paths']['native'], **self.options)['ok'])
        occupancy = check_material_intervals(result['paths']['obj'], tolerance=1e-6, probes={
            'shelf': {'axis': 'X', 'at': [.43, .58], 'expected': [[0, 2.5]]},
            'base': {'axis': 'X', 'at': [.12, .62], 'expected': [[0, 1]]}})
        self.assertTrue(occupancy['ok'], occupancy)

    def test_reject_shared_crossed_or_false_original(self):
        source = Path(self.build()['paths']['native'])
        before = source.read_bytes()
        for box, face, old, new, reason in [
                (1, 'min-x', 1, 1.25, 'plane is shared'),
                (1, 'min-y', .25, -.1, 'crosses another bound'),
                (1, 'max-x', 2, 2+1e-12, 'change a represented coordinate'),
                (1, 'max-x', 1.9, 2.1, 'Expected value does not match'),
                (True, 'max-x', 2, 2.1, 'zero-based authored box'),
                (2, 'max-x', 2, 2.1, 'Box index is outside')]:
            with self.subTest(box=box, face=face, old=old, new=new), self.assertRaisesRegex(ValueError, reason):
                edit_box_face(source, box=box, face=face, expected=old, value=new,
                              out=self.path/'rejected', **self.options)
            self.assertFalse((self.path/'rejected').exists())
            self.assertEqual(source.read_bytes(), before)
        self.assertEqual(source.read_bytes(), before)

    def test_internal_box_face_cannot_become_a_successful_edit(self):
        self.boxes = [dict(min=[0, 0, 0], max=[2, 2, 2]),
                      dict(min=[.25, .25, .25], max=[.75, .75, .75])]
        source = Path(self.build()['paths']['native'])
        before = source.read_bytes()
        with self.assertRaisesRegex(ValueError, 'leaves represented union material unchanged'):
            edit_box_face(source, box=1, face='max-z', expected=.75, value=1,
                          out=self.path/'rejected', **self.options)
        self.assertFalse((self.path/'rejected').exists())
        self.assertEqual(source.read_bytes(), before)

    def test_same_shape_tampered_binding_and_output_group_reject(self):
        spec = self.spec()
        spec['boxes'][0]['max'][1] = {'parameter': 'height'}
        spec['dimensions'] = {'height': 1.0}
        definition = compile_drawing(spec, parameter_bounds={
            'height': {'min': .9, 'max': 1.1}}).program()
        for tampering in ('binding', 'group'):
            program = deepcopy(definition)
            params = program['steps'][0]['action']['params']
            if tampering == 'binding':
                for point in params['positions']:
                    if isinstance(point[1], dict):
                        # Identical current geometry, different authored domain behavior.
                        point[1].update(scale=2, offset=-1)
            else:
                params['vertex_groups'] = {'unrelated': [0]}
            source = self.path/(tampering+'.mesh.json')
            with Client(BINARY, reference=True) as client:
                document = ProgramDocument(client)
                document.build(program)
                snapshot = document.inspect()
                client.call(dict(command='save_with_dimension_target', path=str(source),
                                 expected_revision=snapshot['revision'], target=spec))
            before = source.read_bytes()
            with self.subTest(tampering=tampering), self.assertRaisesRegex(
                    ValueError, 'complete native construction disagrees'):
                edit_box_face(source, box=1, face='max-x', expected=2, value=2.5,
                              out=self.path/'rejected', **self.options)
            self.assertFalse((self.path/'rejected').exists())
            self.assertEqual(source.read_bytes(), before)

    def test_literal_edit_preserves_other_dimension_bindings_and_domains(self):
        spec = self.spec()
        spec['boxes'][0]['max'][1] = {'parameter': 'height'}
        spec['dimensions'] = {'height': 1.0}
        built = build_drawing(spec, parameter_bounds={'height': {'min': .9, 'max': 1.1}},
                              out=self.path/'original', **self.options)
        source = Path(built['paths']['native'])
        immutable = source.read_bytes()
        with self.assertRaisesRegex(ValueError, 'Use a named dimension edit'):
            edit_box_face(source, box=0, face='max-y', expected=1, value=1.05,
                          out=self.path/'rejected', **self.options)
        self.assertFalse((self.path/'rejected').exists())
        result = edit_box_face(source, box=1, face='max-x', expected=2, value=2.5,
                               out=self.path/'edited', **self.options)
        with Client(BINARY, reference=True) as client:
            document = ProgramDocument(client)
            original = document.load(source)['program']
            revised = document.load(result['paths']['native'])['program']
        intended = deepcopy(original)
        for point in intended['steps'][0]['action']['params']['positions']:
            if point[0] == 2:
                point[0] = 2.5
        self.assertEqual(revised, intended)
        self.assertEqual(source.read_bytes(), immutable)

    def test_revised_native_guard_rejects_attribute_and_reference_changes(self):
        source = Path(self.build()['paths']['native'])
        immutable = source.read_bytes()
        result = edit_box_face(source, box=1, face='max-x', expected=2, value=2.5,
                               out=self.path/'edited', **self.options)
        with Client(BINARY, reference=True) as client:
            document = ProgramDocument(client)
            before = document.load(source)
            after = document.load(result['paths']['native'])
        self.assertNotEqual(before['mesh']['vertex_details'].keys(),
                            after['mesh']['vertex_details'].keys())
        _native_revised(before, after, 0, 2, 2.5)
        for tampering, reason in [('edge', 'edge connectivity or attributes'),
                                  ('corner', 'face connectivity or attributes'),
                                  ('neighbor', 'face connectivity or attributes'),
                                  ('game', 'does not support native game attributes')]:
            revised = deepcopy(after)
            mesh = revised['mesh']
            if tampering == 'edge':
                next(iter(mesh['edge_details'].values()))['crease'] = .5
            elif tampering == 'corner':
                mesh['face_details'][0]['corner_uvs'][0] = [.5, .25]
            elif tampering == 'neighbor':
                mesh['face_details'][0]['neighbors'][0] = mesh['face_details'][0]['id']
            else:
                identifier = str(mesh['face_details'][0]['id'])
                mesh['game_attributes'] = {'colors': {identifier: [[1, 0, 0, 1]]*4}}
            with self.subTest(tampering=tampering), self.assertRaisesRegex(ValueError, reason):
                _native_revised(before, revised, 0, 2, 2.5)
        def changed_attribute(original, revised, *args):
            revised['mesh']['face_details'][0]['corner_uvs'][0] = [.5, .25]
            return _native_revised(original, revised, *args)
        with patch('mold._legacy.mesh_box_face_edit._native_revised', side_effect=changed_attribute):
            with self.assertRaisesRegex(ValueError, 'face connectivity or attributes'):
                edit_box_face(source, box=1, face='max-x', expected=2, value=2.5,
                              out=self.path/'rejected', **self.options)
        self.assertFalse((self.path/'rejected').exists())
        self.assertEqual(source.read_bytes(), immutable)

    def test_source_change_after_original_audit_rejects_before_publication(self):
        source = Path(self.build()['paths']['native'])
        from mold._legacy import mesh_box_face_edit
        real_patch = mesh_box_face_edit.patch_source
        def raced(*args, **kwargs):
            source.write_bytes(source.read_bytes()+b'\n')
            return real_patch(*args, **kwargs)
        with patch('mold._legacy.mesh_box_face_edit.patch_source', side_effect=raced):
            with self.assertRaisesRegex(ValueError, 'Source changed since the guarded source audit'):
                edit_box_face(source, box=1, face='max-x', expected=2, value=2.5,
                              out=self.path/'rejected', **self.options)
        self.assertFalse((self.path/'rejected').exists())


if __name__ == '__main__':
    unittest.main()
