"""Calibrate independent roof checks against deliberately invalid surfaces."""
import unittest
from building_shell_geometry_checks import check_domain,check_roof_surface,roof_height,contains_point_exact

C=dict(main_length=12,main_depth=6,wing_width=6,wing_length=10,floor_elevation=.75,floor_height=3,roof_pitch=.5)

class BuildingShellGeometryTests(unittest.TestCase):
    def test_shared_gable_diagonal_exact_containment(self):
        # Changed-workflow witness: float cross products rounded negative for
        # both directions of one shared diagonal, hiding both gable triangles.
        p=[0.37245870393900893,-0.08815120711562897]
        triangles=[[[3.25,.125,8.859375],[-.125,.125,6.75],[-.125,-.125,6.75]],
                   [[3.25,.125,8.859375],[-.125,-.125,6.75],[3.25,-.125,8.859375]]]
        self.assertTrue(any(contains_point_exact(t,p) for t in triangles))
        # Points beyond the actual rectangle remain excluded without tolerance.
        self.assertFalse(any(contains_point_exact(t,[p[0],-.1250000000001]) for t in triangles))

    def test_misplaced_equalarea_domain_rejects(self):
        triangles=[[[2,0,0],[3,0,0],[3,1,0]],[[2,0,0],[3,1,0],[2,1,0]]]
        with self.assertRaisesRegex(AssertionError,'outside authored footprint'):
            check_domain(triangles,[(0,1,0,1)])

    def test_triangle_bridging_valley_rejects(self):
        # Full target coverage and correct corner heights, but large triangles
        # cross main/wing tent switches and their reentrant valley.
        o=.375;d=C['main_depth'];b=C['wing_width'];l=C['main_length'];h=C['wing_length']
        triangles=[]
        for x0,x1,y0,y1 in [(-o,l+o,-o,d+o),(-o,b+o,d+o,h+o)]:
            a,bp,c,e=[[x,y,roof_height(C,[x,y])] for x,y in [(x0,y0),(x1,y0),(x1,y1),(x0,y1)]]
            triangles.extend([[a,bp,c],[a,c,e]])
        with self.assertRaisesRegex(AssertionError,'roof analytic overlay height'):
            check_roof_surface(triangles,C)

if __name__=='__main__':unittest.main()
