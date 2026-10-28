"""Engine-free collar composition calibrations."""
import math
import unittest
from plant_collar_checks import check_collar


def fixture():
    vertices={};faces={};rings=[];radius=.35
    def vertex(p):
        k=len(vertices)+1;vertices[str(k)]=p;return k
    def face(v):faces[str(len(faces)+1)]=dict(vertices=v,corner_uvs=[[0.,0.]]*len(v),hole_starts=[],material=3)
    for z in [0.,.25,.375,.5,.75]:rings.append([vertex([radius*math.cos(i*math.tau/8),radius*math.sin(i*math.tau/8),z]) for i in range(8)])
    for a,b in zip(rings,rings[1:]):
        for i in range(8):face([a[i],a[(i+1)%8],b[(i+1)%8],b[i]])
    bottom=vertex([0.,0.,0.]);top=vertex([0.,0.,.75])
    for i in range(8):face([bottom,rings[0][(i+1)%8],rings[0][i]]);face([top,rings[-1][i],rings[-1][(i+1)%8]])
    mesh=dict(vertices=vertices,faces=faces);rebuild(mesh);return mesh

def rebuild(mesh):
    pairs=set()
    for f in mesh['faces'].values():
        v=f['vertices'];pairs.update(tuple(sorted((a,b))) for a,b in zip(v,v[1:]+v[:1]))
    mesh['edges']={str(i+1):dict(vertices=list(pair),crease=0.,seam=False) for i,pair in enumerate(sorted(pairs))}

class CollarChecks(unittest.TestCase):
    def test_closed_shared_straight_collar(self):
        report=check_collar(fixture(),.35)
        self.assertEqual(report['shared_boundary_edges'],16)
        self.assertAlmostEqual(report['volume'],report['expected_volume'],places=12)
    def test_wrong_radius_rejects(self):
        with self.assertRaises(AssertionError):check_collar(fixture(),.4)
    def test_malformed_middle_ring_rejects(self):
        mesh=fixture();mesh['vertices']['17'][0]+=.01
        with self.assertRaises(AssertionError):check_collar(mesh,.35)
    def test_detached_coincident_boundary_rejects(self):
        mesh=fixture();replace={}
        for old in range(9,17):
            new=len(mesh['vertices'])+1;mesh['vertices'][str(new)]=list(mesh['vertices'][str(old)]);replace[old]=new
        for i in range(9,17):mesh['faces'][str(i)]['vertices']=[replace.get(k,k) for k in mesh['faces'][str(i)]['vertices']]
        rebuild(mesh)
        with self.assertRaises(AssertionError):check_collar(mesh,.35)
    def test_reversed_bridge_face_rejects(self):
        mesh=fixture();mesh['faces']['9']['vertices'].reverse()
        with self.assertRaises(AssertionError):check_collar(mesh,.35)

if __name__=='__main__':unittest.main()
