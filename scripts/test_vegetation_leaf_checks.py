"""Engine-free calibrations for vegetation checks; all reference cards are explicit."""
import copy
import math
import unittest
from vegetation_leaf_checks import POSITION, check_leaf, check_frond

def mesh(points, triangles):
    return dict(vertices={str(i):p for i,p in enumerate(points)}, faces={str(i):dict(vertices=v,corner_uvs=uv,material=5) for i,(v,uv) in enumerate(triangles)})

def leaf():
    params=dict(stations=[dict(position=[0,0,0],width=.5,camber=0,twist=0),dict(position=[0,1,0],width=1,camber=0,twist=0),dict(position=[0,2,0],width=0,camber=0,twist=0)],up=[0,0,1],tip='pointed',material=5)
    vertices=[[-.25,0,0],[0,0,0],[.25,0,0],[-.5,1,0],[0,1,0],[.5,1,0],[0,2,0]]
    triangles=[([0,1,4],[[0,0],[.5,0],[.5,.5]]),([0,4,3],[[0,0],[.5,.5],[0,.5]]),([1,2,5],[[.5,0],[1,0],[1,.5]]),([1,5,4],[[.5,0],[1,.5],[.5,.5]]),([3,4,6],[[0,.5],[.5,.5],[.5,1]]),([4,5,6],[[.5,.5],[1,.5],[.5,1]])]
    return params,mesh(vertices,triangles)

def frond():
    params=dict(origin=[0,0,0],direction=[0,1,0],up=[0,0,1],length=4,arch=0,rachis_width=.2,leaflet_pairs=1,arrangement='paired',start_fraction=.5,end_fraction=.5,leaflet_length=1,leaflet_width=.5,root_span=.5,forward_angle=0,leaflet_camber=0,taper=1,material=5)
    vertices=[[-.1,0,0],[.1,0,0],[-.1,1.75,0],[.1,1.75,0],[-.1,2.25,0],[.1,2.25,0],[-.1,4,0],[.1,4,0],[-.6,1.75,0],[-.6,2.25,0],[-1.1,2,0],[.6,1.75,0],[.6,2.25,0],[1.1,2,0]]
    triangles=[]
    for a,b,c,d,v,v1 in [(0,1,2,3,0,.4375),(2,3,4,5,.4375,.5625),(4,5,6,7,.5625,1)]:triangles.extend([([a,b,d],[[0,v],[1,v],[1,v1]]),([a,d,c],[[0,v],[1,v1],[0,v1]])])
    triangles.extend([([2,4,9],[[0,0],[1,0],[1,.5]]),([2,9,8],[[0,0],[1,.5],[0,.5]]),([8,9,10],[[0,.5],[1,.5],[.5,1]]),([5,3,11],[[1,0],[0,0],[0,.5]]),([5,11,12],[[1,0],[0,.5],[1,.5]]),([12,11,13],[[1,.5],[0,.5],[.5,1]])])
    return params,mesh(vertices,triangles)

class VegetationLeafChecks(unittest.TestCase):
    def test_frozen_tolerance_and_valid_explicit_leaf(self):
        self.assertEqual(POSITION,2e-4)
        p,m=leaf();r=check_leaf(p,m);self.assertEqual(r['euler'],1);self.assertEqual(r['boundary_loops'],1)
    def test_valid_joined_frond_has_shared_roots_and_two_tips(self):
        p,m=frond();r=check_frond(p,m);self.assertEqual(r['attached_leaflets'],2);self.assertEqual(r['pointed_tips'],2)
    def test_changed_leaf_width_rejects(self):
        p,m=leaf();m['vertices']['3'][0]-=.01
        with self.assertRaisesRegex(AssertionError,'authored station'):check_leaf(p,m)
    def test_changed_leaf_tip_rejects(self):
        p,m=leaf();m['vertices']['6'][1]+=.01
        with self.assertRaisesRegex(AssertionError,'authored station'):check_leaf(p,m)
    def test_inrange_wrong_uv_chart_rejects(self):
        p,m=leaf();m['faces']['0']['corner_uvs'][0]=[.2,.2]
        with self.assertRaisesRegex(AssertionError,'authored UV'):check_leaf(p,m)
    def test_nonfinite_or_outofrange_uv_rejects(self):
        for value in [float('nan'),1.01]:
            p,m=leaf();m['faces']['0']['corner_uvs'][0][0]=value
            with self.assertRaisesRegex(AssertionError,'UV outside'):check_leaf(p,m)
    def test_disconnected_cards_reject(self):
        p,m=leaf();duplicate=copy.deepcopy(m)
        for i,q in duplicate['vertices'].items():m['vertices'][str(int(i)+7)]=[q[0]+3,q[1],q[2]]
        for i,f in duplicate['faces'].items():f['vertices']=[v+7 for v in f['vertices']];m['faces'][str(int(i)+6)]=f
        with self.assertRaisesRegex(AssertionError,'disconnected'):check_leaf(p,m)
    def test_changed_frond_tip_and_attachment_reject(self):
        p,m=frond();m['vertices']['10'][0]-=.01
        with self.assertRaisesRegex(AssertionError,'authored station'):check_frond(p,m)
        p,m=frond();m['faces']['6']['vertices'][0]=0
        with self.assertRaises(AssertionError):check_frond(p,m)
    def test_authored_twist_and_camber_have_physical_station_dimensions(self):
        p,m=leaf();angle=math.pi/6;p['stations'][1].update(twist=angle,camber=.1)
        c,s=math.cos(angle),math.sin(angle)
        m['vertices']['3']=[-c/2,1,s/2]
        m['vertices']['4']=[s*.1,1,c*.1]
        m['vertices']['5']=[c/2,1,-s/2]
        check_leaf(p,m)
        m['vertices']['4'][2]+=.01
        with self.assertRaisesRegex(AssertionError,'authored station'):check_leaf(p,m)
    def test_frond_arch_and_width_mismatch_reject(self):
        p,m=frond();p['arch']=.1
        with self.assertRaisesRegex(AssertionError,'authored station'):check_frond(p,m)
        p,m=frond();m['vertices']['8'][1]-=.01
        with self.assertRaisesRegex(AssertionError,'authored station'):check_frond(p,m)
    def test_frond_tilted_direction_with_unrotated_authored_up(self):
        p,m=frond();angle=math.pi/4;c,s=math.cos(angle),math.sin(angle)
        p['direction']=[0,1,1]
        m['vertices']={i:[q[0],q[1]*c-q[2]*s,q[1]*s+q[2]*c] for i,q in m['vertices'].items()}
        check_frond(p,m)
    def test_rigidly_rotated_leaf_frame(self):
        p,m=leaf()
        # Rotation (x,y,z)->(x,-z,y); leaf tangent becomes +Z and up becomes -Y.
        for s in p['stations']:s['position']=[s['position'][0],-s['position'][2],s['position'][1]]
        p['up']=[0,-1,0]
        m['vertices']={i:[q[0],-q[2],q[1]] for i,q in m['vertices'].items()}
        check_leaf(p,m)

if __name__=='__main__':unittest.main()
