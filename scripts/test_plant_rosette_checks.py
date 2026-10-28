"""Engine-free calibrations using a simple three-blade golden sheet."""
import copy
import math
import unittest
from plant_rosette_checks import check_rosette


def fixture():
    p=dict(origin=[0.,0.,0.],base_radius=1.,segments=2,blades=[dict(angle=i*math.tau/3,spread=math.pi/6,lean=1.,height=1.,curl=0.,width=1.,camber=0.,twist=0.) for i in range(3)],material=4)
    vertices={'1':[0.,0.,0.]};faces={};rings=[]
    def vertex(q):
        i=len(vertices)+1;vertices[str(i)]=q;return i
    def face(v,uv):faces[str(len(faces)+1)]=dict(vertices=v,corner_uvs=uv,hole_starts=[],material=4)
    boundary=[]
    for blade in p['blades']:
        a=blade['angle'];r=[math.cos(a),math.sin(a),0.];w=[-math.sin(a),math.cos(a),0.]
        root=[]
        for k in range(3):root.append(vertex([math.sqrt(3)/2*r[d]+(k-1)*.5*w[d] for d in range(3)]))
        boundary.extend(root);rings.append([root])
    for i,a in enumerate(boundary):
        ids=[1,a,boundary[(i+1)%len(boundary)]];face(ids,[[vertices[str(v)][0],vertices[str(v)][1]] for v in ids])
    for i,blade in enumerate(p['blades']):
        a=blade['angle'];r=[math.cos(a),math.sin(a),0.];w=[-math.sin(a),math.cos(a),0.]
        mid=[vertex([(math.sqrt(3)/2+.5)*r[d]+(k-1)*.5*w[d]+(.5 if d==2 else 0.) for d in range(3)]) for k in range(3)]
        tip=vertex([(math.sqrt(3)/2+1)*r[d]+(1. if d==2 else 0.) for d in range(3)])
        root=rings[i][0]
        for k in range(2):
            face([root[k+1],root[k],mid[k]],[[(k+1)/2,0.],[k/2,0.],[k/2,.5]])
            face([root[k+1],mid[k],mid[k+1]],[[(k+1)/2,0.],[k/2,.5],[(k+1)/2,.5]])
            face([mid[k+1],mid[k],tip],[[(k+1)/2,.5],[k/2,.5],[.5,1.]])
    pairs=set()
    for f in faces.values():
        v=f['vertices'];pairs.update(tuple(sorted((a,b))) for a,b in zip(v,v[1:]+v[:1]))
    edges={str(i+1):dict(vertices=list(pair),seam=False,crease=0.) for i,pair in enumerate(sorted(pairs))}
    return p,dict(vertices=vertices,faces=faces,edges=edges)


class RosetteChecks(unittest.TestCase):
    def test_golden_connected_sheet(self):
        p,m=fixture();report=check_rosette(p,m)
        self.assertEqual(report['shared_attachment_edges'],6)
        self.assertEqual(report['topology']['boundary_loops'],1)
        self.assertLess(report['maximum_position_error'],1e-12)
    def test_points_override(self):
        p,m=fixture();check_rosette(p,m,copy.deepcopy(m['vertices']))
    def test_wrong_tip_height_rejects(self):
        p,m=fixture();p['blades'][0]['height']+=.1
        with self.assertRaises(AssertionError):check_rosette(p,m)
    def test_wrong_width_rejects(self):
        p,m=fixture();p['blades'][1]['width']+=.1
        with self.assertRaises(AssertionError):check_rosette(p,m)
    def test_broken_root_uv_rejects(self):
        p,m=fixture();m['faces']['10']['corner_uvs'][0][0]=0.
        with self.assertRaises(AssertionError):check_rosette(p,m)
    def test_detached_blade_cards_reject(self):
        p,m=fixture()
        for blade in range(3):
            replacements={}
            for old in range(2+3*blade,5+3*blade):
                new=len(m['vertices'])+1;m['vertices'][str(new)]=list(m['vertices'][str(old)]);replacements[old]=new
            for face in range(10+6*blade,16+6*blade):m['faces'][str(face)]['vertices']=[replacements.get(v,v) for v in m['faces'][str(face)]['vertices']]
        pairs=set()
        for f in m['faces'].values():
            v=f['vertices'];pairs.update(tuple(sorted((a,b))) for a,b in zip(v,v[1:]+v[:1]))
        m['edges']={str(i+1):dict(vertices=list(pair),seam=False,crease=0.) for i,pair in enumerate(sorted(pairs))}
        with self.assertRaises(AssertionError):check_rosette(p,m)
    def test_wrong_curl_camber_twist_reject(self):
        for control,value in [('curl',.1),('camber',.1),('twist',.2)]:
            with self.subTest(control=control):
                p,m=fixture();p['blades'][0][control]=value
                with self.assertRaises(AssertionError):check_rosette(p,m)
    def test_swapped_middle_margins_with_repaired_uv_rejects(self):
        # Exact review counterexample: geometry landmarks, disk topology, root
        # sharing and per-corner UV labels all still match, but the middle row
        # connects backward and folds the blade. Previously accepted.
        p,m=fixture();a,b=11,13
        for face in m['faces'].values():
            face['vertices']=[b if v==a else a if v==b else v for v in face['vertices']]
            for v,uv in zip(face['vertices'],face['corner_uvs']):
                if v==a:uv[0]=0.
                if v==b:uv[0]=1.
        pairs={tuple(sorted((a,b))) for f in m['faces'].values() for a,b in zip(f['vertices'],f['vertices'][1:]+f['vertices'][:1])}
        m['edges']={str(i+1):dict(vertices=list(pair),seam=False,crease=0.) for i,pair in enumerate(sorted(pairs))}
        with self.assertRaisesRegex(AssertionError,'strip/tip correspondence|authored orientation|UV chart'):check_rosette(p,m)
    def test_zero_or_reversed_blade_uv_chart_rejects(self):
        for change in ['zero','reverse']:
            with self.subTest(change=change):
                p,m=fixture();uv=m['faces']['10']['corner_uvs']
                if change=='zero':uv[2]=list(uv[0])
                else:uv[0],uv[1]=uv[1],uv[0]
                with self.assertRaises(AssertionError):check_rosette(p,m)
    def test_collapsed_base_uv_chart_rejects(self):
        p,m=fixture();m['faces']['1']['corner_uvs'][2]=list(m['faces']['1']['corner_uvs'][0])
        with self.assertRaisesRegex(AssertionError,'base reversed/collapsed UV chart'):check_rosette(p,m)
    def test_missing_face_rejects(self):
        p,m=fixture();m['faces'].pop('10')
        with self.assertRaises(AssertionError):check_rosette(p,m)


if __name__=='__main__':unittest.main()
