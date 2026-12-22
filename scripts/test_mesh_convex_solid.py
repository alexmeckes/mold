"""Authored convex hull certificates and existing-binary delivery/edit checks."""
from copy import deepcopy
import contextlib
import io
from itertools import product
from pathlib import Path
import sys
import json
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
from mold._legacy.mesh_convex_solid import build_convex_solid, _inputs, _certificate, _connectivity
from mold._legacy.mesh_cage_edit import move_indexed_region
from mold._legacy.mesh_indexed_author import build_indexed_solid
from mold._legacy.mesh_convex_solid import convex_cage_certificate
from mold._legacy.mesh_kernel import Client, KernelError
from mold._legacy.mesh_source_edit import ProgramSourceDocument
from mold._legacy.mesh_solid_cli import main as solid_cli

CUBE = list(map(list, product((0, 1), repeat=3)))
# No axis-aligned, regular, or supplied facet template is used for this cloud.
ASYMMETRIC = [[-2, 0, 0], [3, 0, 0], [0, -3, 0], [0, 4, 0],
              [0, 0, -4], [1, 1, 5]]


class ConvexSolidTests(unittest.TestCase):
    def test_literal_and_conversion_guards(self):
        for points, kwargs in [
            (CUBE[:3], {}), (CUBE * 9, {}), (CUBE + [CUBE[0]], {}),
            (CUBE + [[1 + 1e-9, 1, 1]], {}),
            ([[True, 0, 0]] + CUBE[1:], {}),
            ([[float('nan'), 0, 0]] + CUBE[1:], {}),
            ([[1e-50, 0, 0]] + CUBE[1:], {}),
            ([[0.1, 0, 0]] + CUBE[1:], {'max_rounding_error': 0}),
            (CUBE, {'coordinate_bound': 1e7}), (CUBE, {'coordinate_bound': 0}),
            (CUBE, {'max_rounding_error': -1}),
        ]:
            with self.subTest(points=points, kwargs=kwargs), self.assertRaises(ValueError):
                _inputs(points, **({'coordinate_bound': 1e6, 'max_rounding_error': 1e-5} | kwargs))

    def test_exact_certificate_has_no_coplanarity_budget(self):
        points = [[0, 0, 0], [1, 0, 0], [1, 1, 1e-16], [0, 1, 0], [0, 0, -1]]
        with self.assertRaisesRegex(ValueError, 'exactly coplanar'):
            _certificate(points, [[0, 1, 2, 3], [0, 4, 1], [1, 4, 2], [2, 4, 3], [3, 4, 0]])
        with self.assertRaisesRegex(ValueError, 'supporting'):
            _certificate([[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 1]], [[0, 1, 2], [0, 1, 3], [0, 3, 2], [1, 2, 3]])

    def test_exact_coordinate_identity_and_u64_ids(self):
        _, _, lookup = _inputs([[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 1]], 1e6, 1e-5)
        ids = [2**63 + i for i in range(4)]
        mesh = {'vertices': {str(i): list(p) for i, p in zip(ids, lookup_points())},
                'faces': {str(j): {'vertices': [ids[i] for i in face]}
                          for j, face in enumerate([[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]])}}
        self.assertEqual(len(_connectivity(mesh, lookup)), 4)
        bad = deepcopy(mesh)
        bad['vertices'][str(ids[0])] = [1e-8, 0, 0]
        with self.assertRaisesRegex(ValueError, 'unauthored'):
            _connectivity(bad, lookup)

    def setUp(self):
        self.binary = ROOT / 'target/release/mesh-cli'

    def require_binary(self):
        if not self.binary.is_file():
            self.skipTest('existing release CLI required; tests never build it')

    def test_cube_asymmetric_delivery_and_fresh_region_edit(self):
        self.require_binary()
        (ROOT / 'artifacts/local').mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=ROOT / 'artifacts/local') as tmp:
            for label, points in [('cube', CUBE), ('asymmetric', ASYMMETRIC),
                                  ('decimal', [[.1, .2, .3], [1.2, .2, .3],
                                               [.1, 1.3, .3], [.1, .2, 1.4]])]:
                original_points = deepcopy(points)
                result = build_convex_solid(points, tolerance=1e-6, max_triangles=128,
                                            binary=self.binary, reference=True, out=Path(tmp) / label)
                self.assertEqual(points, original_points)
                receipt = json.loads(Path(result['paths']['receipt']).read_text())
                self.assertEqual(receipt['construction_certificate'], result['construction_certificate'])
                self.assertTrue(receipt['construction_certificate']['represented_binary32'])
                self.assertTrue(Path(result['paths']['native']).is_file())
                self.assertTrue(result['verification']['submitted_export_from_second_fresh_process'])
                with Client(self.binary, reference=True) as client:
                    source = ProgramSourceDocument(client).load(result['paths']['native'])
                steps = source['program']['steps']
                self.assertEqual(len(steps), 1)
                self.assertEqual(steps[0]['name'], 'body')
                self.assertEqual(steps[0]['action']['kind'], 'indexed_surface')
                self.assertEqual(steps[0]['action']['params']['positions'], original_points)
                if label == 'cube':
                    self.assertEqual(len(steps[0]['action']['params']['faces']), 6)
                    moved = move_indexed_region(result['paths']['native'], step='body', where={'z': 1},
                                                count=4, axis='z', delta=.25, tolerance=1e-6,
                                                binary=self.binary, reference=True, out=Path(tmp) / 'edited',
                                                require_convex=True)
                    self.assertTrue(moved['verification']['submitted_export_from_second_fresh_process'])
                    self.assertEqual(moved['document_id'], result['document_id'])
                    receipt = json.loads(Path(moved['paths']['receipt']).read_text())
                    proof = receipt['edit_receipt']['convex_certificates']
                    self.assertEqual(set(proof), {'original', 'target'})
                    self.assertTrue(proof['target']['authored_binary64'])
                    stream = io.StringIO()
                    with contextlib.redirect_stdout(stream):
                        status = solid_cli(['move-indexed-region', '--source', result['paths']['native'],
                                            '--step', 'body', '--where', 'z=1', '--count', '4',
                                            '--axis', 'z', '--delta', '.25', '--require-convex',
                                            '--tolerance', '1e-6', '--binary', str(self.binary),
                                            '--reference', '--out', str(Path(tmp) / 'cli-edited')])
                    self.assertEqual(status, 0)
                    cli_report = json.loads(stream.getvalue())
                    self.assertTrue(cli_report['edit_receipt']['convex_certificates']['target']['represented_binary32'])

    def test_native_degeneracy_redundancy_and_near_feature_rejections(self):
        self.require_binary()
        cases = [CUBE + [[.5, .5, .5]], CUBE + [[.5, .5, 0]],
                 [[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0]],
                 CUBE + [[1e-7, 0, 0]],
                 [[0, 0, 0], [1, 0, 0], [1, 1, 1e-7], [0, 1, 0], [0, 0, -1]],
                 # Rounds to a represented planar quad; exact authored plane rejects.
                 [[0, 0, 1], [1, 0, 1], [1, 1, 1 + 1e-9], [0, 1, 1], [0, 0, 0]]]
        with tempfile.TemporaryDirectory(dir=ROOT / 'artifacts/local') as tmp:
            for points in cases:
                with self.subTest(points=points), self.assertRaises((ValueError, KernelError)):
                    build_convex_solid(points, tolerance=1e-3, max_triangles=128,
                                       binary=self.binary, reference=True, out=Path(tmp) / 'rejected')
                self.assertFalse((Path(tmp) / 'rejected').exists())

    def test_strict_mode_rejects_nonmaximal_and_nonconvex_edits(self):
        self.require_binary()
        with tempfile.TemporaryDirectory(dir=ROOT / 'artifacts/local') as tmp:
            cube = build_convex_solid(CUBE, binary=self.binary, reference=True,
                                      tolerance=1e-6, max_triangles=12, out=Path(tmp) / 'cube')
            # Moving one corner inward makes old maximal panels nonplanar.
            with self.assertRaises(ValueError):
                move_indexed_region(cube['paths']['native'], step='body', where={'x': 1, 'y': 1, 'z': 1},
                                    count=1, axis='z', to=.5, tolerance=1e-6, require_convex=True,
                                    binary=self.binary, reference=True, out=Path(tmp) / 'nonconvex')
            self.assertFalse((Path(tmp) / 'nonconvex').exists())
            with Client(self.binary, reference=True) as client:
                source = ProgramSourceDocument(client).load(cube['paths']['native'])
            params = source['program']['steps'][0]['action']['params']
            triangles = [[face[0], face[j], face[j+1]] for face in params['faces']
                         for j in range(1, len(face)-1)]
            tri = build_indexed_solid(CUBE, triangles, binary=self.binary, reference=True,
                                      tolerance=1e-6, max_triangles=12, out=Path(tmp) / 'triangulated')
            with self.assertRaisesRegex(ValueError, 'coplanar redundant'):
                move_indexed_region(tri['paths']['native'], step='body', where={'z': 1}, count=4,
                                    axis='z', delta=.25, tolerance=1e-6, require_convex=True,
                                    binary=self.binary, reference=True, out=Path(tmp) / 'strict')
            # Ordinary closed cages retain their existing triangulated behavior.
            regular = move_indexed_region(tri['paths']['native'], step='body', where={'z': 1}, count=4,
                                         axis='z', delta=.25, tolerance=1e-6,
                                         binary=self.binary, reference=True, out=Path(tmp) / 'regular')
            self.assertNotIn('convex_certificates', regular['edit_receipt'])
            dent_points = [[0, 0, 0], [2, 0, 0], [0, 2, 0], [0, 0, 2], [.25, .25, .25]]
            dent_faces = [[0, 2, 1], [0, 1, 3], [0, 3, 2],
                          [1, 2, 4], [2, 3, 4], [3, 1, 4]]
            dent = build_indexed_solid(dent_points, dent_faces, binary=self.binary, reference=True,
                                       tolerance=1e-6, max_triangles=6, out=Path(tmp) / 'dent')
            with self.assertRaisesRegex(ValueError, 'supporting'):
                move_indexed_region(dent['paths']['native'], step='body', where={'z': 0}, count=3,
                                    axis='z', delta=-.25, tolerance=1e-6, require_convex=True,
                                    binary=self.binary, reference=True, out=Path(tmp) / 'dent-edit')
            self.assertFalse((Path(tmp) / 'dent-edit').exists())


    def test_binary32_facets_are_independently_certified(self):
        # Exact dyadic affine cube: authored facets are planar, but independent
        # coordinate rounding destroys the represented parallelogram relations.
        matrix = [[.75-3*2**-25, .125+3*2**-25, .25+2*2**-25],
                  [-2**-25, 1.0625, -.125+2*2**-25],
                  [-.0625-2*2**-25, .3125, .6875-3*2**-25]]
        points = [[sum(matrix[i][j]*v[j] for j in range(3))+.125 for i in range(3)]
                  for v in CUBE]
        faces = [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1],
                 [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]]
        _certificate(points, faces)
        with self.assertRaisesRegex(ValueError, 'represented binary32'):
            convex_cage_certificate(points, faces)

    def test_original_binary64_values_reach_indexed_delivery(self):
        self.require_binary()
        points = [[.1, .2, .3], [1.2, .2, .3], [.1, 1.3, .3], [.1, .2, 1.4]]
        with patch('mold._legacy.mesh_convex_solid.build_indexed_solid', return_value='delivered') as deliver:
            self.assertEqual(build_convex_solid(points, binary=self.binary, reference=True,
                                               tolerance=1e-6, max_triangles=4), 'delivered')
        self.assertEqual(deliver.call_args.args[0], points)
        self.assertEqual(deliver.call_args.args[0][0][0], .1)


def lookup_points():
    return [[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 1]]


if __name__ == '__main__':
    unittest.main()
