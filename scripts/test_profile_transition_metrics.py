#!/usr/bin/env python3
"""Independent analytic and rejection checks for physical surface comparison."""
import unittest
from profile_transition_metrics import compare_meshes, height_at, triangles


def plane_mesh(ax=0., ay=0., offset=0., diagonal='zero_two'):
    points = [(0.,0.),(1.,0.),(1.,1.),(0.,1.)]
    return dict(vertices={str(i):[x,y,ax*x+ay*y+offset] for i,(x,y) in enumerate(points)},
                faces={'0':dict(vertices=[0,1,2,3],quad_diagonal=diagonal)})


def region(plane):
    return dict(name='analytic',x_min=.125,x_max=.875,y_min=.125,y_max=.875,
                nx=7,ny=7,target_plane=plane)


class PhysicalSurfaceMetrics(unittest.TestCase):
    def test_affine_ramp_is_exact_and_diagonal_independent(self):
        a=plane_mesh(.5,1.,-.25)
        b=plane_mesh(.5,1.,-.25,'one_three')
        report=compare_meshes(a,b,[region([.5,1.,-.25])])['regions'][0]
        for surface in ['baseline','refined']:
            self.assertLess(report[surface]['height_error_rms'],1e-14)
            self.assertLess(report[surface]['transverse_residual_range_max'],1e-14)
            self.assertLess(report[surface]['finite_normal_variation_max_radians_per_unit'],1e-12)
        for value in report['refined_minus_baseline'].values():
            self.assertLess(abs(value),1e-12)

    def test_known_height_bias_and_transverse_slope(self):
        report=compare_meshes(plane_mesh(),plane_mesh(offset=.125),[region([0.,0.,0.])])['regions'][0]
        self.assertAlmostEqual(report['refined']['height_error_rms'],.125)
        self.assertAlmostEqual(report['refined']['height_error_mean'],.125)
        self.assertEqual(report['refined']['transverse_residual_range_max'],0.)
        report=compare_meshes(plane_mesh(),plane_mesh(ax=.5),[region([0.,0.,0.])])['regions'][0]
        self.assertAlmostEqual(report['refined']['transverse_residual_range_max'],.375)
        self.assertLess(report['refined']['finite_normal_variation_max_radians_per_unit'],1e-12)

    def test_physical_normal_variation_detects_a_ridge(self):
        mesh=dict(vertices={'0':[0,0,0],'1':[.5,0,.25],'2':[1,0,0],
                            '3':[0,1,0],'4':[.5,1,.25],'5':[1,1,0]},
                  faces={'0':dict(vertices=[0,1,4,3]),'1':dict(vertices=[1,2,5,4])})
        report=compare_meshes(plane_mesh(),mesh,[region([0.,0.,0.])])['regions'][0]
        self.assertGreater(report['refined']['finite_normal_variation_rms_radians_per_unit'],.5)
        self.assertGreater(report['refined']['height_error_rms'],.1)

    def test_missing_coverage_and_layered_surfaces_reject(self):
        r=region([0.,0.,0.]);r['x_max']=1.25
        with self.assertRaisesRegex(ValueError,'no represented surface'):
            compare_meshes(plane_mesh(),plane_mesh(),[r])
        mesh=plane_mesh()
        other=plane_mesh(offset=.1)
        mesh['vertices'].update({str(int(i)+4):p for i,p in other['vertices'].items()})
        mesh['faces']['1']=dict(vertices=[4,5,6,7])
        with self.assertRaisesRegex(ValueError,'multiple surface heights'):
            height_at(triangles(mesh),.5,.5)

    def test_warped_quad_uses_authored_diagonal(self):
        mesh=plane_mesh();mesh['vertices']['2'][2]=1.
        self.assertAlmostEqual(height_at(triangles(mesh),.5,.5),.5)
        mesh['faces']['0']['quad_diagonal']='one_three'
        self.assertAlmostEqual(height_at(triangles(mesh),.5,.5),0.)


if __name__=='__main__':
    unittest.main()
