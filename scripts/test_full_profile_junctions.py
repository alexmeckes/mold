import copy
import unittest

from full_profile_junction_oracles import junction_improvement, exact_outside_patch, incoming_section_witnesses, section_role_coverage, final_surface_lock


class FullProfileOracles(unittest.TestCase):
    def quality(self):
        return dict(coverage=dict(required=2890,covered=2890,removed_samples=0),
            target_families=['legacy']*5+['analytic']*5,
            regions=[dict(region=dict(name='shared_branch_junction' if i in (3,7) else str(i),nx=17,ny=17),
                metrics=dict(samples=289,normal_error_rms_degrees=5.,height_error_rms=1.)) for i in range(10)])

    def test_both_original_junction_targets_must_improve_and_regressions_remain(self):
        before=self.quality();after=copy.deepcopy(before)
        after['regions'][3]['metrics']['normal_error_rms_degrees']=4.
        with self.assertRaises(AssertionError):junction_improvement(before,after)
        after['regions'][7]['metrics']['normal_error_rms_degrees']=4.5
        after['regions'][0]['metrics']['height_error_rms']=2.
        report=junction_improvement(before,after)
        self.assertEqual(len(report['junction_normal_rms']),2)
        self.assertEqual(report['all_domain_comparisons'][0]['increased_metrics'],['height_error_rms'])

    def test_numerical_noise_and_lost_coverage_cannot_pass(self):
        before=self.quality();after=copy.deepcopy(before)
        for i in (3,7):after['regions'][i]['metrics']['normal_error_rms_degrees']-=1e-8
        with self.assertRaises(AssertionError):junction_improvement(before,after)
        for i in (3,7):after['regions'][i]['metrics']['normal_error_rms_degrees']=4.
        after['coverage']['covered']-=1
        with self.assertRaises(AssertionError):junction_improvement(before,after)

    def test_outside_patch_includes_shared_boundary_positions(self):
        mesh=dict(vertices={str(i):p for i,p in enumerate(([0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]))},
            faces={'10':dict(vertices=[0,1,4,3]),'11':dict(vertices=[1,2,5,4])},
            edges={str(i):dict(vertices=p) for i,p in enumerate(((0,1),(1,4),(4,3),(3,0),(1,2),(2,5),(5,4)))})
        self.assertEqual(exact_outside_patch(mesh,mesh,['10'])['exact_faces'],1)
        changed=copy.deepcopy(mesh);changed['vertices']['1'][2]=.1
        with self.assertRaises(AssertionError):exact_outside_patch(mesh,changed,['10'])

    def test_sub_percent_gain_cannot_pass(self):
        before=self.quality();after=copy.deepcopy(before)
        for i in (3,7):after['regions'][i]['metrics']['normal_error_rms_degrees']=4.99
        with self.assertRaises(AssertionError):junction_improvement(before,after)

    def test_each_incoming_section_requires_every_band_and_exact_ordered_edges(self):
        mesh=dict(vertices={str(i):[i,0,0] for i in range(18)},
                  edges={str(i):dict(vertices=[i,i+1],crease=0.,seam=False) for i in range(18) if i%6!=5})
        bands={name:[i] for i,name in enumerate(('floor','floor_collar','walls','shoulder_collar','shoulder_transition'))}
        sections=[dict(name=str(i),vertices=list(range(i*6,i*6+6)),bands=copy.deepcopy(bands)) for i in range(3)]
        self.assertEqual(len(incoming_section_witnesses(mesh,mesh,sections)),3)
        bad=copy.deepcopy(sections);bad[0]['bands']['walls']=[]
        with self.assertRaises(AssertionError):incoming_section_witnesses(mesh,mesh,bad)
        bad=copy.deepcopy(sections);bad[0]['vertices'][2:4]=[3,2]
        with self.assertRaises(AssertionError):incoming_section_witnesses(mesh,mesh,bad)
        changed=copy.deepcopy(mesh);changed['vertices']['3'][2]=.1
        with self.assertRaises(AssertionError):incoming_section_witnesses(mesh,changed,sections)

    def test_disconnected_full_role_coverage_cannot_be_called_disk(self):
        mesh=dict(vertices={str(i):[i,0,0] for i in range(8)},
                  faces={'10':dict(vertices=[0,1,2,3]),'11':dict(vertices=[4,5,6,7])})
        roles={name:['10','11'] for name in ('floor','floor_collar','walls','shoulder_collar','shoulder_transition')}
        with self.assertRaisesRegex(AssertionError,'disconnected'):section_role_coverage(mesh,['10','11'],roles)

    def test_final_lock_uses_explicit_frozen_physical_xy_and_rejects_error(self):
        mesh=dict(vertices={'0':[0,0,0],'1':[1,0,0],'2':[1,1,0],'3':[0,1,0]},
                  faces={'10':dict(vertices=[0,1,2,3])})
        report=final_surface_lock(mesh,[.5,.5,.2],.25)
        self.assertEqual(report['error'],.2)
        self.assertTrue(report['source_face_retired'])
        with self.assertRaises(AssertionError):final_surface_lock(mesh,[.5,.5,.2],.1)

    def test_frozen_frame_distinguishes_full_width_wall_width_and_depth(self):
        vertices={str(i):[i%6,(i//6)*10,1. if i%6==3 else 0.] for i in range(18)}
        mesh=dict(vertices=vertices,edges={str(i):dict(vertices=[i,i+1]) for i in range(18) if i%6!=5})
        bands={name:[i] for i,name in enumerate(('floor','floor_collar','walls','shoulder_collar','shoulder_transition'))}
        sections=[dict(name=str(i),vertices=list(range(i*6,i*6+6)),bands=copy.deepcopy(bands),
            frame=dict(cross_section_axis=[1,0,0],depth_axis=[0,0,1]),width_vertices=[1,4],floor_vertex=3) for i in range(3)]
        result=incoming_section_witnesses(mesh,mesh,sections)[0]['projected_dimensions']
        self.assertEqual(result['full_profile_width'],5.)
        self.assertEqual(result['wall_to_wall_width'],3.)
        self.assertEqual(result['floor_depth'],1.)


if __name__=='__main__':unittest.main()
