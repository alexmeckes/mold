"""Hand-made multi-plane graph calibrations, independent of fork seam sampling."""
import copy
import math
import unittest
from plant_branch_checks import check_graph


def params_fixture():
    y=[0,1,0];b=[1,1,1]
    def terminal(name,p,r,cap=True):return dict(name=name,position=p,kind='terminal',radius=r,cap=cap)
    def fork(name,p,normal):return dict(name=name,position=p,kind='fork',normal=normal,radius=.25)
    def edge(name,start,end,rows):return dict(name=name,start=start,end=end,stations=[dict(center=p,radius=r,up=up) for p,r,up in rows])
    return dict(radial_segments=4,collar_segments=1,material=6,nodes=[terminal('root',[0,0,.5],.35,False),fork('fork_a',[0,0,3],y),fork('fork_b',[-4,0,7],b),terminal('tip_a',[3,0,5.5],.12),terminal('tip_b',[-7,3,7],.1),terminal('tip_c',[-4,-3,10],.1)],edges=[edge('trunk','root','fork_a',[([0,0,.5],.35,y),([0,0,1],.3,y),([0,0,2],.25,y)]),edge('arm_a','fork_a','tip_a',[([1,0,4],.25,y),([2,0,5],.2,y),([3,0,5.5],.12,y)]),edge('stem','fork_a','fork_b',[([-1,0,4],.25,y),([-2,0,5],.22,[.5,1,.5]),([-3,0,6],.25,b)]),edge('arm_b','fork_b','tip_b',[([-5,1,7],.25,b),([-6,2,7],.2,b),([-7,3,7],.1,b)]),edge('arm_c','fork_b','tip_c',[([-4,-1,8],.25,b),([-4,-2,9],.2,b),([-4,-3,10],.1,b)])])


def make_mesh(params):
    vertices={};faces={};rings={};nodes={n['name']:n for n in params['nodes']};endpoints={n:[] for n in nodes}
    def vertex(p):
        v=str(len(vertices)+1);vertices[v]=p;return v
    def face(vs):
        f=str(len(faces)+1);faces[f]=dict(vertices=vs,hole_starts=[],corner_uvs=[[0,0] for _ in vs],material=6)
    def difference(a,b):return [a[i]-b[i] for i in range(3)]
    def normalize(a):
        l=math.sqrt(sum(x*x for x in a));return [x/l for x in a]
    def vector_cross(a,b):return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
    def strip(a,b):
        for k in range(4):
            j=(k+1)%4;face([a[k],a[j],b[j]]);face([a[k],b[j],b[k]])
    for edge in params['edges']:
        ss=edge['stations'];rr=[]
        for j,s in enumerate(ss):
            if j==0:vector=difference(s['center'],nodes[edge['start']]['position']) if nodes[edge['start']]['kind']=='fork' else difference(ss[1]['center'],s['center'])
            elif j==len(ss)-1:vector=difference(nodes[edge['end']]['position'],s['center']) if nodes[edge['end']]['kind']=='fork' else difference(s['center'],ss[j-1]['center'])
            else:vector=difference(ss[j+1]['center'],ss[j-1]['center'])
            t=normalize(vector);up=normalize(s['up']);projection=sum(x*y for x,y in zip(up,t));a=normalize([up[i]-projection*t[i] for i in range(3)]);b=vector_cross(t,a);p=s['center'];r=s['radius']
            # Explicit four-corner cardinal section; no trigonometric sampler.
            rr.append([vertex(q) for q in [[p[i]+r*a[i] for i in range(3)],[p[i]+r*b[i] for i in range(3)],[p[i]-r*a[i] for i in range(3)],[p[i]-r*b[i] for i in range(3)]]])
        for a,b in zip(rr,rr[1:]):strip(a,b)
        rings[edge['name']]=rr;endpoints[edge['start']].append((edge,True,rr[0]));endpoints[edge['end']].append((edge,False,rr[-1]))
    # Explicit hand-authored seam points. These differ from production's sampled
    # angular-bisector semicircles; only the graph topology and controls agree.
    handmade={'fork_a':(['trunk','arm_a','stem'],[[.25,0,0],[0,0,.25],[-.25,0,0]]),'fork_b':(['stem','arm_c','arm_b'],[[.2,-.2,0],[-.2,0,.2],[0,.2,-.2]])}
    for node in params['nodes']:
        p=node['position']
        if node['kind']=='terminal':
            edge,start,ring=endpoints[node['name']][0]
            if node['cap']:
                if start:ring=[ring[0],*reversed(ring[1:])]
                center=vertex(p)
                for j in range(4):face([ring[j],ring[(j+1)%4],center])
            continue
        normal=normalize(node['normal']);r=node['radius'];u=vertex([p[i]+r*normal[i] for i in range(3)]);v=vertex([p[i]-r*normal[i] for i in range(3)]);names,offsets=handmade[node['name']];seams=[vertex([p[i]+a[i] for i in range(3)]) for a in offsets]
        for k,name in enumerate(names):
            edge,start,ring=next(q for q in endpoints[node['name']] if q[0]['name']==name)
            if not start:ring=[ring[0],*reversed(ring[1:])]
            strip([u,seams[k],v,seams[(k+2)%3]],ring)
    mesh=dict(vertices=vertices,faces=faces,edges={});rebuild_edges(mesh);return mesh,rings


