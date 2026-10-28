"""Hand-authored Y topology calibrates the independent station/core checker."""
import copy
import math
import unittest
from vegetation_branch_checks import check_branch


def fixture():
    # Four-sided sections and three deliberately cardinal seam controls form a
    # hand-authored junction, independently of the production bisector sampler.
    params=dict(junction=[0,0,0],junction_radius=.3,radial_segments=4,collar_segments=1,material=1,arms=[
        dict(stations=[dict(center=[0,-2],radius=.3),dict(center=[0,-3],radius=.35)]),
        dict(stations=[dict(center=[2,2],radius=.3),dict(center=[3,3],radius=.15)]),
        dict(stations=[dict(center=[-2,2],radius=.3),dict(center=[-3,3],radius=.15)])])
    vertices={};faces={};rings=[]
    def vertex(p):
        v=str(len(vertices)+1);vertices[v]=p;return v
    def face(vs):
        f=str(len(faces)+1);faces[f]=dict(vertices=vs,hole_starts=[],corner_uvs=[[0,0] for v in vs],material=1)
    def strip(a,b):
        for k in range(4):
            j=(k+1)%4;face([a[k],a[j],b[j]]);face([a[k],b[j],b[k]])
    u=vertex([0,.3,0]);v=vertex([0,-.3,0]);seams=[vertex([.3,0,0]),vertex([0,0,.3]),vertex([-.3,0,0])]
    for i,arm in enumerate(params['arms']):
        a,b=[s['center'] for s in arm['stations']];dx,dz=b[0]-a[0],b[1]-a[1];size=math.hypot(dx,dz);dx/=size;dz/=size;arm_rings=[]
        for s in arm['stations']:
            x,z=s['center'];r=s['radius']
            arm_rings.append([vertex(q) for q in [[x,r,z],[x-dz*r,0,z+dx*r],[x,-r,z],[x+dz*r,0,z-dx*r]]])
        central=[u,seams[i],v,seams[(i+2)%3]];strip(central,arm_rings[0]);strip(*arm_rings)
        cap=vertex([b[0],0,b[1]])
        for k in range(4):face([arm_rings[-1][k],arm_rings[-1][(k+1)%4],cap])
        rings.append(arm_rings)
    mesh=dict(vertices=vertices,faces=faces,edges={})
    rebuild_edges(mesh)
    return params,mesh,rings


def rebuild_edges(mesh):
    pairs={tuple(sorted((a,b))) for f in mesh['faces'].values() for a,b in zip(f['vertices'],f['vertices'][1:]+f['vertices'][:1])}
    mesh['edges']={str(i+1):dict(vertices=list(pair),crease=0,seam=False) for i,pair in enumerate(sorted(pairs))}


class VegetationBranchChecksTests(unittest.TestCase):
    def test_independent_y_with_widening_root_passes(self):
        params,mesh,rings=fixture();report=check_branch(params,mesh)
        self.assertEqual(report['junction_topology']['euler_characteristic'],-1)
        self.assertEqual(report['shared_poles'],2)
        self.assertEqual(report['checked_arm_spans'],3)

    def test_moved_authored_station_rejects(self):
        params,mesh,rings=fixture();mesh['vertices'][rings[1][1][0]][0]+=.02
        with self.assertRaises(AssertionError):check_branch(params,mesh)

    def test_missing_arm_rejects(self):
        params,mesh,rings=fixture();end=set(rings[1][1])
        mesh['faces']={f:q for f,q in mesh['faces'].items() if not end.intersection(q['vertices'])};rebuild_edges(mesh)
        with self.assertRaises(AssertionError):check_branch(params,mesh)

    def test_permuted_station_correspondence_rejects(self):
        params,mesh,rings=fixture();a,b=rings[1][1][:2]
        for face in mesh['faces'].values():face['vertices']=[b if v==a else a if v==b else v for v in face['vertices']]
        rebuild_edges(mesh)
        with self.assertRaises(AssertionError):check_branch(params,mesh)

    def test_disconnected_extra_body_rejects(self):
        params,mesh,rings=fixture();extra=copy.deepcopy(mesh);offset=len(mesh['vertices']);remap={v:str(int(v)+offset) for v in extra['vertices']}
        mesh['vertices'].update({remap[v]:[p[0]+20,p[1],p[2]] for v,p in extra['vertices'].items()})
        count=len(mesh['faces']);mesh['faces'].update({str(int(f)+count):dict(q,vertices=[remap[v] for v in q['vertices']]) for f,q in extra['faces'].items()});rebuild_edges(mesh)
        with self.assertRaises(AssertionError):check_branch(params,mesh)

if __name__=='__main__':unittest.main()
