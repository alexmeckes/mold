"""Material-line checks of triangular OBJ plus frozen oracle budget tests."""
import json
import math
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'sdk/python'))
sys.path.insert(0, str(Path(__file__).resolve().parent / 'oracles'))
from python_export_checks import mesh_material_intervals as material
from mold._legacy.mesh_material_intervals import check_material_intervals

_DEFAULT = object()


def cuboid(lo=(0, 0, 0), hi=(1, 1, 1), fan=False):
    vertices = [(lo[0], lo[1], lo[2]), (hi[0], lo[1], lo[2]),
                (hi[0], hi[1], lo[2]), (lo[0], hi[1], lo[2]),
                (lo[0], lo[1], hi[2]), (hi[0], lo[1], hi[2]),
                (hi[0], hi[1], hi[2]), (lo[0], hi[1], hi[2])]
    quads = [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4),
             (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)]
    triangles = []
    for a, b, c, d in quads:
        if fan:
            center = len(vertices)
            vertices.append(tuple(sum(vertices[i][k] for i in (a, b, c, d)) / 4
                                  for k in range(3)))
            triangles.extend((i, j, center) for i, j in ((a, b), (b, c), (c, d), (d, a)))
        else:
            triangles.extend(((a, b, c), (a, c, d)))
    return vertices, triangles


def reverse(mesh):
    vertices, triangles = mesh
    return vertices, [tuple(reversed(t)) for t in triangles]


def combine(*meshes):
    vertices, triangles = [], []
    for points, faces in meshes:
        triangles.extend(tuple(i + len(vertices) for i in face) for face in faces)
        vertices.extend(points)
    return vertices, triangles


def probe(axis='Z', at=(.271, .613), expected=None):
    result = {'axis': axis, 'at': list(at)}
    if expected is not None:
        result['expected'] = expected
    return result


