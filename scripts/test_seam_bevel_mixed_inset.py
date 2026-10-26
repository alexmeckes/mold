"""Regression checks for new workflow evidence, independent of geometry execution."""
import copy
import unittest

from test_core_primitive_composition import tetrahedron
from verify_seam_bevel_mixed_inset import final_checks, retained_outside, shell_normals, shell_normal_offsets


def attributed_tetrahedron():
    mesh = tetrahedron()
    mesh['game_attributes'] = dict(
        colors={key: [[.25,.5,.75,1.]]*3 for key in mesh['faces']},
        uv1={key: [[0.,0.]]*3 for key in mesh['faces']})
    return mesh


class CompositionEvidence(unittest.TestCase):
    def test_independent_topology_and_attributes(self):
        report = final_checks(attributed_tetrahedron(), dict(
            counts=[4,6,4],closed=True,euler_characteristic=2))
        self.assertAlmostEqual(report['signed_volume'], 1/6)

    def test_outside_geometry_must_stay_exact(self):
        source = attributed_tetrahedron()
        changed = copy.deepcopy(source)
        changed['vertices']['4'][2] += .125
        with self.assertRaises(AssertionError):
            retained_outside(source, changed, {'0'})

    def test_outside_optional_field_must_stay_exact(self):
        source = attributed_tetrahedron()
        changed = copy.deepcopy(source)
        changed['game_attributes']['uv1']['1'] = [[1.,0.]]*3
        with self.assertRaises(AssertionError):
            retained_outside(source, changed, {'0'})

    def test_incomplete_color_coverage_rejects(self):
        mesh = attributed_tetrahedron()
        mesh['game_attributes']['colors'].pop('0')
        with self.assertRaises(AssertionError):
            final_checks(mesh, dict(counts=[4,6,4],closed=True,euler_characteristic=2))


class FrozenRidgeNormalPolicy(unittest.TestCase):
    def source(self):
        return dict(vertices={'1': [-2.,-2.,0.], '2': [0.,-2.,.25], '3': [2.,-2.,0.],
                              '4': [-2.,2.,0.], '5': [0.,2.,.25], '6': [2.,2.,0.]},
                    faces={'1': dict(vertices=[1,2,5,4]), '2': dict(vertices=[2,3,6,5])})

    def test_first_ear_differs_from_zero_two_at_shared_ridge(self):
        source = self.source()
        normals, _ = shell_normals(source)
        self.assertEqual(normals['2'], [-1., 0., 24.])
        for face in source['faces'].values():
            face['quad_diagonal'] = 'zero_two'
        alternate, _ = shell_normals(source)
        self.assertEqual(alternate['2'], [1., 0., 24.])

    def test_wrong_diagonal_offset_rejects_without_tolerance_change(self):
        import math
        source = self.source()
        # Independent triangle-area sums for the two 2x4 slope quads.
        normals = {'1': [-1.,0.,8.], '2': [-1.,0.,24.], '3': [2.,0.,16.],
                   '4': [-2.,0.,16.], '5': [1.,0.,24.], '6': [1.,0.,8.]}
        shell = dict(vertices=copy.deepcopy(source['vertices']), faces={})
        for key, n in normals.items():
            length = math.sqrt(sum(x*x for x in n))
            shell['vertices'][str(100+int(key))] = [p-.0625*x/length for p,x in zip(source['vertices'][key],n)]
        triangles = [[4,1,2],[2,5,4],[5,2,3],[3,6,5]]
        shell['faces'] = {str(i): dict(vertices=tri) for i,tri in enumerate(triangles)}
        shell_normal_offsets(source, shell, .0625, set(shell['faces']))
        shell['vertices']['102'][0] *= -1
        with self.assertRaises(AssertionError):
            shell_normal_offsets(source, shell, .0625, set(shell['faces']))


if __name__ == '__main__':
    unittest.main()
