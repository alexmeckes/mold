"""Acceptance-boundary regressions for the native comparison, without Blender."""
import copy
import unittest

import blender_compare


def mesh(unit_chart=False, seams=False):
    uv = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]] if unit_chart else [
        [2., 0.], [3., 0.], [3., 0.], [2., 0.]]
    return dict(
        vertices=[[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]],
        faces=[dict(vertices=[0, 1, 2, 3], uv0=copy.deepcopy(uv),
                    uv1=copy.deepcopy(uv), colors=[[0.2, 0.4, 0.8, 1.]] * 4,
                    material=7, smooth=True)],
        edges=[dict(vertices=[a, b], seam=seams, crease=0.)
               for a, b in [(0, 1), (1, 2), (2, 3), (3, 0)]],
        triangles=[[0, 1, 2], [0, 2, 3]],
    )


class BlenderComparisonTests(unittest.TestCase):
    def exact(self, native, kernel):
        comparison = blender_compare.compare(native, kernel)
        blender_compare.assert_field_policy(dict(comparison='exact'), comparison, kernel)
        return comparison

    def unit_policy(self, native, kernel):
        comparison = blender_compare.compare(native, kernel)
        return blender_compare.assert_field_policy(
            dict(comparison='unit_side_charts', expected_uv_difference_faces=1),
            comparison, kernel)

    def test_identical_geometry_fields_and_edges_are_accepted(self):
        original = mesh()
        self.exact(original, copy.deepcopy(original))

    def test_wrong_vertex_position_is_rejected(self):
        native = mesh()
        kernel = copy.deepcopy(native)
        kernel['vertices'][2][2] = 0.01
        with self.assertRaises(AssertionError):
            self.exact(native, kernel)

    def test_reversed_polygon_orientation_is_rejected(self):
        native = mesh()
        kernel = copy.deepcopy(native)
        kernel['faces'][0]['vertices'].reverse()
        with self.assertRaises(AssertionError):
            self.exact(native, kernel)

    def test_wrong_corner_uv_is_rejected(self):
        native = mesh()
        kernel = copy.deepcopy(native)
        kernel['faces'][0]['uv0'][2][0] += 0.1
        with self.assertRaises(AssertionError):
            self.exact(native, kernel)

    def test_wrong_material_is_rejected(self):
        native = mesh()
        kernel = copy.deepcopy(native)
        kernel['faces'][0]['material'] = 8
        with self.assertRaises(AssertionError):
            self.exact(native, kernel)

    def test_expected_unit_chart_and_complete_perimeter_seams_are_accepted(self):
        differences = self.unit_policy(mesh(), mesh(unit_chart=True, seams=True))
        self.assertTrue(differences)

    def test_unexpected_crease_cannot_hide_inside_documented_seam_difference(self):
        kernel = mesh(unit_chart=True, seams=True)
        kernel['edges'][0]['crease'] = 0.5
        with self.assertRaises(AssertionError):
            self.unit_policy(mesh(), kernel)

    def test_missing_one_expected_perimeter_seam_is_rejected(self):
        kernel = mesh(unit_chart=True, seams=True)
        kernel['edges'][0]['seam'] = False
        with self.assertRaises(AssertionError):
            self.unit_policy(mesh(), kernel)


if __name__ == '__main__':
    unittest.main()