class MaterialIntervalTests(unittest.TestCase):
    def audit(self, mesh=None, probes=_DEFAULT, tolerance=0, *, checker=check_material_intervals):
        vertices, triangles = cuboid() if mesh is None else mesh
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'actual.obj'
            path.write_text(''.join('v ' + ' '.join(map(str, point)) + '\n' for point in vertices)
                            + ''.join('f ' + ' '.join(str(i + 1) for i in face) + '\n'
                                      for face in triangles))
            result = checker(path, {'sample': probe(expected=[[0, 1]])}
                                              if probes is _DEFAULT else probes,
                                              tolerance=tolerance)
            json.dumps(result, allow_nan=False)
            return result

    def test_off_grid_line_and_unobstructed_line(self):
        report = self.audit(probes={'material': probe(expected=[[0, 1]]),
                                    'clear': probe(at=(1.001, .613), expected=[]),
                                    'measure': probe(at=(.273, .617))})
        self.assertTrue(report['ok'], report)
        self.assertEqual(report['probes']['material']['actual'], [[0, 1]])
        self.assertEqual(report['probes']['clear']['actual'], [])
        self.assertEqual(report['probes']['measure']['actual'], [[0, 1]])
        self.assertEqual(report['self_intersections'], 'not_checked')
        self.assertEqual(report['orientation'], 'checked_along_probes_only')

    def test_all_axes_use_remaining_coordinates_in_xyz_order(self):
        report = self.audit(cuboid((2, 3, 5), (7, 11, 13)), {
            'x': probe('X', (4.125, 12.375), [[2, 7]]),
            'y': probe('Y', (6.125, 12.375), [[3, 11]]),
            'z': probe('Z', (6.125, 10.375), [[5, 13]])})
        self.assertTrue(report['ok'], report)
        for key, axis, at in [('x', 'X', [4.125, 12.375]),
                              ('y', 'Y', [6.125, 12.375]),
                              ('z', 'Z', [6.125, 10.375])]:
            self.assertEqual(report['probes'][key]['axis'], axis)
            self.assertEqual(report['probes'][key]['at'], at)

    def test_multiple_disconnected_material_intervals(self):
        report = self.audit(combine(cuboid(), cuboid((0, 0, 2), (1, 1, 4))),
                            {'sample': probe(expected=[[0, 1], [2, 4]])})
        self.assertTrue(report['ok'], report)
        self.assertEqual(report['probes']['sample']['actual'], [[0, 1], [2, 4]])

    def test_enclosed_cavity_requires_inward_inner_shell(self):
        outer = cuboid((0, 0, 0), (4, 4, 4))
        inner = cuboid((1, 1, 1), (3, 3, 3))
        report = self.audit(combine(outer, reverse(inner)), {
            'through_void': probe(at=(1.271, 1.613), expected=[[0, 1], [3, 4]]),
            'wall': probe(at=(.271, 1.613), expected=[[0, 4]])})
        self.assertTrue(report['ok'], report)
        with self.assertRaises(ValueError):
            self.audit(combine(outer, inner), {'sample': probe(at=(1.271, 1.613))})

    def test_sloping_caps_keep_authored_line_coordinates(self):
        vertices, triangles = cuboid()
        sloped = [(x, y, z + x / 2 - y / 4) for x, y, z in vertices]
        # An invertible affine map gives analytic intersections independent of triangulation.
        low = .271 / 2 - .613 / 4
        report = self.audit((sloped, triangles), {
            'slope': probe(expected=[[low, low + 1]])}, tolerance=1e-14)
        self.assertTrue(report['ok'], report)
        self.assertAlmostEqual(report['probes']['slope']['actual'][0][0], low, places=14)

    def test_rotated_solid_without_axis_aligned_caps(self):
        vertices, triangles = cuboid()
        # 45-degree rotation plus uniform XY scale, with determinant +2.
        rotated = [(x - y, x + y, z) for x, y, z in vertices]
        report = self.audit((rotated, triangles), {
            'cross': probe('X', (.75, .371), [[-.75, .75]])})
        self.assertTrue(report['ok'], report)

    def test_shared_cap_diagonal_and_vertex_are_single_events(self):
        for fan in (False, True):
            with self.subTest(fan=fan):
                report = self.audit(cuboid(fan=fan), {
                    'center': probe(at=(.5, .5), expected=[[0, 1]])})
                self.assertTrue(report['ok'], report)
                self.assertEqual(report['probes']['center']['actual'], [[0, 1]])
        # A transverse line through a genuine apex has three incident faces.
        tetra = ([(-1, -1, 0), (1, -1, 0), (0, 1, 0), (0, 0, 2)],
                 [(0, 2, 1), (0, 1, 3), (1, 2, 3), (2, 0, 3)])
        self.assertTrue(self.audit(tetra, {'apex': probe(at=(0, 0), expected=[[0, 2]])})['ok'])

    def test_boundary_coplanar_and_isolated_tangent_reject(self):
        for at in ((0, .371), (0, 0), (1, .371)):
            with self.subTest(at=at), self.assertRaises(ValueError):
                self.audit(probes={'boundary': probe(at=at)})
        # The line touches only the rightmost octahedron vertex, with no parallel faces.
        octahedron = ([(1, 0, 0), (0, 1, 0), (-1, 0, 0), (0, -1, 0),
                       (0, 0, 1), (0, 0, -1)],
                      [(0, 1, 4), (1, 2, 4), (2, 3, 4), (3, 0, 4),
                       (1, 0, 5), (2, 1, 5), (3, 2, 5), (0, 3, 5)])
        with self.assertRaises(ValueError):
            self.audit(octahedron, {'tangent': probe(at=(1, 0), expected=[])})

    def test_nonincident_coincident_hits_reject(self):
        for mesh in (combine(cuboid(), cuboid()),
                     combine(cuboid(), cuboid((0, 0, 1), (1, 1, 2)))):
            with self.subTest(mesh=mesh), self.assertRaises(ValueError):
                self.audit(mesh, {'coincident': probe()})

    def test_open_inconsistent_and_reversed_shell_reject(self):
        vertices, triangles = cuboid()
        for mesh in ((vertices, triangles[:-1]), reverse(cuboid()),
                     (vertices, [tuple(reversed(triangles[0])), *triangles[1:]])):
            with self.subTest(mesh=mesh), self.assertRaises(ValueError):
                self.audit(mesh)

    def test_expected_extra_missing_and_unexpected_material_fail(self):
        for expected in ([], [[0, .5]], [[0, 1], [2, 3]]):
            with self.subTest(expected=expected):
                report = self.audit(probes={'sample': probe(expected=expected)})
                self.assertFalse(report['ok'], report)
                self.assertFalse(report['probes']['sample']['ok'])
                self.assertEqual(report['probes']['sample']['actual'], [[0, 1]])
        report = self.audit(probes={'clear': probe(at=(2, 2), expected=[[0, 1]])})
        self.assertFalse(report['ok'], report)

    def test_endpoint_tolerance_is_explicit_and_inclusive(self):
        expected = [[.125, 1.125]]
        self.assertTrue(self.audit(probes={'p': probe(expected=expected)}, tolerance=.125)['ok'])
        self.assertFalse(self.audit(probes={'p': probe(expected=expected)},
                                    tolerance=math.nextafter(.125, 0))['ok'])
        self.assertFalse(self.audit(probes={'p': probe(expected=expected)}, tolerance=0)['ok'])

    def test_stale_interval_after_export_changes_fails(self):
        report = self.audit(cuboid((0, 0, 0), (1, 1, 1.25)))
        self.assertFalse(report['ok'], report)
        self.assertEqual(report['probes']['sample']['actual'], [[0, 1.25]])

    def test_tolerance_does_not_move_probe_or_weld_distinct_crossings(self):
        # Explicit tolerance compares expected endpoints; it cannot snap a sample onto a face.
        report = self.audit(probes={'outside': probe(at=(-.0001, .613), expected=[])}, tolerance=1)
        self.assertTrue(report['ok'], report)
        gap = 2 ** -20
        report = self.audit(combine(cuboid(), cuboid((0, 0, 1 + gap), (1, 1, 2))),
                            {'gap': probe(expected=[[0, 1], [1 + gap, 2]])}, tolerance=1)
        self.assertTrue(report['ok'], report)
        self.assertEqual(len(report['probes']['gap']['actual']), 2)

    def test_f64_depth_reporting_cannot_collapse_intervals_or_gaps(self):
        # The exact wedge thickness is x, while both endpoints round to z=1.
        wedge = ([(0, 0, 1), (1, 0, 1), (0, 1, 1), (1, 0, 2)],
                 [(0, 2, 1), (0, 1, 3), (1, 2, 3), (2, 0, 3)])
        for tolerance in (0, 1e90):
            for expected in (None, [[1, 2]]):
                with self.subTest(tolerance=tolerance, expected=expected), \
                        self.assertRaisesRegex(ValueError, 'f64 depths collapse'):
                    self.audit(wedge, {'thin': probe(at=(2 ** -55, .25), expected=expected)},
                               tolerance=tolerance)
        # Two exact material intervals have an unreportable, positive gap x.
        vertices, triangles = cuboid()
        upper = ([(x, y, 1 + x if z == 0 else 3) for x, y, z in vertices], triangles)
        for tolerance in (0, 1e90):
            with self.subTest(tolerance=tolerance), \
                    self.assertRaisesRegex(ValueError, 'f64 depths collapse'):
                self.audit(combine(cuboid(), upper), {
                    'gap': probe(at=(2 ** -55, .613), expected=[[0, 1], [2, 3]])},
                    tolerance=tolerance)

    def test_exact_positive_volume_is_required_even_when_probes_miss(self):
        for mesh in (reverse(cuboid()),
                     combine(cuboid(), reverse(cuboid((2, 0, 0), (3, 1, 1))))):
            with self.subTest(mesh=mesh), self.assertRaisesRegex(ValueError, 'net signed volume'):
                self.audit(mesh, {'clear': probe(at=(4, 4), expected=[])})
        # Near cancellation must retain its exact sign in either winding.
        delta = 2 ** -52
        positive = combine(cuboid(), reverse(cuboid((2, 0, 0), (3, 1, 1 - delta))))
        self.assertTrue(self.audit(positive, {'clear': probe(at=(4, 4), expected=[])})['ok'])
        with self.assertRaisesRegex(ValueError, 'net signed volume'):
            self.audit(reverse(positive), {'clear': probe(at=(4, 4), expected=[])})

    def test_wrong_probe_types_and_nonfinite_values_reject(self):
        for probes in (None, [], '', {}, {1: probe()}, {'': probe()}, {'p': None},
                       {'p': {'axis': 'z', 'at': [.2, .3]}},
                       {'p': {'axis': 2, 'at': [.2, .3]}},
                       {'p': {'axis': 'Z', 'at': [.2]}},
                       {'p': {'axis': 'Z', 'at': [True, .3]}},
                       {'p': {'axis': 'Z', 'at': ['.2', .3]}},
                       {'p': {'axis': 'Z', 'at': [math.nan, .3]}},
                       {'p': {'axis': 'Z', 'at': [.2, math.inf]}},
                       {'p': {'axis': 'Z', 'at': [2 ** 53 + 1, .3]}},
                       {'p': {'axis': 'Z', 'at': [10 ** 1000, .3]}},
                       {'p': {**probe(), 'typo': 1}}):
            with self.subTest(probes=probes), self.assertRaises(ValueError):
                self.audit(probes=probes)

    def test_wrong_tolerance_and_expected_intervals_reject(self):
        for tolerance in (True, -1, math.nan, math.inf, '0', None, 10 ** 1000):
            with self.subTest(tolerance=str(tolerance)[:30]), self.assertRaises(ValueError):
                self.audit(tolerance=tolerance)
        for expected in (None, True, '0,1', [0, 1], [[0]], [[0, 1, 2]], [[1, 0]],
                         [[0, 0]], [[False, 1]], [['0', 1]], [[0, math.nan]],
                         [[0, math.inf]], [[0, 1], [.5, 2]], [[2, 3], [0, 1]]):
            with self.subTest(expected=expected), self.assertRaises(ValueError):
                self.audit(probes={'p': {**probe(), 'expected': expected}})

    def test_bounded_work_rejects_before_silently_skipping_checks(self):
        def audit(*args, **kwargs):
            return self.audit(*args, checker=material.check_material_intervals, **kwargs)

        for name, limit in [('MAX_PROBES', 0), ('MAX_TRIANGLES', 11),
                            ('MAX_PROBE_TRIANGLE_TESTS', 11)]:
            with self.subTest(budget=name), patch.object(material, name, limit), \
                    self.assertRaises(ValueError):
                audit()
        with patch.object(material, 'MAX_EXACT_TRIANGLE_TESTS', 0), \
                self.assertRaises(ValueError):
            audit(probes={'diagonal': probe(at=(.5, .5), expected=[[0, 1]])})
        with patch.object(material, 'MAX_SECTOR_TESTS', 0), \
                self.assertRaises(ValueError):
            audit(probes={'fan': probe(at=(.5, .5), expected=[[0, 1]])})
        with patch.object(material, 'MAX_FRACTION_BITS', 4), \
                self.assertRaises(ValueError):
            audit()
        with patch.object(material, 'MAX_INTERVALS', 1), self.assertRaises(ValueError):
            audit(combine(cuboid(), cuboid((0, 0, 2), (1, 1, 3))),
                       {'measure': probe()})
        with patch.object(material, 'MAX_INTERVALS', 1), self.assertRaises(ValueError):
            audit(probes={'a': probe(expected=[[0, 1]]),
                               'b': probe(expected=[[0, 1]])})


if __name__ == '__main__':
    unittest.main()