def rebuild_edges(mesh):
    pairs={tuple(sorted((a,b))) for f in mesh['faces'].values() for a,b in zip(f['vertices'],f['vertices'][1:]+f['vertices'][:1])}
    mesh['edges']={str(i+1):dict(vertices=list(pair),crease=0,seam=False) for i,pair in enumerate(sorted(pairs))}


class PlantBranchChecksTests(unittest.TestCase):
    def test_two_planes_open_root_shared_stem(self):
        p=params_fixture();mesh,rings=make_mesh(p);report=check_graph(p,mesh)
        self.assertEqual(len(report['forks']),2);self.assertEqual(report['open_collars'],['root']);self.assertFalse(report['solid_volume_certified'])
    def test_all_terminal_caps(self):
        p=params_fixture();p['nodes'][0]['cap']=True;mesh,rings=make_mesh(p);self.assertTrue(check_graph(p,mesh)['solid_volume_certified'])
    def test_moved_station_rejects(self):
        p=params_fixture();mesh,rings=make_mesh(p);mesh['vertices'][rings['stem'][1][0]][0]+=.02
        with self.assertRaises(AssertionError):check_graph(p,mesh)
    def test_wrong_terminal_cap_choice_rejects(self):
        p=params_fixture();mesh,rings=make_mesh(p);p['nodes'][0]['cap']=True
        with self.assertRaises(AssertionError):check_graph(p,mesh)
    def test_permuted_stem_correspondence_rejects(self):
        p=params_fixture();mesh,rings=make_mesh(p);a,b=rings['stem'][1][:2]
        for f in mesh['faces'].values():f['vertices']=[b if v==a else a if v==b else v for v in f['vertices']]
        rebuild_edges(mesh)
        with self.assertRaises(AssertionError):check_graph(p,mesh)
    def test_missing_fork_rejects(self):
        p=params_fixture();mesh,rings=make_mesh(p);poles=[v for v,q in mesh['vertices'].items() if abs(q[0]+4)<.3 and abs(q[1])<.3 and abs(q[2]-7)<.3]
        mesh['faces']={f:q for f,q in mesh['faces'].items() if not set(poles).intersection(q['vertices'])};rebuild_edges(mesh)
        with self.assertRaises(AssertionError):check_graph(p,mesh)
    def test_disconnected_extra_body_rejects(self):
        p=params_fixture();mesh,rings=make_mesh(p);extra=copy.deepcopy(mesh);mapping={v:str(int(v)+len(mesh['vertices'])) for v in extra['vertices']};mesh['vertices'].update({mapping[v]:[q[0]+30,q[1],q[2]] for v,q in extra['vertices'].items()});offset=len(mesh['faces']);mesh['faces'].update({str(int(f)+offset):dict(q,vertices=[mapping[v] for v in q['vertices']]) for f,q in extra['faces'].items()});rebuild_edges(mesh)
        with self.assertRaises(AssertionError):check_graph(p,mesh)

if __name__=='__main__':unittest.main()
