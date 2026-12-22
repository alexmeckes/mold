"""Independent box-union audit unit tests: synthetic OBJ and CPU verification."""
import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'sdk/python'))
from mold._legacy.mesh_box_check import check_box_union
from mold._legacy.mesh_obj_check import ObjCheckError


def box(lo=(0, 0, 0), hi=(1, 1, 1)):
    return {'min': list(lo), 'max': list(hi)}


def cuboid(lo=(0, 0, 0), hi=(1, 1, 1), diagonal=0):
    vertices = [(lo[0], lo[1], lo[2]), (hi[0], lo[1], lo[2]),
                (hi[0], hi[1], lo[2]), (lo[0], hi[1], lo[2]),
                (lo[0], lo[1], hi[2]), (hi[0], lo[1], hi[2]),
                (hi[0], hi[1], hi[2]), (lo[0], hi[1], hi[2])]
    faces = [(0,3,2,1), (4,5,6,7), (0,1,5,4), (1,2,6,5), (2,3,7,6), (3,0,4,7)]
    triangles = []
    for a,b,c,d in faces:
        if diagonal == 'fan':
            center = len(vertices)
            vertices.append(tuple(sum(vertices[i][axis] for i in (a,b,c,d))/4 for axis in range(3)))
            triangles.extend((i,j,center) for i,j in ((a,b),(b,c),(c,d),(d,a)))
        elif diagonal:
            triangles.extend(((a,b,d), (b,c,d)))
        else:
            triangles.extend(((a,b,c), (a,c,d)))
    return vertices, triangles


def combine(*meshes):
    vertices, triangles = [], []
    for ps,ts in meshes:
        triangles.extend(tuple(i+len(vertices) for i in t) for t in ts)
        vertices.extend(ps)
    return vertices, triangles


