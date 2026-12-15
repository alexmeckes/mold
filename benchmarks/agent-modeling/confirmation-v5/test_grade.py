#!/usr/bin/env python3
"""Independent curator checks; synthetic geometry only, no contestant/native tools."""
import math
from pathlib import Path
import tempfile
import unittest
import numpy as np
from grade import Mesh,distances,grade
from targets import CASES,LIMITS,TOL,target,write_obj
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
                    t=Mesh(x,y).topology(); self.assertEqual(t['euler'],2)
                    self.assertLess(t['triangles'],LIMITS[c]/10)
                self.assertEqual(v.shape,w.shape)
                movement=np.linalg.norm(w-v,axis=1)
                self.assertGreater(movement.max(),10*TOL[c])
                self.assertTrue(np.any(movement==0),'unaffected source features must remain')
                self.assertTrue(np.any(movement>0))

    def test_independent_analytic_material_volumes(self):
        # Width-height integration along the four hull stations.
        w=[.48,.84,.68,.32]; h=[.22,.48,.38,.12]; y=[-.8,-.3,.35,.75]
        hull=sum((y[i+1]-y[i])*(w[i]*h[i]+(w[i]*(h[i+1]-h[i])+h[i]*(w[i+1]-w[i]))/2+(w[i+1]-w[i])*(h[i+1]-h[i])/3) for i in range(3))
        radii=[.21,.19,.16,.13,.09]; z=[0,.35,.70,1.05,1.35]
        trunk=sum(2*math.sqrt(2)*(z[i+1]-z[i])*(radii[i]**2+radii[i]*radii[i+1]+radii[i+1]**2)/3 for i in range(4))
        # Independent integrals of the two piecewise linear height functions.
        f_integral=.3*(0/2+.06+.09+.04+0/2)
        g_integral=.2*(0+.02)/2+.3*(.02+.07)/2+.3*(.07+0)/2
        mat=1.2*.8*.08+.8*f_integral+1.2*g_integral
        a=.34; b=.26; d=a-b
        bevel=(2*b)**3+6*(2*b)**2*d+12*b*d*d+8*d**3/6
        cradle=1.2*.8*.1+2*.12*.8*.4+.96*.12*.4-.12*.24*.22
        expected={'c01':hull,'c02':trunk,'c03':mat,'c04':.017178,'c05':bevel,'c06':cradle}
        for c,want in expected.items():
            self.assertAlmostEqual(Mesh(*target(c,'initial')).topology()['volume_m3'],want,places=12,msg=c)
        self.assertAlmostEqual(Mesh(*target('c02','revised')).topology()['volume_m3'],trunk,places=12)
        self.assertAlmostEqual(Mesh(*target('c06','revised')).topology()['volume_m3'],cradle-.12*.24*.11,places=12)

    def test_simple_outline_has_no_crossing_and_both_caps_remain_flat(self):
        # The sole silhouette case is independently checked as a simple 2-D polygon.
        def cross(a,b,c):
            q=b-a; r=c-a; return q[0]*r[1]-q[1]*r[0]
        for stage in ['initial','revised']:
            v,f=target('c04',stage); p=v[:8,:2]
            area=sum(p[i,0]*p[(i+1)%8,1]-p[i,1]*p[(i+1)%8,0] for i in range(8))/2
            self.assertGreater(area,0)
            for i in range(8):
                for j in range(i+1,8):
                    if (i-j)%8 in [0,1,7]: continue
                    a,b=p[i],p[(i+1)%8]; c,d=p[j],p[(j+1)%8]
                    self.assertFalse(cross(a,b,c)*cross(a,b,d)<0 and cross(c,d,a)*cross(c,d,b)<0)
            self.assertAlmostEqual(Mesh(v,f).topology()['volume_m3'],area*.06,places=12)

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
