"""Independent box-difference audits: synthetic OBJ and exact CPU expectations."""
from fractions import Fraction as F
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]/'sdk/python'))
sys.path.insert(0, str(Path(__file__).resolve().parent))
from mold._legacy import mesh_box_check
from mold._legacy.mesh_box_check import check_box_difference
from mold._legacy.mesh_export_checks import check_export
from mold._legacy.mesh_solid_policy import box_difference_policy
from test_mesh_box_check import box, cuboid, combine


def tunnel():
    # Explicit outer/inner loops of a square through-hole. Caps each have four
    # quadrilateral strips; no compressed-grid expectation code is used here.
    outside = [(0,0),(3,0),(3,3),(0,3)]
    inside = [(1,1),(2,1),(2,2),(1,2)]
    vertices = [(x,y,z) for z in (0,1) for loop in (outside,inside) for x,y in loop]
    faces = []
    for i in range(4):
        j = (i+1)%4
        faces.extend([(i,j,j+8,i+8), (i+4,i+12,j+12,j+4),
                      (i,i+4,j+4,j), (i+8,j+8,j+12,i+12)])
    triangles = [t for a,b,c,d in faces for t in ((a,b,c),(a,c,d))]
    return vertices, triangles


def gridded_cavity():
    # Split the six faces of the authored outer 3-cube into 3x3 panels.
    # Its separately authored inner cube has inward winding. This fixture does
    # not use the checker expectation, constructor, or occupancy classifier.
    corners, _ = cuboid(hi=(3,3,3))
    loops = [(0,3,2,1), (4,5,6,7), (0,1,5,4),
             (1,2,6,5), (2,3,7,6), (3,0,4,7)]
    points, indices, triangles = [], {}, []
    def vertex(p):
        if p not in indices:
            indices[p] = len(points)
            points.append(p)
        return indices[p]
    for a,b,_,d in loops:
        def at(u,v):
            return tuple(corners[a][axis]+u*(corners[b][axis]-corners[a][axis])/3
                         +v*(corners[d][axis]-corners[a][axis])/3 for axis in range(3))
        for u in range(3):
            for v in range(3):
                ia,ib,ic,id_ = [vertex(at(x,y)) for x,y in ((u,v),(u+1,v),(u+1,v+1),(u,v+1))]
                triangles.extend(((ia,ib,ic),(ia,ic,id_)))
    inside, faces = cuboid((1,1,1),(2,2,2))
    return combine((points,triangles), (inside,[tuple(reversed(t)) for t in faces]))


