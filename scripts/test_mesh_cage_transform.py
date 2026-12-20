"""Affine frozen cage edits against the existing release CPU executor."""
from copy import deepcopy
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
import mesh
from mold._legacy.mesh_cage_edit import transform_indexed_region
from mold._legacy.mesh_kernel import Client, KernelError

IDENTITY = [[1,0,0,0],[0,1,0,0],[0,0,1,0]]


def drawing():
    return dict(kind='indexed_cage', positions=[[0,0,0],[2,0,0],[0,3,0],
                [0,0,{'parameter':'height','scale':.5,'offset':2}]],
                faces=[[0,2,1],[0,1,3],[0,3,2],[1,2,3]],
                vertex_groups={'tip':[3], 'all':[0,1,2,3]}, face_groups={'base':[0]},
                dimensions={'height':4}, coordinate_bound=20, max_rounding_error=1e-6,
                material=7, tolerance=1e-5, volume_tolerance=1e-4, max_triangles=12)


class TransformEvidenceTests(unittest.TestCase):
    def test_sparse_exception_requires_one_normalized_transform_domain(self):
        from mold._legacy.mesh_source_edit import patch_source
        domain = dict(step='body', group='all', where=None, count=4,
                      matrix=[[float(value) for value in row] for row in IDENTITY],
                      original_local_indices=[0,1,2,3],
                      selection_scope='original_resolved_authored_f64_positions')
        evidence = dict(selected_vertex_count=4, target_domains=[domain],
                        changed_coordinate_count=1, unchanged_coordinate_count=11,
                        total_coordinate_count=12)
        cases = []
        old_batch = deepcopy(evidence)
        old_batch['target_domains'][0].pop('matrix')
        old_batch['target_domains'][0]['axis'] = 'z'
        cases.append(old_batch)
        for field, value in [('matrix', [[1.,0.,0.]]*3),
                             ('matrix', IDENTITY), ('matrix', [[1.,0.,0.,True]]*3),
                             ('count', 3), ('original_local_indices', [0,1,2,2]),
                             ('original_local_indices', [0,1,2,4]),
                             ('selection_scope', 'revised_positions')]:
            invalid = deepcopy(evidence)
            invalid['target_domains'][0][field] = value
            cases.append(invalid)
        multiple = deepcopy(evidence)
        multiple['target_domains'].append(deepcopy(domain))
        cases.append(multiple)
        with patch('mold._legacy.mesh_source_edit.Client') as client:
            for invalid in cases:
                with self.subTest(evidence=invalid), self.assertRaisesRegex(
                        ValueError, 'Invalid indexed .*selection evidence'):
                    patch_source('missing-source.mesh.json', [], binary='unused',
                                 _indexed_region_selection=invalid)
            client.assert_not_called()


class CageTransformTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.binary = Path(os.environ.get('MESH_TEST_BINARY', ROOT/'target/release/mesh-cli'))
        if not cls.binary.is_file():
            raise unittest.SkipTest('existing release CLI required')

    def setUp(self):
        (ROOT/'artifacts/local').mkdir(exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(dir=ROOT/'artifacts/local', prefix='cage-transform-')
        self.addCleanup(self.temp.cleanup)
        self.directory = Path(self.temp.name)

    def source(self, spec=None):
        report = mesh.build_drawing(drawing() if spec is None else spec,
            parameter_bounds={'height':{'min':2,'max':6}}, binary=self.binary,
            reference=True, out=self.directory/'source')
        return Path(report['paths']['native'])

    def inspect(self, source):
        with Client(self.binary, reference=True) as client:
            result = mesh.ProgramDocument(client).load(source)
            target = client.call({'command':'read_dimension_target'})['target']
        return result, target

    def transform(self, source, matrix=None, **options):
        args = dict(step='body', count=1, group='tip', matrix=([[1,0,.25,0],[0,1,0,0],[0,0,1,.5]] if matrix is None else matrix), tolerance=1e-5,
                    binary=self.binary, reference=True, out=self.directory/'edited')
        args.update(options)
        return transform_indexed_region(source, **args)

    def test_cross_axis_mix_offsets_and_full_metadata_receipt(self):
        source = self.source()
        frozen = source.read_bytes()
        before, target = self.inspect(source)
        matrix = [[1,0,.25,0],[0,1,0,0],[0,0,1,.5]]
        result = self.transform(source, matrix, where={'z':4}, require_convex=True)
        after, actual_target = self.inspect(result['paths']['native'])
        expected = deepcopy(before['program'])
        expected['steps'][0]['action']['params']['positions'][3] = [1,0,
            {'parameter':'height','scale':.5,'offset':2.5}]
        self.assertEqual(after['program'], expected)
        target['positions'][3] = [1,0,{'parameter':'height','scale':.5,'offset':2.5}]
        self.assertEqual(actual_target, target)
        self.assertEqual(source.read_bytes(), frozen)
        self.assertEqual(after['revision'], before['revision']+1)
        self.assertEqual(after['document_id'], before['document_id'])
        self.assertEqual(result['changed_coordinate_count'], 2)
        self.assertEqual(result['unchanged_coordinate_count'], 10)
        self.assertEqual(result['total_coordinate_count'], 12)
        domain = result['target_domains'][0]
        self.assertEqual(domain['original_local_indices'], [3])
        self.assertEqual(domain['matrix'], matrix)
        self.assertEqual(json.loads(Path(result['paths']['receipt']).read_text()), result)
        self.assertTrue(result['verification']['submitted_export_from_second_fresh_process'])
        self.assertIn('target', result['edit_receipt']['convex_certificates'])

    def test_simultaneous_original_coordinates_and_frozen_domain(self):
        source = self.source()
        # Positive determinant cyclic permutation; sequential in-place evaluation
        # would destroy the original coordinates and degenerate this tetrahedron.
        result = self.transform(source, [[0,1,0,0],[0,0,1,0],[1,0,0,0]],
                                group='all', count=4)
        _, target = self.inspect(result['paths']['native'])
        self.assertEqual(target['positions'], [[0,0,0],[0,0,2],[3,0,0],
            [0,4,{'parameter':'height','scale':.5,'offset':-2}]])
        self.assertEqual(result['selected_vertex_count'], 4)
        self.assertEqual(result['changed_coordinate_count'], 6)

    def test_ordinary_cage_without_saved_target(self):
        positions = [[0,0,0],[2,0,0],[2,3,0],[0,3,0],
                     [0,0,4],[2,0,4],[2,3,4],[0,3,4]]
        faces = [[3,2,1,0],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7],[4,5,6,7]]
        program = mesh.Program().add('body', mesh.indexed_surface(positions, faces,
            vertex_groups={'all':list(range(8))}))
        built = mesh.build(program, binary=self.binary, reference=True,
                           out=self.directory/'ordinary')
        source = Path(built['paths']['native'])
        frozen = source.read_bytes()
        matrix = [[1,.25,0,0],[0,1,0,0],[0,0,1,.5]]
        result = self.transform(source, matrix, group='all', count=8, tolerance=1e-6)
        after, target = self.inspect(result['paths']['native'])
        self.assertIsNone(target)
        expected = [[x+.25*y,y,z+.5] for x,y,z in positions]
        self.assertEqual(after['program']['steps'][0]['action']['params']['positions'], expected)
        self.assertEqual(source.read_bytes(), frozen)
        self.assertEqual(result['changed_coordinate_count'], 12)

    def test_unrepresentable_local_offset_does_not_round_target(self):
        spec = drawing()
        spec['dimensions']['anchor'] = 1e8
        spec['positions'][3][0] = {'parameter':'anchor','offset':-1e8}
        built = mesh.build_drawing(spec,
            parameter_bounds={'height':{'min':2,'max':6},
                              'anchor':{'min':1e8,'max':1e8}},
            binary=self.binary, reference=True, out=self.directory/'bound-source')
        source = Path(built['paths']['native'])
        frozen = source.read_bytes()
        with self.assertRaisesRegex(ValueError, 'local affine offset'):
            self.transform(source, [[1,0,0,.1],[0,1,0,0],[0,0,1,0]])
        self.assertEqual(source.read_bytes(), frozen)
        self.assertFalse((self.directory/'edited').exists())

    def test_selected_fixed_vertices_are_allowed(self):
        source = self.source()
        result = self.transform(source, [[1,0,0,0],[0,1,0,0],[0,0,1.25,0]],
                                group='all', count=4)
        self.assertEqual(result['selected_vertex_count'], 4)
        self.assertEqual(result['changed_coordinate_count'], 1)
        self.assertEqual(result['target_domains'][0]['original_local_indices'], [0,1,2,3])

    def test_singular_matrix_can_move_one_tip_to_valid_shape(self):
        source = self.source()
        result = self.transform(source, [[1,0,0,0],[0,1,0,0],[0,0,0,5]])
        self.assertEqual(self.inspect(result['paths']['native'])[1]['positions'][3][2]['offset'], 3)

    def test_invalid_noop_precision_and_geometry_fail_atomically(self):
        source = self.source()
        frozen = source.read_bytes()
        cases = [dict(matrix=IDENTITY), dict(count=2), dict(count=True),
                 dict(group='missing'), dict(where={'z':4.000000000000001}),
                 dict(matrix=[[1,0,0,1e-300],[0,1,0,0],[0,0,1,0]]),
                 dict(matrix=[[1,0,0,0],[0,1,0,0],[0,0,1,1e-8]]),
                 dict(matrix=[[1,0,0,0],[0,1,0,0],[0,0,0,0]]),
                 dict(matrix=[[1,0,0,21],[0,1,0,0],[0,0,1,0]]),
                 dict(matrix=[[1,0,0,2**53+1],[0,1,0,0],[0,0,1,0]]),
                 dict(matrix=[[1,0,0,float('nan')],[0,1,0,0],[0,0,1,0]]),
                 dict(matrix=[[1,0,0,float('inf')],[0,1,0,0],[0,0,1,0]]),
                 dict(matrix=[[1,0,0,True],[0,1,0,0],[0,0,1,0]]),
                 dict(matrix=[[1,0,0,'1'],[0,1,0,0],[0,0,1,0]]),
                 dict(matrix=[[1,0,0,0]]*4), dict(matrix=[[1,0,0]]*3),
                 dict(matrix={'rows':IDENTITY}), dict(matrix=[]), dict(tolerance=0)]
        for case in cases:
            with self.subTest(case=case), self.assertRaises((ValueError, KernelError)):
                self.transform(source, **case)
            self.assertEqual(source.read_bytes(), frozen)
            self.assertFalse((self.directory/'edited').exists())

    def test_late_verification_failure_is_atomic(self):
        source = self.source()
        frozen = source.read_bytes()
        with patch('mold._legacy.mesh_export_checks.check_export', side_effect=ValueError('injected export policy failure')):
            with self.assertRaisesRegex(ValueError, 'injected export policy'):
                self.transform(source)
        self.assertEqual(source.read_bytes(), frozen)
        self.assertFalse((self.directory/'edited').exists())

    def test_mismatched_target_metadata_is_rejected(self):
        for field, value in [('vertex_groups', {'tip':[2]}), ('material', 3),
                             ('coordinate_bound', 30)]:
            with self.subTest(field=field):
                spec = drawing()
                altered = deepcopy(spec)
                altered[field] = value
                program = mesh.compile_drawing(altered,
                    parameter_bounds={'height':{'min':2,'max':6}})
                built = mesh.build(program, dimension_policy=spec, binary=self.binary,
                    reference=True, out=self.directory/field)
                source = Path(built['paths']['native'])
                frozen = source.read_bytes()
                with self.assertRaisesRegex(ValueError, 'Complete indexed source'):
                    self.transform(source)
                self.assertEqual(source.read_bytes(), frozen)
                self.assertFalse((self.directory/'edited').exists())

    def test_source_hash_guard_rejects_race(self):
        source = self.source()
        from mold._legacy import mesh_cage_edit
        real_patch = mesh_cage_edit.patch_source
        def racing_patch(*args, **kwargs):
            source.write_bytes(source.read_bytes()+b'\n')
            return real_patch(*args, **kwargs)
        with patch('mold._legacy.mesh_cage_edit.patch_source', side_effect=racing_patch):
            with self.assertRaisesRegex(ValueError, 'Source changed'):
                self.transform(source)
        self.assertFalse((self.directory/'edited').exists())


if __name__ == '__main__':
    unittest.main()
