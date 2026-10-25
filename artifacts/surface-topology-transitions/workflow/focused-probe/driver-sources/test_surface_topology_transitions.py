import copy
import unittest

from surface_topology_transition_oracles import compare_frozen, measure_frozen, pole_distribution, measured_boundary_angles


class TransitionOracleTests(unittest.TestCase):
    def test_same_physical_quality_domains_and_coverage_are_required(self):
        before=dict(coverage=dict(required=2890,covered=2890,removed_samples=0),
            regions=[dict(region=dict(name='junction',nx=17,ny=17),
                metrics=dict(samples=289,height_error_rms=2.,normal_error_max_degrees=3.))])
        after=copy.deepcopy(before)
        after['regions'][0]['metrics']['height_error_rms']=1.
        after['regions'][0]['metrics']['normal_error_max_degrees']=4.
        row=compare_frozen(before,after)[0]
        self.assertEqual(row['after_minus_before']['height_error_rms'],-1.)
        self.assertEqual(row['increased_metrics'],['normal_error_max_degrees'])
        after['coverage']['covered']=2889
        with self.assertRaises(AssertionError):compare_frozen(before,after)

    def test_global_edge_valence_not_local_face_count_defines_pole(self):
        mesh=dict(vertices={str(i):[0,0,0] for i in range(5)},
            faces={'10':dict(vertices=[0,1,2,3])},
            edges={str(i):dict(vertices=pair) for i,pair in enumerate(
                [(0,1),(1,2),(2,3),(3,0),(0,4)])})
        report=pole_distribution(mesh,['10'])
        self.assertEqual(report['boundary_vertices'],4)
        self.assertEqual(report['interior_vertices'],0)
        self.assertEqual(report['maximum_interior_valence'],0)

    def test_boundary_angle_uses_geometry_and_requires_exterior_owner(self):
        mesh=dict(vertices={str(4*y+x):[x,y,0.] for y in range(4) for x in range(4)},
            faces={str(3*y+x):dict(vertices=[4*y+x,4*y+x+1,4*y+x+5,4*y+x+4])
                   for y in range(3) for x in range(3)})
        report=measured_boundary_angles(mesh,['4'],0.)
        self.assertEqual(report['boundary_edges'],4)
        self.assertEqual(report['maximum_angle_radians'],0.)
        rim=measured_boundary_angles(mesh,['0'],0.,sheet_source=copy.deepcopy(mesh))
        self.assertEqual(rim['sheet_boundary_edges'],2)
        self.assertEqual(rim['matched_boundary_edges'],2)
        mesh['vertices']['5'][2]=.25
        with self.assertRaises(AssertionError):measured_boundary_angles(mesh,['4'],.001)
        with self.assertRaises(AssertionError):measured_boundary_angles(mesh,['0'],3.14)

    def test_quality_fails_instead_of_removing_uncovered_samples(self):
        mesh=dict(vertices={'0':[0,0,0],'1':[1,0,0],'2':[1,1,0],'3':[0,1,0]},
            faces={'4':dict(vertices=[0,1,2,3])})
        region=dict(name='fixed',x_min=0,x_max=2,y_min=0,y_max=1,nx=17,ny=17)
        with self.assertRaises(ValueError):measure_frozen(mesh,[(region,lambda x,y:0)]*10)


if __name__=='__main__':unittest.main()
