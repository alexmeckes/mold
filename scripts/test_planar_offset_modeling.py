"""Independent oracle tests, including deliberate area, hole and position faults."""
import copy
import math
import unittest

from verify_planar_offset_modeling import audit, compare_points, signed_area, square_points, armor_points


def planar_mesh(rings):
    vertices={};ids=[];starts=[];edges={};i=0
    for ring in rings:
        if ids:starts.append(len(ids))
        group=[]
        for point in ring:
            vertices[str(i)]=point;ids.append(i);group.append(i);i+=1
        for a,b in zip(group,group[1:]+group[:1]):edges[str(len(edges))]=dict(vertices=[a,b])
    return dict(vertices=vertices,edges=edges,faces={'0':dict(vertices=ids,hole_starts=starts,corner_uvs=[[p[0],p[1]] for p in vertices.values()],material=3)})


class PlanarOffsetOracle(unittest.TestCase):
    def test_square_join_areas(self):
        targets=dict(miter=25,bevel=24.5,round=24+2*4*.5**2*math.sin(math.pi/8))
        for join,area in targets.items():
            self.assertAlmostEqual(signed_area(square_points(join)),area)
        self.assertEqual([len(square_points(j)) for j in targets],[4,8,20])

    def test_holed_face_area_euler_and_boundary(self):
        mesh=planar_mesh([[[0,0,0],[8,0,0],[8,4,0],[6,4,0],[6,6,0],[0,6,0]],[[2,2,0],[2,3,0],[4,3,0],[4,2,0]]])
        report=audit(mesh)
        self.assertEqual(report['projected_signed_area'],42)
        self.assertEqual(report['boundary_loops'],2)
        self.assertEqual(report['components'],1)
        # Faces with a hole have Euler weight zero, not one.
        self.assertEqual(report['euler_characteristic'],0)
        altered=copy.deepcopy(mesh);altered['faces']['0']['hole_starts']=[]
        with self.assertRaises(AssertionError):audit(altered)

    def test_geometry_mutation_and_wrong_width_reject(self):
        mesh=dict(vertices={str(i):p for i,p in enumerate(armor_points(.25))})
        self.assertEqual(compare_points(mesh,armor_points(.25)),0)
        with self.assertRaises(AssertionError):compare_points(mesh,armor_points(.375))
        mesh['vertices']['0'][0]+=.00001
        with self.assertRaises(AssertionError):compare_points(mesh,armor_points(.25))

    def test_independent_band_area(self):
        for width in (.25,.375):
            p=armor_points(width)
            area=signed_area(p[:6])-signed_area(p[6:12])+signed_area(p[12:16])-signed_area(p[16:])
            self.assertAlmostEqual(area,34*width)


if __name__=='__main__':unittest.main()