class BoxUnionTests(unittest.TestCase):
    def audit(self, mesh=None, boxes=None, tolerance=0, grid_panels=False):
        vertices, triangles = mesh if mesh is not None else cuboid()
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'mesh.obj'
            path.write_text(''.join('v '+' '.join(map(str,p))+'\n' for p in vertices)+
                            ''.join('f '+' '.join(str(i+1) for i in t)+'\n' for t in triangles))
            report = check_box_union(path, [box()] if boxes is None else boxes,
                                     tolerance=tolerance, grid_panels=grid_panels)
            json.dumps(report, allow_nan=False)
            return report

    def codes(self, report):
        return {issue['code'] for issue in report['issues']}

    def test_alternate_triangulations_and_additional_vertices(self):
        for diagonal in (0, 1, 'fan'):
            with self.subTest(diagonal=diagonal):
                report = self.audit(cuboid(diagonal=diagonal))
                self.assertTrue(report['ok'], report)
                self.assertEqual(report['counts']['exposed_rectangles'], 6)
                self.assertEqual(report['surface']['triangle_to_union_max'], 0)
                self.assertEqual(report['surface']['union_to_triangle_max'], 0)

    def test_strict_grid_panels_both_diagonals(self):
        for diagonal in (0, 1):
            report = self.audit(cuboid(diagonal=diagonal),grid_panels=True)
            self.assertTrue(report['ok'], report)
            self.assertTrue(report['grid_panels']['ok'])
            self.assertEqual(report['grid_panels']['status'], 'checked')
            self.assertEqual(report['grid_panels']['scope'], 'exposed_grid_rectangle_correspondence')
        self.assertIsNone(self.audit()['grid_panels'])
        # Both policies retain the same underlying samples and topology report.
        plain, strict = self.audit(), self.audit(grid_panels=True)
        self.assertEqual(plain['surface'],strict['surface'])
        self.assertEqual(plain['obj'],strict['obj'])

    def test_strict_grid_panels_subdivided_union(self):
        # Independent rectangular-prism surface split at x=1. The internal face
        # is absent; each of the ten outward rectangles has exactly two triangles.
        vertices = [(x,y,z) for x in (0,1,2) for y,z in ((0,0),(1,0),(1,1),(0,1))]
        quads = [(0,3,2,1),(8,9,10,11)]
        for start in (0,4):
            for i in range(4):
                j = (i+1)%4
                quads.append((start+i,start+j,start+4+j,start+4+i))
        triangles = [triangle for a,b,c,d in quads for triangle in ((a,b,c),(a,c,d))]
        boxes = [box(),box((1,0,0),(2,1,1))]
        report = self.audit((vertices,triangles),boxes,grid_panels=True)
        self.assertTrue(report['ok'], report)
        self.assertEqual(report['grid_panels']['counts']['faces'],10)

    def test_strict_grid_lines_are_optional_correspondence(self):
        boxes = [box(),box((1,0,0),(2,1,1))]
        crossing = cuboid(hi=(2,1,1))
        self.assertTrue(self.audit(crossing,boxes)['ok'])
        report = self.audit(crossing,boxes,grid_panels=True)
        self.assertFalse(report['ok'])
        self.assertIn('grid_panel_correspondence_failed', self.codes(report))
        self.assertEqual(report['grid_panels']['issues'], ['vertex_count_mismatch'])
        # A same-surface center fan is accepted by default but has extra corners.
        self.assertTrue(self.audit(cuboid(diagonal='fan'))['ok'])
        self.assertFalse(self.audit(cuboid(diagonal='fan'),grid_panels=True)['ok'])

    def test_strict_unexpected_topology_and_limit_fail_closed(self):
        vertices,triangles = cuboid()
        report = self.audit((vertices,triangles[:-1]),grid_panels=True)
        self.assertFalse(report['ok'])
        self.assertEqual(report['grid_panels']['status'],'not_run')
        self.assertFalse(report['grid_panels']['ok'])
        oversized = (vertices, triangles * 171)
        report = self.audit(oversized, grid_panels=True)
        self.assertIn('grid_panel_budget_exceeded', self.codes(report))
        self.assertEqual(report['grid_panels']['status'], 'rejected')
        self.assertFalse(report['grid_panels']['ok'])
        for value in (1, None, 'true'):
            with self.assertRaisesRegex(ValueError,'boolean'):
                self.audit(grid_panels=value)

    def test_touching_overlapping_and_duplicate_boxes_expect_union(self):
        cases = [([box(), box((1,0,0),(2,1,1))], (2,1,1)),
                 ([box(), box((.5,0,0),(1.5,1,1))], (1.5,1,1)),
                 ([box(), box()], (1,1,1)),
                 ([box(), box((.25,.25,.25),(.75,.75,.75))], (1,1,1))]
        for boxes,hi in cases:
            with self.subTest(boxes=boxes):
                self.assertTrue(self.audit(cuboid(hi=hi, diagonal=1), boxes)['ok'])

    def test_internal_faces_and_overlapping_solids_reject(self):
        for lo,hi in [((1,0,0),(2,1,1)), ((.5,0,0),(1.5,1,1)),
                      ((.25,.25,.25),(.75,.75,.75))]:
            mesh = combine(cuboid(), cuboid(lo,hi,diagonal=1))
            report = self.audit(mesh, [box(), box(lo,hi)])
            self.assertFalse(report['ok'])
            self.assertTrue({'triangles_off_expected_surface',
                             'requires_closed_consistently_oriented_manifold'} & self.codes(report), report)

    def test_coincident_alternate_triangulation_shells_reject(self):
        report = self.audit(combine(cuboid(), cuboid(diagonal=1)))
        self.assertTrue(report['obj']['ok'])
        self.assertIn('boundary_shell_count_mismatch', self.codes(report))
        self.assertEqual(report['counts']['actual_boundary_shells'], 2)
        self.assertEqual(report['counts']['expected_boundary_shells'], 1)

    def test_wrong_dimensions_translation_and_units(self):
        for lo,hi in [((0,0,0),(1,1,2)), ((10,0,0),(11,1,1)),
                      ((0,0,0),(1000,1000,1000))]:
            report = self.audit(cuboid(lo,hi))
            self.assertIn('triangles_off_expected_surface', self.codes(report))
            self.assertIn('expected_surface_not_covered', self.codes(report))
        self.assertFalse(self.audit(cuboid(hi=(3,1,2)), [box(hi=(3,2,1))])['ok'])

    def test_concave_union(self):
        # Analytically triangulated L prism, independent of coordinate-cell code.
        outline = [(0,0),(2,0),(2,1),(1,1),(1,2),(0,2)]
        vertices = [(x,y,z) for z in (0,1) for x,y in outline]
        cap = [(0,1,3),(1,2,3),(0,3,5),(3,4,5)]
        triangles = [tuple(reversed(t)) for t in cap]
        triangles.extend(tuple(i+6 for i in t) for t in cap)
        for i in range(6):
            j = (i+1)%6
            triangles.extend(((i,j,j+6),(i,j+6,i+6)))
        report = self.audit((vertices,triangles), [box(hi=(2,1,1)),box((0,1,0),(1,2,1))])
        self.assertTrue(report['ok'], report)

    def test_explicit_distance_tolerance(self):
        moved = cuboid((.0001,0,0),(1.0001,1,1))
        self.assertTrue(self.audit(moved,tolerance=.0002)['ok'])
        self.assertFalse(self.audit(moved,tolerance=.00001)['ok'])

    def test_omitted_face_and_omitted_closed_component(self):
        vertices,triangles = cuboid()
        report = self.audit((vertices,triangles[2:]))
        self.assertIn('requires_closed_consistently_oriented_manifold', self.codes(report))
        report = self.audit(boxes=[box(), box((3,0,0),(4,1,1))])
        self.assertIn('expected_surface_not_covered', self.codes(report))
        self.assertTrue(report['obj']['topology']['closed'])

    def test_reversed_shell_and_single_reversed_triangle(self):
        vertices,triangles = cuboid()
        report = self.audit((vertices,[tuple(reversed(t)) for t in triangles]))
        self.assertIn('triangles_without_outward_match', self.codes(report))
        self.assertTrue(report['obj']['topology']['consistently_oriented'])
        report = self.audit((vertices,[tuple(reversed(triangles[0])), *triangles[1:]]))
        self.assertIn('requires_closed_consistently_oriented_manifold', self.codes(report))

    def test_disconnected_components_and_void_shell_orientation(self):
        report = self.audit(combine(cuboid(), cuboid((3,0,0),(4,1,1))),
                            [box(), box((3,0,0),(4,1,1))])
        self.assertTrue(report['ok'], report)
        # Six slabs describe an outer 3-cube with a 1-cube sealed cavity.
        boxes = [box((0,0,0),(1,3,3)), box((2,0,0),(3,3,3)),
                 box((1,0,0),(2,1,3)), box((1,2,0),(2,3,3)),
                 box((1,1,0),(2,2,1)), box((1,1,2),(2,2,3))]
        inner, triangles = cuboid((1,1,1),(2,2,2))
        mesh = combine(cuboid(hi=(3,3,3)), (inner,[tuple(reversed(t)) for t in triangles]))
        report = self.audit(mesh,boxes)
        self.assertTrue(report['ok'], report)
        self.assertEqual(report['counts']['expected_boundary_shells'], 2)
        wrong = self.audit(combine(cuboid(hi=(3,3,3)), cuboid((1,1,1),(2,2,2))), boxes)
        self.assertIn('triangles_without_outward_match', self.codes(wrong))

    def test_nonmanifold_expected_edge_and_vertex_contacts_reject(self):
        for lo,hi in [((1,1,0),(2,2,1)), ((1,1,1),(2,2,2))]:
            with self.assertRaisesRegex(ValueError, 'nonmanifold'):
                self.audit(boxes=[box(),box(lo,hi)])

    def test_invalid_settings_and_boxes(self):
        for tolerance in (-1, float('nan'), float('inf'), True, 10**1000, '0'):
            with self.subTest(tolerance=str(tolerance)[:20]), self.assertRaises(ValueError):
                self.audit(tolerance=tolerance)
        bad = [[], [box()]*129, [{}], [{'min':[0,0], 'max':[1,1,1]}],
               [box((0,0,0),(0,1,1))], [box((1,0,0),(0,1,1))],
               [box((float('nan'),0,0))], [box((float('inf'),0,0))],
               [box((True,0,0))], [box((10**1000,0,0))],
               [box((0,0,0),(1e-31,1,1))],
               [{'min':[0,0,0], 'max':[1,1,1], 'unit':'m'}]]
        for boxes in bad:
            with self.subTest(boxes=str(boxes)[:80]), self.assertRaises(ValueError):
                self.audit(boxes=boxes)

    def test_budget_guards_before_grid_and_pair_work(self):
        # Every box introduces two coordinate planes per axis, exceeding the
        # compressed-grid limit without allocating the grid.
        boxes = [box((i*2,i*2,i*2),(i*2+1,i*2+1,i*2+1)) for i in range(25)]
        with self.assertRaisesRegex(ValueError, 'grid budget'):
            self.audit(boxes=boxes)
        stock = box((0,0,0), (42,42,42))
        internal = [box((i*2,i*2,i*2), (i*2+1,i*2+1,i*2+1)) for i in range(1,21)]
        with self.assertRaisesRegex(ValueError, 'occupancy budget'):
            self.audit(boxes=[stock]*20 + internal)
        with self.assertRaisesRegex(ValueError, 'rectangle budget'):
            self.audit(boxes=[stock] + internal)
        vertices, triangles = cuboid()
        boxes = [box((i*2,0,0), (i*2+1,1,1)) for i in range(4)]
        report = self.audit((vertices, triangles*500), boxes)
        self.assertIn('distance_pair_budget_exceeded', self.codes(report))
        self.assertIsNone(report['obj'])
        report = self.audit((vertices, triangles*683))
        self.assertIn('obj_budget_exceeded', self.codes(report))

    def test_extreme_obj_coordinates_and_numerical_triangles(self):
        self.assertIn('obj_coordinate_range', self.codes(self.audit(cuboid(hi=(1e31,1,1)))))
        # Finite but numerically unsupported tiny exported edges fail cleanly.
        tiny = cuboid(hi=(1e-31,1,1))
        report = self.audit(tiny, tolerance=2)
        self.assertFalse(report['ok'])
        self.assertIn('degenerate_or_numerically_unsupported_triangles', self.codes(report))
        # Large physical coordinates stay finite and JSON serializable.
        big = box((1e20,-1e20,1e20),(1e20+1e10,-1e20+1e10,1e20+1e10))
        self.assertTrue(self.audit(cuboid(big['min'],big['max']),[big],tolerance=1e5)['ok'])

    def test_no_epsilon_occupancy_at_large_coordinates(self):
        # No representable epsilon probe is needed to classify touching cells.
        start = float(2**52)
        boxes = [box((start,0,0),(start+1,1,1)), box((start+1,0,0),(start+2,1,1))]
        self.assertTrue(self.audit(cuboid((start,0,0),(start+2,1,1)),boxes,tolerance=1)['ok'])

    def test_malformed_obj_remains_parser_error(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'mesh.obj'
            path.write_text('v nan 0 0\nf 1 2 3\n')
            with self.assertRaises(ObjCheckError):
                check_box_union(path,[box()],tolerance=0)


if __name__ == '__main__':
    unittest.main()
