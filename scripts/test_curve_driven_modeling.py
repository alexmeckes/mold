"""Independent oracle calibration; no CLI/executor required."""
import math
import struct
import copy
import unittest
from verify_woodland import check_frame
from verify_curve_driven_modeling import cubic, tangent, walk_samples, repeat_frames, sweep_volume, recipe, closed_samples


class CurveOracleTests(unittest.TestCase):
    def test_exact_endpoint_and_midpoint_landmarks(self):
        cp=[[0,0,0],[2,0,0],[4,0,1],[6,0,1]]
        self.assertEqual(cubic(cp,0),[0,0,0])
        self.assertEqual(cubic(cp,1),[6,0,1])
        self.assertEqual(cubic(cp,.5),[3,0,.5])
        self.assertEqual(tangent(cp,0),[1,0,0])
        self.assertEqual(tangent(cp,1),[1,0,0])
        self.assertAlmostEqual(math.dist(tangent(cp,.5),[4/math.sqrt(17),0,1/math.sqrt(17)]),0)

    def test_straight_repeat_margins_and_closed_seam(self):
        frames,total=repeat_frames(0)
        self.assertEqual(total,6)
        self.assertEqual([p[0] for p,_ in frames],[.25,1.625,3,4.375,5.75])
        self.assertTrue(all(t==[1,0,0] for _,t in frames))
        samples=closed_samples(recipe(1,.06)['program'])
        self.assertEqual(len(samples),48)
        self.assertEqual(len({tuple(p) for p,_ in samples}),48)

    def test_presentation_maps_source_y_to_model_z(self):
        spec=recipe(1,.06)
        frame=spec['assembly']['instances'][1]['placement']['frame']
        p=[32,.03,0]
        world=[sum(a*b for a,b in zip(row,p))+offset for row,offset in zip(frame['rotation'],frame['translation'])]
        self.assertEqual(world,[0,.8,.93])
        self.assertEqual(frame['rotation'],[[1,0,0],[0,0,-1],[0,1,0]])

    def test_frame_check_keeps_authored_f64_and_rejects_one_ulp_edit(self):
        authored=recipe(1,.06)['assembly']['instances'][1]['placement']['frame']
        actual=copy.deepcopy(authored)
        actual['translation']=[struct.unpack('<f',struct.pack('<f',v))[0] for v in authored['translation']]
        check_frame(actual,authored)
        self.assertEqual(authored['translation'],[-32,.8,.9])
        bits=struct.unpack('<I',struct.pack('<f',actual['translation'][1]))[0]
        actual['translation'][1]=struct.unpack('<f',struct.pack('<I',bits+1))[0]
        with self.assertRaises(AssertionError):check_frame(actual,authored)

    def test_straight_sweep_volume_analytic(self):
        self.assertAlmostEqual(sweep_volume(walk_samples(0),.15,1.4),6*.15*1.4)
        self.assertAlmostEqual(sweep_volume(walk_samples(0,0,.4),.06,.06),2.4*.06*.06)


if __name__=='__main__':unittest.main()
