"""Exact literal rectangular-section edits, source binding guards and shell entry."""
from copy import deepcopy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'sdk/python'))
from mesh import build_drawing, edit_section_dimension
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_program import ProgramDocument
from mold._legacy.mesh_obj_check import read_obj

BINARY = Path(os.environ.get('MESH_TEST_BINARY', ROOT/'target/release/mesh-cli')).resolve()


class SectionEditTests(unittest.TestCase):
    def setUp(self):
        if not BINARY.is_file():
            self.skipTest('existing release CLI required')
        (ROOT/'artifacts/local').mkdir(exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(prefix='section-edit-', dir=ROOT/'artifacts/local')
        self.addCleanup(self.temp.cleanup)
        self.path = Path(self.temp.name)
        self.options = dict(binary=BINARY, reference=True)
        self.spec = dict(kind='rectangular_sections', axis='Y', sections=[
            dict(station=-1, min=[-1,-.5], max=[1,.5]),
            dict(station=0, min=[-.75,-.5], max=[.75,.5]),
            dict(station=1, min=[-.5,-.5], max=[.5,.5])],
            tolerance=1e-6, volume_tolerance=1e-5, max_triangles=32)

    def build(self):
        return build_drawing(self.spec, parameter_bounds={
            name: {'min':.4,'max':.6} for name in self.spec.get('dimensions', {})},
            out=self.path/'original', **self.options)

    def test_all_y_literal_fields_and_world_station(self):
        # An off-middle section maps to the opposite native profile index on Y.
        # Distinct, exactly representable bounds expose accidental end swapping.
        self.spec['sections'][0] = dict(station=-1, min=[-1,-.625], max=[1.125,.875])
        built = self.build()
        source = Path(built['paths']['native'])
        before = source.read_bytes()
        original_positions, _ = read_obj(built['paths']['obj'])
        untouched = {point for point in original_positions if point[1] != -1}
        original_selected = {point for point in original_positions if point[1] == -1}
        self.assertEqual(len(untouched), 8)
        for field, expected, value in [('station',-1,-1.125),('min-u',-1,-.875),
                                        ('min-v',-.625,-.75),('max-u',1.125,1),('max-v',.875,.75)]:
            with self.subTest(field=field):
                changed = edit_section_dimension(source, station=-1, field=field, expected=expected,
                                                value=value, out=self.path/field, **self.options)
                target = deepcopy(self.spec)
                if field == 'station':
                    target['sections'][0]['station'] = value
                else:
                    target['sections'][0][field[:3]]['uv'.index(field[-1])] = value
                self.assertEqual(changed['verification']['dimension_target']['target'], target)
                change = changed['edit_receipt']['drawing_changes']
                self.assertEqual(change['total_changes'], 1)
                self.assertFalse(change['truncated'])
                self.assertEqual((change['changes'][0]['old'], change['changes'][0]['new']), (expected, value))
                self.assertEqual(change['changes'][0]['path'][:2], ['sections', 0])
                self.assertEqual(changed['changed_field_count'], 1 if field == 'station' else 2)
                self.assertTrue(changed['verification']['submitted_export_from_second_fresh_process'])
                positions, _ = read_obj(changed['paths']['obj'])
                self.assertEqual(len(positions), 12)
                # Check world-space export independently of native profile order.
                for row in target['sections']:
                    actual = {point for point in positions if point[1] == row['station']}
                    wanted = {(u, row['station'], v)
                              for u in (row['min'][0], row['max'][0])
                              for v in (row['min'][1], row['max'][1])}
                    self.assertEqual(actual, wanted)
                selected_station = target['sections'][0]['station']
                selected = {point for point in positions if point[1] == selected_station}
                self.assertNotEqual(selected, original_selected)
                self.assertEqual({point for point in positions if point[1] != selected_station}, untouched)
        self.assertEqual(source.read_bytes(), before)

    def test_guards_and_unaffected_binding_mismatch(self):
        self.spec['dimensions'] = {'top': .5}
        self.spec['sections'][2]['max'][1] = {'parameter':'top'}
        built = self.build()
        source = built['paths']['native']
        base = dict(station=0, field='max-u', expected=.75, value=.7)
        for update in [dict(station=.25),dict(expected=.7),dict(value=.75+1e-12),
                       dict(field='station', expected=0, value=1),
                       dict(station=1,field='max-v',expected=.5,value=.55)]:
            with self.subTest(update=update), self.assertRaises(ValueError):
                edit_section_dimension(source, out=self.path/'rejected', **(base|update), **self.options)
            self.assertFalse((self.path/'rejected').exists())
        wrong = self.path/'wrong.mesh.json'
        with Client(BINARY, reference=True) as client:
            snap = ProgramDocument(client).load(source)
            forged = deepcopy(self.spec)
            # Same physical value, different authored binding: reject before editing.
            forged['sections'][2]['max'][1] = {'parameter':'top','scale':0,'offset':.5}
            client.call(dict(command='save_with_dimension_target',path=str(wrong.resolve()),
                             expected_revision=snap['revision'],target=forged))
        with self.assertRaisesRegex(ValueError, 'bindings disagree'):
            edit_section_dimension(wrong, out=self.path/'rejected', **base, **self.options)
        self.assertFalse((self.path/'rejected').exists())

    def test_shell_z_station_edit(self):
        self.spec['axis'] = 'Z'
        built = self.build()
        result = subprocess.run([sys.executable,'-m','mesh','edit-section-dimension',
            '--source',built['paths']['native'],'--station','-1','--field','station',
            '--expect','-1','--to','-1.1','--out',str(self.path/'shell'),
            '--binary',str(BINARY),'--reference'],cwd=ROOT,
            env=os.environ|{'PYTHONPATH':str(ROOT/'sdk/python')},capture_output=True,text=True)
        self.assertEqual(result.returncode,0,result.stderr)
        report = json.loads(result.stdout)
        self.assertTrue(report['verification']['reproducible_export_bytes'])
        self.assertEqual(report['changed_field_count'],1)


if __name__ == '__main__':
    unittest.main()