class BoxDifferencePolicyTests(unittest.TestCase):
    def options(self):
        return dict(tolerance=1e-8, volume_tolerance=1e-8, max_triangles=512)

    def assert_volume(self, policy, exact):
        interval = policy['checks']['volume']
        self.assertLessEqual(F(interval['min']), exact)
        self.assertGreaterEqual(F(interval['max']), exact)

    def audit(self, mesh, boxes, cutters, **options):
        vertices, triangles = mesh
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'mesh.obj'
            path.write_text(''.join('v '+' '.join(map(str,p))+'\n' for p in vertices)+
                            ''.join('f '+' '.join(str(i+1) for i in t)+'\n' for t in triangles))
            result = check_box_difference(path, boxes, cutters, tolerance=0, **options)
            json.dumps(result, allow_nan=False)
            return result

    def codes(self, result):
        return {issue['code'] for issue in result['issues']}

    def test_exact_topology_and_volume_cavity_tunnel_pocket_split(self):
        cases = [(box(hi=(3,3,3)), box((1,1,1),(2,2,2)), 26, 2, 4),
                 (box(hi=(3,3,1)), box((1,1,-1),(2,2,2)), 8, 1, 0),
                 (box(hi=(3,3,3)), box((1,1,2),(2,2,4)), 26, 1, 2),
                 (box(hi=(3,3,3)), box((1,-1,-1),(2,4,4)), 18, 2, 4)]
        for additive, cutter, volume, shells, euler in cases:
            with self.subTest(cutter=cutter):
                p = box_difference_policy([additive], [cutter], **self.options())
                self.assert_volume(p, F(volume))
                self.assertEqual(p['checks']['components'], shells)
                self.assertEqual(p['checks']['euler_characteristic'], euler)
                self.assertEqual(p['export_checks'], {'box_difference': {
                    'boxes': [additive], 'cutters': [cutter], 'tolerance': 1e-8,
                    'grid_panels': False}})

    def test_cutter_union_duplicate_overlap_and_ineffective_member(self):
        boxes = [box(hi=(4,1,1)), box((1,0,0),(3,1,1))]
        cutters = [box((1,0,0),(2.5,1,1)), box((2,0,0),(3,1,1)),
                   box((2,0,0),(3,1,1)), box((10,0,0),(11,1,1))]
        policy = box_difference_policy(boxes, cutters, **self.options())
        self.assert_volume(policy, F(2))
        self.assertEqual(policy['checks']['components'], 2)
        mesh = combine(cuboid(), cuboid((3,0,0),(4,1,1)))
        self.assertTrue(self.audit(mesh, boxes, cutters)['ok'])

    def test_surviving_bounds_and_authored_f64_volume(self):
        start = float(2**52)
        policy = box_difference_policy([box((start,0,0),(start+3,1,1))],
                                      [box((start+1,0,0),(start+2,1,1))], **self.options())
        self.assert_volume(policy, F(2))
        boxes, cutters = [box(hi=(.3,1,1))], [box(hi=(.1,1,1))]
        policy = box_difference_policy(boxes, cutters, **self.options())
        self.assert_volume(policy, F(.3)-F(.1))
        self.assertEqual(policy['checks']['bounds']['min'], [.1,0,0])
        self.assertEqual(policy['checks']['bounds']['max'], [.3,1,1])
        boxes[0]['max'][0] = 9
        cutters[0]['max'][0] = 8
        retained = policy['export_checks']['box_difference']
        self.assertEqual(retained['boxes'][0]['max'][0], .3)
        self.assertEqual(retained['cutters'][0]['max'][0], .1)

    def test_physical_cavity_and_wrong_interior_winding(self):
        boxes, cutters = [box(hi=(3,3,3))], [box((1,1,1),(2,2,2))]
        points, triangles = cuboid((1,1,1),(2,2,2))
        cavity = (points, [tuple(reversed(t)) for t in triangles])
        self.assertTrue(self.audit(combine(cuboid(hi=(3,3,3)), cavity), boxes, cutters)['ok'])
        bad = self.audit(combine(cuboid(hi=(3,3,3)), cuboid((1,1,1),(2,2,2))), boxes, cutters)
        self.assertIn('triangles_without_outward_match', self.codes(bad))
        omitted = self.audit(cuboid(hi=(3,3,3)), boxes, cutters)
        self.assertIn('boundary_shell_count_mismatch', self.codes(omitted))
        self.assertIn('expected_surface_not_covered', self.codes(omitted))

    def test_physical_tunnel_and_wrong_filled_solid(self):
        boxes, cutters = [box(hi=(3,3,1))], [box((1,1,-1),(2,2,2))]
        report = self.audit(tunnel(), boxes, cutters)
        self.assertTrue(report['ok'], report)
        self.assertEqual(report['counts']['actual_euler_characteristic'], 0)
        wrong = self.audit(cuboid(hi=(3,3,1)), boxes, cutters)
        self.assertIn('euler_characteristic_mismatch', self.codes(wrong))
        self.assertIn('triangles_off_expected_surface', self.codes(wrong))

    def test_internal_surfaces_and_whole_shell_reversal_reject(self):
        boxes, cutters = [box(hi=(2,1,1))], [box((1,0,0),(2,1,1))]
        mesh = combine(cuboid(), cuboid((.2,.2,.2),(.4,.4,.4)))
        report = self.audit(mesh, boxes, cutters)
        self.assertIn('triangles_off_expected_surface', self.codes(report))
        points, triangles = cuboid()
        report = self.audit((points, [tuple(reversed(t)) for t in triangles]), boxes, cutters)
        self.assertIn('triangles_without_outward_match', self.codes(report))

    def test_grid_panels_both_diagonals_and_extra_corners(self):
        boxes, cutters = [box(hi=(2,1,1))], [box((1,0,0),(2,1,1))]
        for diagonal in (0,1):
            report = self.audit(cuboid(diagonal=diagonal), boxes, cutters, grid_panels=True)
            self.assertTrue(report['ok'], report)
            self.assertEqual(report['grid_panels']['scope'], 'exposed_grid_rectangle_correspondence')
        self.assertTrue(self.audit(cuboid(diagonal='fan'), boxes, cutters)['ok'])
        self.assertFalse(self.audit(cuboid(diagonal='fan'), boxes, cutters, grid_panels=True)['ok'])

    def test_grid_panels_cover_internal_cavity_faces(self):
        boxes, cutters = [box(hi=(3,3,3))], [box((1,1,1),(2,2,2))]
        policy = box_difference_policy(boxes, cutters, grid_panels=True, **self.options())
        self.assert_volume(policy, F(26))
        report = self.audit(gridded_cavity(), boxes, cutters, grid_panels=True)
        self.assertTrue(report['ok'], report)
        self.assertEqual(report['counts']['exposed_rectangles'], 60)
        self.assertTrue(report['grid_panels']['ok'])

    def test_export_router_and_retained_policy(self):
        boxes, cutters = [box(hi=(2,1,1))], [box((1,0,0),(2,1,1))]
        policy = box_difference_policy(boxes, cutters, grid_panels=True, **self.options())
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'mesh.obj'
            points, triangles = cuboid()
            path.write_text(''.join('v '+' '.join(map(str,p))+'\n' for p in points)+
                            ''.join('f '+' '.join(str(i+1) for i in t)+'\n' for t in triangles))
            report = check_export(path, policy['export_checks'], mesh=None, scale=None)
            self.assertTrue(report['box_difference']['ok'])
            for invalid in ({'boxes':boxes, 'tolerance':0},
                            {'boxes':boxes, 'cutters':cutters, 'tolerance':0, 'wrong':True}):
                with self.assertRaises(ValueError):
                    check_export(path, {'box_difference': invalid}, mesh=None, scale=None)

    def test_empty_ineffective_and_nonmanifold_reject(self):
        for cutters in ([box()], [box((-1,-1,-1),(2,2,2))]):
            with self.assertRaisesRegex(ValueError, 'retain positive material'):
                box_difference_policy([box()], cutters, **self.options())
        for cutter in (box((1,0,0),(2,1,1)), box((3,3,3),(4,4,4))):
            with self.assertRaisesRegex(ValueError, 'effective overall subtraction'):
                box_difference_policy([box()], [cutter], **self.options())
        with self.assertRaisesRegex(ValueError, 'nonmanifold'):
            box_difference_policy([box(hi=(2,2,1))],
                                  [box((1,0,0),(2,1,1)), box((0,1,0),(1,2,1))],
                                  **self.options())

    def test_invalid_inputs_and_all_work_budgets(self):
        for bad in ([], [box()]*129, [{}], [box(hi=(True,1,1))],
                    [box(hi=(float('inf'),1,1))], [box(hi=(1e-31,1,1))],
                    [box(hi=(10**1000,1,1))]):
            for boxes, cutters in ((bad,[box()]), ([box()],bad)):
                with self.assertRaises(ValueError):
                    box_difference_policy(boxes, cutters, **self.options())
        for option in ({'tolerance':True}, {'grid_panels':1},
                       {'volume_tolerance':-1}, {'max_triangles':True}):
            with self.assertRaises(ValueError):
                box_difference_policy([box(hi=(2,1,1))], [box()], **(self.options()|option))
        for name, value, message in (('MAX_GRID_CELLS',1,'grid budget'),
                                     ('MAX_OCCUPANCY_VISITS',1,'occupancy budget'),
                                     ('MAX_RECTANGLES',1,'rectangle budget')):
            with patch.object(mesh_box_check,name,value), self.assertRaisesRegex(ValueError,message):
                box_difference_policy([box(hi=(2,1,1))], [box()], **self.options())
        additive = [box((i*2,0,0), (i*2+1,1,1)) for i in range(4)]
        vertices, triangles = cuboid((2,0,0), (3,1,1))
        report = self.audit((vertices, triangles*650), additive, [box()])
        self.assertIn('distance_pair_budget_exceeded', self.codes(report))
        self.assertIsNone(report['obj'])
        report = self.audit((vertices, triangles*683), additive, [box()])
        self.assertIn('obj_budget_exceeded', self.codes(report))
        report = self.audit((vertices, triangles*171), additive, [box()], grid_panels=True)
        self.assertIn('grid_panel_budget_exceeded', self.codes(report))


if __name__ == '__main__':
    unittest.main()
