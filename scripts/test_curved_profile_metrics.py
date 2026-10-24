import math
import unittest

from curved_profile_metrics import hermite, measure


class CurvedProfileMetricsTests(unittest.TestCase):
    def test_hermite_endpoints_and_slopes(self):
        for a, b in [(0., 0.), (-.5, -1.5), (-1., -1.)]:
            self.assertEqual(hermite(0., a, b), 1.)
            self.assertEqual(hermite(1., a, b), 0.)
            h = 1e-6
            self.assertAlmostEqual((hermite(h, a, b)-1)/h, a, places=4)
            self.assertAlmostEqual(-hermite(1-h, a, b)/h, b, places=4)

    def test_plane_has_zero_target_error(self):
        mesh = dict(vertices={'1':[0,0,0], '2':[1,0,2], '3':[1,1,5], '4':[0,1,3]},
                    faces={'1':dict(vertices=[1,2,3,4], quad_diagonal='zero_two')})
        region = dict(x_min=0., x_max=1., y_min=0., y_max=1., nx=9, ny=9)
        result = measure(mesh, region, lambda x, y:2*x+3*y)
        self.assertEqual(result['samples'], 81)
        self.assertLess(result['height_error_max'], 1e-12)
        self.assertLess(result['normal_error_max_degrees'], 1e-10)
        self.assertLess(result['finite_normal_variation_max_radians_per_unit'], 1e-10)
        tilted = measure(mesh, region, lambda x, y:0.)
        self.assertAlmostEqual(tilted['normal_error_rms_degrees'], math.degrees(math.atan(math.sqrt(13))))


if __name__ == '__main__':
    unittest.main()
