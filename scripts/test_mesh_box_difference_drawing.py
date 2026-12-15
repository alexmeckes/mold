"""Round-trip a parametric blind pocket and verify the cut's physical depth."""
import os
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'sdk/python'))
import mesh

BINARY = Path(os.environ.get('MESH_TEST_BINARY', ROOT/'target/release/mesh-cli')).resolve()


class CutDrawingTests(unittest.TestCase):
    def test_change_pocket_depth_after_native_reopen(self):
        if not BINARY.is_file():
            self.skipTest('existing release binary required')
        local = ROOT/'artifacts/local'
        local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=local, prefix='pocket-edit-') as scratch:
            folder = Path(scratch)
            spec = dict(kind='box_difference', boxes=[dict(min=[0,0,0], max=[2,2,1])],
                        cutters=[dict(min=[.5,.5,{'parameter':'floor'}], max=[1.5,1.5,1])],
                        dimensions={'floor':.25}, tolerance=1e-6, volume_tolerance=1e-6,
                        max_triangles=256, grid_panels=True)
            options = dict(binary=BINARY, reference=True)
            built = mesh.build_drawing(spec, parameter_bounds={'floor':dict(min=.125,max=.5)},
                                       out=folder/'original', **options)
            source = Path(built['paths']['native'])
            original = source.read_bytes()
            revised = mesh.edit_dimension(source, name='floor', expected=.25, value=.5,
                                          out=folder/'revised', **options)
            self.assertEqual(source.read_bytes(), original)
            self.assertEqual(revised['document_id'], built['document_id'])
            self.assertEqual(revised['revision'], built['revision']+1)
            diff = mesh.compare_revisions(source, revised['paths']['native'], **options)
            self.assertEqual(diff['program']['total_changes'], 1)
            self.assertEqual(diff['program']['changes'][0]['path'], ['parameters','floor','value'])
            for delivery, height in [(built,.25),(revised,.5)]:
                with self.subTest(height=height):
                    audit = delivery['export_checks']['box_difference']
                    self.assertTrue(audit['ok'])
                    report = mesh.check_delivery_receipt(delivery['paths']['receipt'])
                    self.assertIn('box_difference', {s['name'] for s in report['recorded_checks']['exports']})
                    self.assertTrue(report['matches']['obj'])
                    self.assertTrue(delivery['verification']['submitted_export_from_second_fresh_process'])
                    intervals = mesh.check_material_intervals(delivery['paths']['obj'], tolerance=1e-6, probes={
                        'cut': {'axis':'Z','at':[.78,1.1],'expected':[[0,height]]},
                        'rim': {'axis':'Z','at':[.23,.87],'expected':[[0,1]]}})
                    self.assertTrue(intervals['ok'], intervals)
            with self.assertRaises(ValueError):
                mesh.edit_dimension(source,name='floor',expected=.3,value=.5,out=folder/'rejected',**options)
            self.assertFalse((folder/'rejected').exists())


if __name__ == '__main__':
    unittest.main()
