import copy
import unittest

from surface_topology_transition_oracles import compare_frozen, measure_frozen, pole_distribution, measured_boundary_angles, combined_source_preservation, exact_reference_submesh


class TransitionOracleTests(unittest.TestCase):
    def test_reference_submesh_preserves_exact_fields_and_closure(self):
        mesh=dict(next_id=30,vertices={str(i):[i,0,0] for i in range(6)},
            faces={'10':dict(vertices=[0,1,4,3],quad_diagonal='one_three',corner_uvs=[[0,0]]*4,material=7),
                   '11':dict(vertices=[1,2,5,4])},
            edges={str(i):dict(vertices=p,seam=True,crease=.5) for i,p in enumerate(
                [(0,1),(1,4),(4,3),(3,0),(1,2),(2,5),(5,4)])},
            game_attributes=dict(colors={'10':[[1,0,0,1]]*4,'11':[[0,1,0,1]]*4},uv1={'10':[[.5,.5]]*4}))
        before=copy.deepcopy(mesh)
        sub=exact_reference_submesh(mesh,['10'])
        self.assertEqual(mesh,before)
        self.assertEqual(sub['faces'],{'10':mesh['faces']['10']})
        self.assertEqual(set(sub['vertices']),{'0','1','3','4'})
        self.assertEqual(len(sub['edges']),4)
        self.assertEqual(sub['game_attributes']['colors'],{'10':mesh['game_attributes']['colors']['10']})
        self.assertEqual(sub['game_attributes']['uv1'],mesh['game_attributes']['uv1'])
        self.assertEqual(sub['next_id'],30)
        for key,value in sub['edges'].items():self.assertEqual(value,mesh['edges'][key])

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

    def test_combined_regions_cover_source_without_skipping_perimeter_checks(self):
        source=dict(vertices={'0':[0,0,0],'1':[1,0,0],'2':[2,0,0],
            '3':[0,1,0],'4':[1,1,0],'5':[2,1,0]},
            faces={'10':dict(vertices=[0,1,4,3]),'11':dict(vertices=[1,2,5,4])},
            edges={str(i):dict(vertices=pair) for i,pair in enumerate(
                [(0,1),(1,2),(0,3),(1,4),(2,5),(3,4),(4,5)])})
        program=dict(parameters={},steps=[dict(name=name,action=dict(
            target=dict(source=dict(query=dict(min=[low,0,-1],max=[high,1,1]))),
            operation=dict(params={}))) for name,low,high in [('border',0,1),('cage',1,2)]])
        report=combined_source_preservation(source,source,program)
        self.assertEqual(report['exact_outside_faces'],0)
        self.assertEqual(report['fully_covered_source_faces'],2)
        self.assertEqual(report['exact_original_perimeter_vertices'],6)
        changed=copy.deepcopy(source)
        changed['vertices']['0'][2]=.001
        with self.assertRaises(AssertionError):combined_source_preservation(source,changed,program)
        partial=copy.deepcopy(program)
        partial['steps'][1]['action']['target']['source']['query']['max'][0]=1
        with self.assertRaises(AssertionError):combined_source_preservation(source,source,partial)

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
