import math
import unittest
from diagnose_dimensional_normal_chart import inverse


class InverseChartDiagnostic(unittest.TestCase):

    def test_recovers_signed_relief_and_triangle_baseline(self):
        points = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
        normals = [[0.0, 0.0, 1.0]] * 3
        hit = inverse([0.2, 0.3, -0.4], points, normals)
        self.assertAlmostEqual(hit['signed_relief'], -0.4)
        self.assertEqual(hit['base'], [0.2, 0.3, 0.0])
        self.assertIsNone(inverse([0.2, 0.3, 1.1], points, normals))
        self.assertIsNone(inverse([2.0, 2.0, 0.0], points, normals))

    def test_inverse_recovers_offset_that_changes_world_transverse_coordinate(self):
        points = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.1], [0.0, 1.0, 0.0]]
        normals = [[0.0, 0.0, 1.0], [-0.2, 0.0, math.sqrt(0.96)], [0.0, 0.0, 1.0]]
        weights = [0.5, 0.3, 0.2]
        base = [sum((w * p[k] for (w, p) in zip(weights, points))) for k in range(3)]
        n = [sum((w * p[k] for (w, p) in zip(weights, normals))) for k in range(3)]
        length = math.sqrt(sum((x * x for x in n)))
        n = [x / length for x in n]
        point = [b + 0.4 * x for (b, x) in zip(base, n)]
        self.assertNotEqual(point[0], base[0])
        hit = inverse(point, points, normals)
        for (a, b) in zip(hit['base'], base):
            self.assertAlmostEqual(a, b, places=9)
        self.assertAlmostEqual(hit['signed_relief'], 0.4, places=9)

if __name__ == '__main__':
    unittest.main()
