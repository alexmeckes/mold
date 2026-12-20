"""Generic indexed drawing policies and retained edit/reopen regressions."""
from copy import deepcopy
import os
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
import mesh
from mold._legacy.mesh_dimension_policy import retained_dimension_policy
from mold._legacy.mesh_kernel import Client

BINARY = Path(os.environ.get('MESH_TEST_BINARY', ROOT/'target/release/mesh-cli')).resolve()


def drawing():
    # Asymmetric tetrahedron, independent of asset-specific recipes.
    return dict(kind='indexed_cage', positions=[[0,0,0],[2,0,0],[0,3,0],
                [0,0,{'parameter':'height','scale':1,'offset':0}]],
                faces=[[0,2,1],[0,1,3],[0,3,2],[1,2,3]],
                vertex_groups={'tip':[3]}, face_groups={'base':[0]},
                dimensions={'height':4}, coordinate_bound=20,
                max_rounding_error=1e-6, material=7,
                tolerance=1e-5, volume_tolerance=1e-4, max_triangles=12)


class IndexedCagePolicyTests(unittest.TestCase):
    def test_full_target_and_scalar_source(self):
        spec = drawing()
        frozen = deepcopy(spec)
        program = mesh.compile_drawing(spec, parameter_bounds={'height':{'min':2,'max':6}}).program()
        action = program['steps'][0]['action']
        self.assertEqual(action['kind'], 'indexed_surface')
        self.assertEqual(action['params']['material'], 7)
        self.assertEqual(action['params']['vertex_groups'], {'tip':[3]})
        self.assertEqual(action['params']['positions'][3][2]['parameter'], 'height')
        _, policy = retained_dimension_policy(spec)
        self.assertLess(policy['checks']['volume']['min'], 4)
        self.assertGreater(policy['checks']['volume']['max'], 4)
        self.assertEqual(policy['export_checks']['panels']['vertices'][3], [0,0,4])
        self.assertEqual(spec, frozen)
        bad = deepcopy(spec)
        bad['faces'][0].reverse()
        with self.assertRaises(ValueError):
            retained_dimension_policy(bad)


@unittest.skipUnless(BINARY.is_file(), 'existing native binary required')
class IndexedCageNativeTests(unittest.TestCase):
    def test_tampered_geometry_cannot_deliver_matching_target(self):
        with tempfile.TemporaryDirectory(dir=ROOT/'artifacts/local', prefix='indexed-tamper-') as tmp:
            spec = drawing()
            altered = deepcopy(spec)
            altered['positions'][1][0] = 1.75
            program = mesh.compile_drawing(altered, parameter_bounds={'height':{'min':2,'max':6}})
            with self.assertRaises(ValueError):
                mesh.build(program, dimension_policy=spec, binary=BINARY, reference=True, out=tmp)
            self.assertFalse((Path(tmp)/'native.mesh.json').exists())

    def test_region_edit_rejects_mismatched_retained_groups(self):
        with tempfile.TemporaryDirectory(dir=ROOT/'artifacts/local', prefix='indexed-groups-') as tmp:
            spec = drawing()
            altered = deepcopy(spec)
            altered['vertex_groups']['tip'] = [2]
            program = mesh.compile_drawing(altered, parameter_bounds={'height':{'min':2,'max':6}})
            built = mesh.build(program, dimension_policy=spec, binary=BINARY, reference=True,
                               out=Path(tmp)/'built')
            with self.assertRaisesRegex(ValueError, 'Complete indexed source'):
                mesh.move_indexed_regions(built['paths']['native'], step='body',
                    moves=[dict(group='tip',count=1,axis='z',delta=.25)],
                    tolerance=1e-5, binary=BINARY, reference=True, out=Path(tmp)/'rejected')
            self.assertFalse((Path(tmp)/'rejected').exists())
            with self.assertRaisesRegex(ValueError, 'Complete indexed source'):
                mesh.edit_dimension(built['paths']['native'], name='height', expected=4, value=5,
                                    binary=BINARY, reference=True, out=Path(tmp)/'dimension-rejected')
            self.assertFalse((Path(tmp)/'dimension-rejected').exists())

    def test_where_edit_without_group_defaults_and_omitted_affine_fields(self):
        for groups in (False, True):
            with self.subTest(vertex_groups_only=groups), tempfile.TemporaryDirectory(
                    dir=ROOT/'artifacts/local', prefix='indexed-defaults-') as tmp:
                spec = drawing()
                spec.pop('face_groups')
                if not groups:
                    spec.pop('vertex_groups')
                spec['positions'][3][2] = {'parameter':'height'}
                options = dict(binary=BINARY, reference=True)
                built = mesh.build_drawing(spec, parameter_bounds={'height':{'min':2,'max':6}},
                                           out=Path(tmp)/'built', **options)
                moved = mesh.move_indexed_regions(built['paths']['native'], step='body',
                    moves=[dict(where={'z':4},count=1,axis='z',delta=.25)],
                    tolerance=1e-5, out=Path(tmp)/'moved', **options)
                with Client(**options) as client:
                    mesh.ProgramDocument(client).load(moved['paths']['native'])
                    target = client.call({'command':'read_dimension_target'})['target']
                expected = deepcopy(spec)
                expected['positions'][3][2]['offset'] = .25
                self.assertEqual(target, expected)

    def test_draw_local_move_dimension_edit_and_reopen(self):
        with tempfile.TemporaryDirectory(dir=ROOT/'artifacts/local', prefix='indexed-drawing-') as tmp:
            options = dict(binary=BINARY, reference=True)
            built = mesh.build_drawing(drawing(), parameter_bounds={'height':{'min':2,'max':6}},
                                       out=Path(tmp)/'built', **options)
            # Public reports expose delivery paths; no generated entity IDs.
            source = Path(tmp)/'built'/'native.mesh.json'
            self.assertTrue(source.is_file(), built)
            moved = mesh.move_indexed_regions(source, step='body',
                moves=[dict(group='tip',count=1,axis='z',delta=.25)],
                tolerance=1e-5, out=Path(tmp)/'moved', **options)
            revised = Path(tmp)/'moved'/'revised-native.mesh.json'
            with Client(**options) as client:
                mesh.ProgramDocument(client).load(revised)
                target = client.call({'command':'read_dimension_target'})['target']
                self.assertEqual(target['positions'][3][2]['offset'], .25)
                self.assertEqual(target['dimensions'], {'height':4})
                self.assertEqual(target['max_triangles'], 12)
            mesh.edit_dimension(revised, name='height', expected=4, value=5,
                                out=Path(tmp)/'dimension', **options)
            self.assertTrue(moved)


if __name__ == '__main__':
    unittest.main()
