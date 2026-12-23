"""Independent sampled-path oracle calibration; no model executor."""
import copy
import math
import unittest
from verify_woodland import check_frame
from verify_path_shaping import rounded, paths, split, length, at_distance, offset, panel_points, sweep_rings, rectangle, volume_from_rings, recipe, geometry_checks

class PathOracleTests(unittest.TestCase):
    def test_circular_landmarks_and_chord_length(self):
        p=rounded(1)
        self.assertAlmostEqual(math.dist(p[1],[3,0,0]),0)
        self.assertAlmostEqual(math.dist(p[5],[3+math.sqrt(.5),1-math.sqrt(.5),0]),0)
        self.assertAlmostEqual(math.dist(p[-2],[4,1,0]),0)
        self.assertAlmostEqual(length(p),6+16*math.sin(math.pi/32))
        self.assertLess(length(p),6+math.pi/2)
    def test_distance_opening_and_offset_landmarks(self):
        p=paths(.75,.6)
        self.assertAlmostEqual(p['opening_before'][-1][0],1.2)
        self.assertAlmostEqual(p['opening_after'][0][0],1.8)
        self.assertAlmostEqual(p['left_path'][0][1],.25)
        self.assertAlmostEqual(p['right_path'][0][1],-.25)
        a,b=split(p['rounded'],2)
        self.assertEqual(a[-1],b[0]);self.assertAlmostEqual(length(a),2)
        self.assertAlmostEqual(length(a)+length(b),length(p['rounded']))
    def test_straight_volume_and_preserved_rib(self):
        p=sweep_rings([[0,0,0],[3,0,0]],rectangle(2,4))
        self.assertAlmostEqual(volume_from_rings(p,4),24)
        rib=panel_points([[0,0,0],[6,0,0]])
        self.assertEqual(len(rib),200)
        self.assertAlmostEqual(volume_from_rings(rib,8),6*(.5*.05+.16*.07),places=7)
        self.assertAlmostEqual(max(q[2] for q in rib),.12,places=7)
    def test_controls_do_not_mutate_fixture(self):
        a=recipe(.75,.6);b=recipe(1,1)
        self.assertEqual(a['program']['parameters']['radius']['value'],.75)
        self.assertEqual(b['program']['parameters']['radius']['value'],1)
        self.assertEqual(a['assembly'],b['assembly'])
    def test_perturbed_assembly_frame_is_rejected(self):
        expected=recipe(.75,.6)['assembly']['instances'][3]['placement']['frame']
        self.assertEqual(expected['translation'][2],.2)
        shifted=copy.deepcopy(expected);shifted['translation'][2]-=.03
        with self.assertRaises(AssertionError):check_frame(shifted,expected)
        tilted=copy.deepcopy(expected);tilted['rotation'][2][0]=.01
        with self.assertRaises(AssertionError):check_frame(tilted,expected)

    def test_expected_panel_geometry_is_radius_sensitive(self):
        a=panel_points(rounded(.75));b=panel_points(rounded(1))
        self.assertEqual(a[0],b[0]);self.assertNotEqual(a[88],b[88])
        self.assertEqual(len(a[-1]),len(b[-1]))
        for actual,expected in zip(a[-1],b[-1]):
            self.assertAlmostEqual(actual,expected,places=12)

if __name__=='__main__':unittest.main()
