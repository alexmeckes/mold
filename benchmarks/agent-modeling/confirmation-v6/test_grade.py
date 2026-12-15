#!/usr/bin/env python3
"""Independent curator checks; synthetic geometry only, no contestant/native tools."""
import math
from pathlib import Path
import tempfile
import unittest
import numpy as np
from grade import Mesh,distances,grade
from targets import CASES,LIMITS,TOL,EXPECTED_EULER,target,write_obj
from control_check import alternate


class CuratorTests(unittest.TestCase):
    def test_exact_point_triangle_distances(self):
        m=Mesh([[0,0,0],[1,0,0],[0,1,0]],[[0,1,2]])
        points=np.array([[.2,.2,1],[2,0,0],[1,1,0],[0,0,0],[.25,.25,-.4]])
        np.testing.assert_allclose(distances(points,m),[1,1,math.sqrt(.5),0,.4],atol=1e-12)

    def test_closed_tetrahedron_volume_winding_and_sections(self):
        # A separate standard tetrahedron with known 1/6 signed volume.
        m=Mesh([[0,0,0],[1,0,0],[0,1,0],[0,0,1]],[[0,2,1],[0,1,3],[1,2,3],[2,0,3]])
        t=m.topology(); self.assertAlmostEqual(t['volume_m3'],1/6); self.assertEqual(t['euler'],2)
        np.testing.assert_allclose(m.section([.1,.1,.1],2),[0,.8],atol=1e-12)
        with self.assertRaisesRegex(ValueError,'positive volume'): Mesh(m.v,m.f[:,::-1]).topology()

    def test_all_reference_topology_and_native_revision_extent(self):
        for c in CASES:
            v,f=target(c,'initial'); w,g=target(c,'revised')
            with self.subTest(case=c):
                for x,y in [(v,f),(w,g)]:
                    t=Mesh(x,y).topology(); self.assertEqual(t['euler'],EXPECTED_EULER[c])
                    self.assertLess(t['triangles'],LIMITS[c]/10)
                self.assertEqual(v.shape,w.shape)
                movement=np.linalg.norm(w-v,axis=1)
                self.assertGreater(movement.max(),10*TOL[c])
                self.assertTrue(np.any(movement==0),'unaffected source features must remain')
                self.assertTrue(np.any(movement>0))

    def test_independent_analytic_material_volumes(self):
        # Independent cross-section integrals and elementary planar area sums.
        for stage in ['initial','revised']:
            r=stage=='revised'
            radii=[.10,.10,.31,.47 if r else .40,.26,.07]; zs=[0,.40,.44,.54,.72,.82]
            mushroom=sum((zs[i+1]-zs[i])*(radii[i]**2+radii[i]*radii[i+1]+radii[i+1]**2) for i in range(5))
            roof=.55*1.4-.4*.7**2+.25*.25*((.98 if r else .82)-(.55-.4*.275))
            link=3*(.55*.36-.35*.19)*.12+(0.5*.12*(2*.36*.5)*(.12+.1*(.55+.67+.55*math.cos(math.pi/6))/3) if r else 0.)
            pts=[(-.50,-.20),(-.20,-.42),(.25,-.38),(.48,-.10),(.42,.25),(.08,.43),(-.30,.35),(-.48,.10)]
            heights=[.20,.32,.24,.38,.29,.36,.23,.31]; apex=np.array([.15 if r else .03,-.04])
            rock=0.
            for i in range(8):
                j=(i+1)%8; a=np.array(pts[i])-apex; b=np.array(pts[j])-apex
                area=(a[0]*b[1]-a[1]*b[0])/2
                self.assertGreater(area,0)
                rock+=area*(.76+heights[i]+heights[j])/3
            foot=.72*.4*.22+.16*.12*(.38+(.64 if r else .50)+.34)
            crescent=(.276 if r else .301)*.08
            expected={'c01':mushroom,'c02':roof,'c03':link,'c04':rock,'c05':foot,'c06':crescent}
            for c,want in expected.items():
                self.assertAlmostEqual(Mesh(*target(c,stage)).topology()['volume_m3'],want,places=12,msg=c+stage)

    def test_simple_outline_has_no_crossing_and_both_caps_remain_flat(self):
        # The sole silhouette case is independently checked as a simple 2-D polygon.
        def cross(a,b,c):
            q=b-a; r=c-a; return q[0]*r[1]-q[1]*r[0]
        for stage in ['initial','revised']:
            v,f=target('c06',stage); p=v[:10,:2]
            area=sum(p[i,0]*p[(i+1)%10,1]-p[i,1]*p[(i+1)%10,0] for i in range(10))/2
            self.assertGreater(area,0)
            for i in range(10):
                for j in range(i+1,8):
                    if (i-j)%10 in [0,1,9]: continue
                    a,b=p[i],p[(i+1)%10]; c,d=p[j],p[(j+1)%10]
                    self.assertFalse(cross(a,b,c)*cross(a,b,d)<0 and cross(c,d,a)*cross(c,d,b)<0)
            self.assertAlmostEqual(Mesh(v,f).topology()['volume_m3'],area*.08,places=12)

    def test_alternative_tessellation_preserves_surface_and_volume(self):
        for c in CASES:
            for stage in ['initial','revised']:
                v,f=target(c,stage); w,g=alternate(v,f)
                self.assertAlmostEqual(Mesh(v,f).topology()['volume_m3'],Mesh(w,g).topology()['volume_m3'],places=12)
                self.assertLess(distances(Mesh(w,g).t.mean(1),Mesh(v,f)).max(),1e-12)

    def test_parser_rejects_untriangulated_nonfinite_and_stray_geometry(self):
        with tempfile.TemporaryDirectory() as tmp:
            p=Path(tmp)/'bad.obj'
            p.write_text('v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n')
            with self.assertRaisesRegex(ValueError,'triangulated'): Mesh.read(p)
            with self.assertRaisesRegex(ValueError,'invalid vertices'): Mesh([[0,0,0],[1,0,0],[0,float('nan'),1]],[[0,1,2]])
            v,f=target('c01','initial')
            with self.assertRaisesRegex(ValueError,'stray'): Mesh(np.vstack([v,[10,10,10]]),f).topology()

    def test_grade_requires_separate_native_audit(self):
        with tempfile.TemporaryDirectory() as tmp:
            p=Path(tmp)/'target.obj'; write_obj(p,*target('c05','initial'))
            r=grade('c05','initial',p)
            self.assertTrue(r['passed']); self.assertEqual(r['native_gate'],'not_evaluated')


if __name__=='__main__': unittest.main()
