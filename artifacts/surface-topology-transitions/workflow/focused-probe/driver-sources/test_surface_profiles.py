import unittest
from verify_surface_profiles import boundary_vertices, check_curvature, source_samples, sample_source_uv
from verify_surface_profile_quality import fixed_target, frame_point, metrics_with_means


class SurfaceProfileOracleTests(unittest.TestCase):
    def fixture(self):
        return dict(vertices={'1':[0.,0.,0.], '2':[1.,0.,.5], '3':[1.,1.,.5], '4':[0.,1.,0.]},
                    faces={'5':dict(vertices=[1,2,3,4], corner_uvs=[[0,0],[1,0],[1,1],[0,1]])})

    def test_curved_base_witness_requires_authored_curvature(self):
        mesh = dict(vertices={str(i): [i, 0, i*i/128] for i in range(5)})
        self.assertEqual(check_curvature(mesh, 1/128)['maximum_source_vertex_height_error'], 0)
        with self.assertRaises(AssertionError):
            check_curvature(mesh, 1/64)

    def test_source_normal_and_uv_interpolation(self):
        triangles, normals = source_samples(self.fixture(), lambda p: True)
        point, normal = sample_source_uv(triangles, normals, [.25,.75])
        self.assertEqual(point, [.25,.75,.125])
        self.assertAlmostEqual(normal[0], -1/(5**.5))
        self.assertAlmostEqual(normal[2], 2/(5**.5))
        self.assertEqual(boundary_vertices(self.fixture()), {'1','2','3','4'})

    def test_ordinary_quad_first_ear_affects_incident_normal_weights(self):
        mesh = dict(vertices={'1':[0,0,0], '2':[1,0,0], '3':[2,0,1],
                              '4':[0,1,0], '5':[1,1,0], '6':[2,1,1]},
                    faces={'7':dict(vertices=[1,2,5,4], corner_uvs=[[0,0],[1,0],[1,1],[0,1]]),
                           '8':dict(vertices=[2,3,6,5], corner_uvs=[[1,0],[2,0],[2,1],[1,1]])})
        _, normals = source_samples(mesh, lambda p: True)
        self.assertAlmostEqual(normals['2'][0], -1/(10**.5))
        self.assertAlmostEqual(normals['2'][2], 3/(10**.5))

    def test_oblique_frame_target_inverts_both_normal_components(self):
        mesh = self.fixture()
        for p in mesh['vertices'].values():
            p[2] = .5*p[0]+.2*p[1]
        dimensions = dict(width=.25, floor=.125, depth=.125, taper=.5, root=0,
                          leaf_world=[.5,.5,.35], axis=[.6,.8], knot_offset=.0625,
                          knot_depth=.09375, patch_min=[0,0,-4], patch_max=[1,1,4])
        target = fixed_target(mesh, dimensions)
        normal = frame_point([-.5/(1.29**.5), -.2/(1.29**.5), 1/(1.29**.5)], dimensions, vector=True)
        qx, qy = 0, -.1
        expected_height = .5*(.5+.6*qy)+.2*(.5+.8*qy)+.125*normal[2]
        self.assertAlmostEqual(target(qx+.125*normal[0], qy+.125*normal[1]), expected_height, places=10)

    def test_metric_exposes_mean_and_worst_regression(self):
        region = dict(x_min=.1, x_max=.9, y_min=.1, y_max=.9, nx=5, ny=5)
        mesh = self.fixture()
        good = metrics_with_means(mesh, region, lambda x,y: .5*x)
        bad = metrics_with_means(mesh, region, lambda x,y: 0.)
        self.assertLess(good['height_error_max'], 1e-14)
        self.assertGreater(bad['height_error_mean_absolute'], good['height_error_mean_absolute'])
        self.assertGreater(bad['normal_error_mean_degrees'], good['normal_error_mean_degrees'])
        self.assertGreater(bad['normal_error_max_degrees'], good['normal_error_max_degrees'])

    def test_uv_coverage_is_required(self):
        triangles, normals = source_samples(self.fixture(), lambda p: True)
        with self.assertRaises(AssertionError):
            sample_source_uv(triangles, normals, [2,2])


if __name__ == '__main__':
    unittest.main()
