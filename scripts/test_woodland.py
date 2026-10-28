import copy
import json
import struct
import unittest
from environment_woodland import recipe,poses
from verify_woodland import FIXTURE,check_frame,nearest_f32,check_house_unchanged

class WoodlandRecipeTests(unittest.TestCase):
    def test_deterministic_no_control_mutation(self):
        controls=json.loads(FIXTURE.read_text());before=copy.deepcopy(controls)
        for c in controls.values():self.assertEqual(recipe(c),recipe(c))
        self.assertEqual(controls,before)
    def test_house_held_fixed_and_all_plant_controls_change(self):
        a,b=[recipe(c) for c in json.loads(FIXTURE.read_text()).values()]
        self.assertEqual(a['checks']['house'],b['checks']['house'])
        for name in ['tree','roots','leaf','fern','grass']:self.assertNotEqual(a['checks']['vegetation'][name],b['checks']['vegetation'][name])
        self.assertEqual(len(a['assembly']['parts']),17);self.assertEqual(len(a['assembly']['instances']),40)
        self.assertEqual(len(a['program']['steps']),34)
    def test_detail_pose_keeps_all_and_only_referenced_parts(self):
        a=recipe(json.loads(FIXTURE.read_text())['baseline'])['assembly'];before=copy.deepcopy(a)
        views=poses(a);self.assertEqual(a,before)
        for _,v in views:self.assertEqual({p['name'] for p in v['parts']},{i['part'] for i in v['instances']})

    def test_f32_frame_boundary_without_changing_authored_target(self):
        c=recipe(json.loads(FIXTURE.read_text())['baseline'])
        for entry in c['checks']['placements'].values():
            authored=entry['frame'];before=copy.deepcopy(authored)
            f32=lambda x:struct.unpack('<f',struct.pack('<f',x))[0]
            actual=dict(translation=list(map(f32,authored['translation'])),rotation=[list(map(f32,row)) for row in authored['rotation']])
            check_frame(actual,authored);self.assertEqual(authored,before)
        actual['translation'][0]+=0.001
        with self.assertRaises(AssertionError):check_frame(actual,authored)
    def test_nearest_representation_rejects_one_ulp_and_wrong_tie(self):
        nearest_f32(1.,1.+2**-24)
        for actual,authored in [(1.+2**-23,1.),(1.+2**-23,1.+2**-24),(-1.,1.),(0.,-2**-151)]:
            with self.assertRaises(AssertionError):nearest_f32(actual,authored)
        nearest_f32(-1.,-1.-2**-24);nearest_f32(0.,0.);nearest_f32(-0.,-2**-151)
        reflection=dict(translation=[0.,0.,0.],rotation=[[-1.,0.,0.],[0.,1.,0.],[0.,0.,1.]])
        with self.assertRaises(AssertionError):check_frame(reflection,reflection)

    def test_house_exact_content_under_fresh_id_offset(self):
        part=dict(pivot=[0,0,0],sockets={},mesh=dict(next_id=10,vertices={'1':[0.,0.,0.],'2':[1.,0.,0.],'3':[0.,1.,0.]},faces={'4':dict(vertices=[1,2,3],material=7,corner_uvs=[[0,0],[1,0],[0,1]])},edges={'5':dict(vertices=[1,2],seam=True,crease=0.5)},game_attributes={'uv1':{'4':[[0,0],[1,0],[0,1]]}}))
        old=dict(parts={'house':part},instances=[]);new=copy.deepcopy(old);mesh=new['parts']['house']['mesh']
        mesh['next_id']=40
        for kind in ['vertices','faces','edges']:mesh[kind]={str(int(k)+10):v for k,v in mesh[kind].items()}
        for item in [*mesh['faces'].values(),*mesh['edges'].values()]:item['vertices']=[v+10 for v in item['vertices']]
        mesh['game_attributes']['uv1']={'14':mesh['game_attributes']['uv1']['4']}
        self.assertEqual(check_house_unchanged(old,new,{'house'})['id_offset'],10)
        for kind in ['position','winding','uv','crease']:
            bad=copy.deepcopy(new);m=bad['parts']['house']['mesh']
            if kind=='position':m['vertices']['11'][0]=1e-12
            if kind=='winding':m['faces']['14']['vertices'].reverse()
            if kind=='uv':m['game_attributes']['uv1']['14'][0][0]=1e-12
            if kind=='crease':m['edges']['15']['crease']=0.6
            with self.assertRaises(AssertionError):check_house_unchanged(old,bad,{'house'})

if __name__=='__main__':unittest.main()
