"""Acceptance-boundary regressions for the native comparison, without Blender."""
import copy
import json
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


    def test_derived_triangle_mismatch_is_separate_from_polygon_match(self):
        native = mesh()
        kernel = copy.deepcopy(native)
        native['triangles'] = [[0, 1, 3], [1, 2, 3]]
        comparison = blender_compare.compare(native, kernel)
        self.assertTrue(comparison['geometry_and_oriented_polygon_topology_match'])
        self.assertFalse(comparison['derived_triangle_topology_match'])
        differences = blender_compare.assert_field_policy(
            dict(comparison='affine_join_diagonal', representation_note='Stored diagonal differs from native derived tessellation.'),
            comparison, kernel)
        self.assertTrue(differences)

    def test_affine_join_cannot_claim_warped_tessellation_parity(self):
        kernel = mesh()
        kernel['vertices'][2][2] = 0.25
        comparison = blender_compare.compare(copy.deepcopy(kernel), kernel)
        with self.assertRaisesRegex(AssertionError, 'warped'):
            blender_compare.assert_field_policy(
                dict(comparison='affine_join_diagonal', representation_note='n/a'), comparison, kernel)

    def test_affine_join_cannot_claim_nonaffine_field_tessellation_parity(self):
        kernel = mesh()
        kernel['faces'][0]['uv0'][2][0] += 0.25
        comparison = blender_compare.compare(copy.deepcopy(kernel), kernel)
        with self.assertRaisesRegex(AssertionError, 'non-affine'):
            blender_compare.assert_field_policy(
                dict(comparison='affine_join_diagonal', representation_note='n/a'), comparison, kernel)

    def test_forced_triangle_diagonal_is_checked_by_oriented_faces(self):
        original = mesh()
        def triangles(indices):
            result = copy.deepcopy(original)
            face = original['faces'][0]
            result['faces'] = []
            for triangle in indices:
                child = dict(vertices=triangle, material=face['material'], smooth=face['smooth'])
                for channel in ['uv0', 'uv1', 'colors']:
                    child[channel] = [face[channel][i] for i in triangle]
                result['faces'].append(child)
            return result
        with self.assertRaisesRegex(AssertionError, 'oriented face topology'):
            blender_compare.compare(triangles([[0, 1, 2], [0, 2, 3]]),
                                    triangles([[0, 1, 3], [1, 2, 3]]))

    def test_nonzero_source_crease_inheritance_must_match(self):
        native = mesh(seams=True)
        for edge in native['edges']:
            edge['crease'] = 0.625
        kernel = copy.deepcopy(native)
        self.exact(native, kernel)
        kernel['edges'][0]['crease'] = 0.
        with self.assertRaises(AssertionError):
            self.exact(native, kernel)

    def test_topology_extension_preserves_all_eleven_original_fixtures(self):
        original = json.loads((blender_compare.ROOT / 'artifacts/local-mesh-modeling/blender-fixtures.json').read_text())
        extended = json.loads((blender_compare.ROOT / 'artifacts/topology-editing/blender-fixtures.json').read_text())
        self.assertEqual(len(original['fixtures']), 11)
        self.assertEqual(extended['fixtures'][:11], original['fixtures'])
        self.assertEqual(len(extended['fixtures']), 18)
        operations = {fixture['operation']['kind'] for fixture in extended['fixtures'][11:]}
        self.assertEqual(operations, {'triangulate_faces', 'triangles_to_quads', 'vertex_slide', 'rip_edges', 'rip_vertices'})


    def test_attached_side_root_keeps_authored_unmarked_seam(self):
        native = mesh()
        kernel = mesh(unit_chart=True, seams=True)
        kernel['edges'][0]['seam'] = False
        fixture = dict(comparison='unit_attached_side_charts', expected_uv_difference_faces=1,
                       points=copy.deepcopy(kernel['vertices']),
                       operation=dict(edge_indices=[[0, 1]]))
        comparison = blender_compare.compare(native, kernel)
        self.assertTrue(blender_compare.assert_field_policy(fixture, comparison, kernel))
        for mutation in ['root', 'generated']:
            broken = copy.deepcopy(kernel)
            broken['edges'][0 if mutation == 'root' else 1]['seam'] = mutation == 'root'
            comparison = blender_compare.compare(native, broken)
            with self.assertRaises(AssertionError):
                blender_compare.assert_field_policy(fixture, comparison, broken)

    def test_shaping_extension_preserves_all_eighteen_prior_fixtures(self):
        prior = json.loads((blender_compare.ROOT / 'artifacts/topology-editing/blender-fixtures.json').read_text())
        extended = json.loads((blender_compare.ROOT / 'artifacts/mesh-shaping/blender-fixtures.json').read_text())
        self.assertEqual(extended['fixtures'][:18], prior['fixtures'])
        self.assertEqual(len(extended['fixtures']), 23)
        additions = extended['fixtures'][18:]
        self.assertEqual({f['operation']['kind'] for f in additions}, {'shrink_fatten', 'spin_extrude'})
        normal_modes = {f['operation']['normal_mode'] for f in additions
                        if f['operation']['kind'] == 'shrink_fatten'}
        self.assertEqual(normal_modes, {'angle_weighted'})
        unavailable = extended['unsupported_native_comparisons']
        self.assertEqual({f['operation'] for f in unavailable}, {'circularize_loop', 'space_loop'})
        self.assertTrue(all(f['status'] == 'not_compared' for f in unavailable))

    def test_spin_analytic_expectations_are_independent_closed_forms(self):
        extended = json.loads((blender_compare.ROOT / 'artifacts/mesh-shaping/blender-fixtures.json').read_text())
        for fixture in extended['fixtures'][18:]:
            op = fixture['operation']
            if op['kind'] == 'spin_extrude':
                n, theta = op['segments'], blender_compare.math.radians(op['angle_degrees'])
                self.assertAlmostEqual(fixture['expected']['area'],
                                       4+4*n*abs(blender_compare.math.sin(theta/(2*n))))
                self.assertAlmostEqual(fixture['expected']['signed_volume'],
                                       (2/3)*(n*blender_compare.math.sin(theta/n)-2*blender_compare.math.sin(theta)))


if __name__ == '__main__':
    unittest.main()
