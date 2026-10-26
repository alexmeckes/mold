"""Independent frozen-rounding oracle regression checks; no CLI required."""
import copy
import unittest
from unittest.mock import patch

from test_seam_bevel_mixed_inset import attributed_tetrahedron
from verify_rounded_edge_modeling import complete_fields, expected_positions, rounded_geometry, seam_count


class RoundedOracle(unittest.TestCase):
    def test_analytic_counts(self):
        self.assertEqual(len(expected_positions(False, .125)), 24)
        self.assertEqual(len(expected_positions(True, .125)), 120)

    def test_known_partial_midarc(self):
        points = expected_positions(False, .125)
        self.assertIn([2., 2., -.875], points)
        self.assertIn([1.875, 1.875, -1.], points)

    def test_known_sphere_pole(self):
        points = expected_positions(True, .125)
        self.assertIn([2., 1.875, .875], points)
        self.assertIn([-1.875, -1.875, -1.], points)

    def test_geometry_mutation_and_radius_change_reject(self):
        expected = dict(rounded_counts=[24,44,22], segments=4, position_tolerance_per_radius=2e-6)
        mesh = dict(vertices={str(i): p for i, p in enumerate(expected_positions(False, .125))})
        with patch('verify_rounded_edge_modeling.audit', return_value=dict(counts=[24,44,22])):
            rounded_geometry(mesh, False, .125, expected)
            with self.assertRaises(AssertionError):
                rounded_geometry(mesh, False, .25, expected)
            mesh['vertices']['0'][0] += .00001
            with self.assertRaises(AssertionError):
                rounded_geometry(mesh, False, .125, expected)

    def test_fields_and_seams(self):
        mesh = attributed_tetrahedron()
        for face in mesh['faces'].values():
            face['material'] = 3
        complete_fields(mesh)
        with self.assertRaises(AssertionError):
            seam_count(mesh)
        first = next(iter(mesh['faces']))
        mesh['game_attributes']['uv1'][first][0] = [1., 1.]
        self.assertGreater(seam_count(mesh), 0)
        altered = copy.deepcopy(mesh)
        altered['game_attributes']['colors'][first][0] = [0.,0.,0.,1.]
        with self.assertRaises(AssertionError):
            complete_fields(altered)
        del mesh['game_attributes']['uv1'][first]
        with self.assertRaises(AssertionError):
            complete_fields(mesh)


if __name__ == '__main__':
    unittest.main()
