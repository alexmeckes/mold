"""Engine-free calibration cards with explicit asymmetric straight-axis margins."""
import copy
import math
import unittest
from plant_leaf_checks import POSITION,check_shaped_leaf

def card(outline):
    p=dict(stations=[dict(position=[0,0,0],left_width=.12,right_width=.08,camber=0,twist=0),dict(position=[0,1,0],left_width=.4,right_width=.25,camber=0,twist=0),dict(position=[0,2,0],left_width=0,right_width=0,camber=0,twist=0)],outline=copy.deepcopy(outline),up=[0,0,1],tip='pointed',material=5)
    # Explicit straight-sheet chart: each tuple is axial distance and physical left/right extent.
    sections=[(0,.12,.08)]+[(s['span']+s['fraction'],s['left_width'],s['right_width']) for s in outline]+[(1,.4,.25),(2,0,0)]
    sections.sort();vertices={};row_ids=[];uv={}
    for y,l,r in sections:
        start=len(vertices)
        if l==r==0:vertices[str(start)]=[0,y,0];row_ids.append([start]);uv[start]=[.5,y/2]
        else:
            row_ids.append([start,start+1,start+2])
            for i,(x,u) in enumerate([(-l,0),(0,l/(l+r)),(r,1)]):vertices[str(start+i)]=[x,y,0];uv[start+i]=[u,y/2]
    faces={}
    for a,b in zip(row_ids,row_ids[1:]):
        for j in range(2):
            triangles=[[a[j],a[j+1],b[0]]] if len(b)==1 else [[a[j],a[j+1],b[j+1]],[a[j],b[j+1],b[j]]]
            for ids in triangles:faces[str(len(faces))]=dict(vertices=ids,corner_uvs=[uv[i] for i in ids],material=5)
    return p,dict(vertices=vertices,faces=faces)

def sample(f,l,r,span=0):return dict(span=span,fraction=f,left_width=l,right_width=r)
def lobed():return card([sample(.25,.5,.2),sample(.5,.25,.12),sample(.75,.55,.24),sample(.35,.35,.2,1),sample(.6,.18,.12,1)])
def serrated():return card([sample(.2,.38,.18),sample(.3,.25,.14),sample(.4,.4,.2),sample(.5,.26,.13),sample(.6,.42,.22),sample(.7,.27,.15),sample(.8,.4,.2)])

class ShapedLeafChecks(unittest.TestCase):
    def test_frozen_tolerance_and_explicit_lobed_outline(self):
        self.assertEqual(POSITION,2e-4);p,m=lobed();r=check_shaped_leaf(p,m);self.assertEqual(r['outline_samples'],5);self.assertEqual(r['euler'],1);self.assertGreater(r['max_left_width'],r['max_right_width'])
    def test_explicit_repeated_serrations(self):
        p,m=serrated();r=check_shaped_leaf(p,m);self.assertEqual(r['outline_samples'],7);self.assertEqual(r['boundary_loops'],1)
    def test_erased_tooth_tip_rejects(self):
        p,m=serrated();point=next(q for q in m['vertices'].values() if q[0]==-.4 and q[1]==.4);point[0]=-.3
        with self.assertRaisesRegex(AssertionError,'authored station'):check_shaped_leaf(p,m)
    def test_symmetric_replacement_rejects_authored_asymmetry(self):
        p,m=lobed()
        for q in m['vertices'].values():
            if q[0]>.2:q[0]*=1.5
        with self.assertRaisesRegex(AssertionError,'authored station'):check_shaped_leaf(p,m)
    def test_wrong_tip_position_rejects(self):
        p,m=lobed();m['vertices'][str(len(m['vertices'])-1)][1]+=.01
        with self.assertRaisesRegex(AssertionError,'authored station'):check_shaped_leaf(p,m)
    def test_ridge_uv_respects_asymmetric_width_fraction(self):
        p,m=lobed();next(iter(m['faces'].values()))['corner_uvs'][1][0]=.5
        with self.assertRaisesRegex(AssertionError,'authored UV'):check_shaped_leaf(p,m)
    def test_collapsed_uv_band_rejects(self):
        p,m=lobed();face=next(iter(m['faces'].values()));face['corner_uvs']=[[0,0],[0,0],[0,0]]
        with self.assertRaises(AssertionError):check_shaped_leaf(p,m)
    def test_nonfinite_uv_rejects(self):
        p,m=lobed();next(iter(m['faces'].values()))['corner_uvs'][0][0]=float('nan')
        with self.assertRaisesRegex(AssertionError,'UV outside'):check_shaped_leaf(p,m)
    def test_disconnected_cards_reject(self):
        p,m=lobed();old=copy.deepcopy(m);offset=len(m['vertices']);face_offset=len(m['faces'])
        for i,q in old['vertices'].items():m['vertices'][str(int(i)+offset)]=[q[0]+4,q[1],q[2]]
        for i,f in old['faces'].items():f['vertices']=[v+offset for v in f['vertices']];m['faces'][str(int(i)+face_offset)]=f
        with self.assertRaisesRegex(AssertionError,'disconnected'):check_shaped_leaf(p,m)
    def test_unsorted_authored_sample_order_is_geometrically_identical(self):
        p,m=lobed();p['outline'].reverse();check_shaped_leaf(p,m)
    def test_twisted_and_cambered_authored_station(self):
        p,m=card([]);angle=.3;p['stations'][1].update(twist=angle,camber=.1)
        c,s=math.cos(angle),math.sin(angle)
        m['vertices']['3']=[-.4*c,1,.4*s];m['vertices']['4']=[.1*s,1,.1*c];m['vertices']['5']=[.25*c,1,-.25*s]
        check_shaped_leaf(p,m)

if __name__=='__main__':unittest.main()
