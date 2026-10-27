"""Independent checker calibration for the courtyard's continuous triangle overlay."""
import unittest
from verify_environment_courtyard import TerrainOracle, conforming_approach, clip, signed_area, outline_checks


class OverlayChecks(unittest.TestCase):
    def test_clipping_has_known_area(self):
        rectangle = [[-1, -1], [1, -1], [1, 1], [-1, 1]]
        triangle = [[0, -2], [2, 0], [0, 2]]
        self.assertAlmostEqual(signed_area(clip(rectangle, triangle)), 2.)

    def test_exact_sloped_surface_plus_offset_passes(self):
        source = [[0, 0, 0], [2, 0, 1], [0, 2, .5]]
        candidate = [[x, y, z + .125] for x, y, z in source]
        report = conforming_approach([candidate], TerrainOracle([source]), .125)
        self.assertLess(report['max_height_error'], 1e-12)

    def test_overlay_detects_interior_ridge_missed_by_endpoint_checks(self):
        terrain = TerrainOracle([
            [[-1, -1, 0], [0, -1, 1], [0, 1, 1]],
            [[-1, -1, 0], [0, 1, 1], [-1, 1, 0]],
            [[0, -1, 1], [1, -1, 0], [1, 1, 0]],
            [[0, -1, 1], [1, 1, 0], [0, 1, 1]],
        ])
        # Every candidate vertex is at the correct terrain height + offset,
        # but the large triangles incorrectly bridge the ridge interior.
        candidate = [
            [[-1, -1, .1], [1, -1, .1], [1, 1, .1]],
            [[-1, -1, .1], [1, 1, .1], [-1, 1, .1]],
        ]
        for triangle in candidate:
            for x, y, z in triangle:
                self.assertAlmostEqual(z - terrain.sample(x, y), .1)
        with self.assertRaisesRegex(AssertionError, 'overlay height'):
            conforming_approach(candidate, terrain, .1)

    def test_missing_coverage_rejects(self):
        terrain = TerrainOracle([[[0, 0, 0], [1, 0, 0], [0, 1, 0]]])
        with self.assertRaisesRegex(AssertionError, 'overlay coverage'):
            conforming_approach([[[0, 0, .1], [2, 0, .1], [0, 2, .1]]], terrain, .1)

    def test_authored_outline_accepts_its_triangulated_surface(self):
        triangles = [[[0, 0, 1], [1, 0, 1], [1, 1, 1]],
                     [[0, 0, 1], [1, 1, 1], [0, 1, 1]]]
        result = outline_checks(triangles, [[0, 0], [1, 0], [1, 1], [0, 1]])
        self.assertEqual(result['boundary_edges'], 4)
        self.assertEqual(result['max_authored_segment_distance'], 0)

    def test_equal_area_shifted_outline_rejects(self):
        triangles = [[[0, 0, 1], [1, 0, 1], [1, 1, 1]],
                     [[0, 0, 1], [1, 1, 1], [0, 1, 1]]]
        with self.assertRaisesRegex(AssertionError, 'authored outline'):
            outline_checks(triangles, [[1, 0], [2, 0], [2, 1], [1, 1]])

    def test_wrong_vertical_offset_rejects(self):
        source = [[0, 0, 0], [1, 0, 0], [0, 1, 0]]
        with self.assertRaisesRegex(AssertionError, 'overlay height'):
            conforming_approach([[[x, y, z + .2] for x, y, z in source]], TerrainOracle([source]), .1)


if __name__ == '__main__':
    unittest.main()
