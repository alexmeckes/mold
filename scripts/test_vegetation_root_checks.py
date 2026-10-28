"""Engine-free positive and negative calibrations for the woodland root oracle."""
import copy
import math
import unittest
from vegetation_root_checks import check_root


def fixture(capped=True):
    params=dict(origin=[2.,-1.,1.25],height=.5,trunk_radius=.35,base_radius=.5,
                rotation=.2,radial_segments=16,height_segments=3,
                lobes=[dict(angle=0.,reach=.25,angular_width=math.pi/4)],cap_top=capped,material=3)
    # Golden base samples for one cosine-squared lobe at 0, half-width pi/4.
    base=[.5]*16;base[0]=.75;base[1]=base[15]=.625
    vertices={};faces={};edges={};rings=[]
    def vertex(point):
        ident=len(vertices)+1;vertices[str(ident)]=point;return ident
    def face(ids,uv):
        faces[str(len(faces)+1)]=dict(vertices=ids,corner_uvs=uv,hole_starts=[],material=3)
    n=16;rows=3;origin=params['origin'];rotation=params['rotation'];height=params['height']
    radii=[]
    for j in range(rows+1):
        radii.append([.35+(r-.35)*(1-j/rows)**2 for r in base])
        rings.append([vertex([origin[0]+r*math.cos(rotation+math.tau*i/n),origin[1]+r*math.sin(rotation+math.tau*i/n),origin[2]+height*j/rows]) for i,r in enumerate(radii[-1])])
    bottom=vertex(list(origin));top=vertex([origin[0],origin[1],origin[2]+height]) if capped else None
    for row in range(rows):
        for angle in range(n):
            other=(angle+1)%n;a,b=rings[row][angle],rings[row][other];c,d=rings[row+1][other],rings[row+1][angle]
            face([a,b,c],[[angle/n,row/rows],[(angle+1)/n,row/rows],[(angle+1)/n,(row+1)/rows]])
            face([a,c,d],[[angle/n,row/rows],[(angle+1)/n,(row+1)/rows],[angle/n,(row+1)/rows]])
    def cap_uv(ids):return [[vertices[str(k)][0]-origin[0],vertices[str(k)][1]-origin[1]] for k in ids]
    for i in range(n):
        other=(i+1)%n;ids=[bottom,rings[0][other],rings[0][i]];face(ids,cap_uv(ids))
        if capped:
            ids=[top,rings[-1][i],rings[-1][other]];face(ids,cap_uv(ids))
    pairs=set()
    for f in faces.values():
        ids=f['vertices']
        pairs.update(tuple(sorted((a,b))) for a,b in zip(ids,ids[1:]+ids[:1]))
    for pair in sorted(pairs):edges[str(len(edges)+1)]=dict(vertices=list(pair),seam=False,crease=0.)
    return params,dict(vertices=vertices,faces=faces,edges=edges)


class RootChecks(unittest.TestCase):
    def test_closed_known_lobe_area_volume(self):
        params,mesh=fixture();report=check_root(params,mesh)
        self.assertEqual(report['topology']['euler_characteristic'],2)
        self.assertAlmostEqual(report['volume'],report['expected_volume'],places=12)
        self.assertLess(report['maximum_position_error'],1e-12)
        self.assertEqual(report['uv_seam_corners'],9)

    def test_open_collar_and_overridden_points(self):
        params,mesh=fixture(False);report=check_root(params,mesh,copy.deepcopy(mesh['vertices']))
        self.assertEqual(report['topology']['boundary_edges'],16)
        self.assertAlmostEqual(report['volume'],report['expected_volume'],places=12)

    def test_malformed_collar_rejects(self):
        params,mesh=fixture();mesh['vertices']['49'][0]+=.01
        with self.assertRaises(AssertionError):check_root(params,mesh)

    def test_wrong_lobe_shape_rejects(self):
        params,mesh=fixture();params['lobes'][0]['angle']=math.pi
        with self.assertRaises(AssertionError):check_root(params,mesh)

    def test_broken_uv_seam_rejects(self):
        params,mesh=fixture();mesh['faces']['31']['corner_uvs'][1][0]=0.
        with self.assertRaises(AssertionError):check_root(params,mesh)

    def test_missing_top_triangle_rejects(self):
        params,mesh=fixture();mesh['faces'].pop('98')
        with self.assertRaises(AssertionError):check_root(params,mesh)


if __name__=='__main__':unittest.main()
