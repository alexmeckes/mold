#!/usr/bin/env python3
"""Bounded independent curator tests: physical targets and generic grader, no native tools."""
import math,tempfile,unittest
from pathlib import Path
import numpy as np
from grade import Mesh,distances,grade,surface_samples
from targets import CASES,LIMITS,TOL,EXPECTED_EULER,target,write_obj
from control_check import alternate

def area(poly):
    p=np.asarray(poly); return sum(p[i,0]*p[(i+1)%len(p),1]-p[i,1]*p[(i+1)%len(p),0] for i in range(len(p)))/2

def polygon_simple(poly):
    def cross(a,b,c):
        u=b-a; v=c-a; return u[0]*v[1]-u[1]*v[0]
    p=np.asarray(poly); n=len(p)
    for i in range(n):
        for j in range(i+1,n):
            if (i-j)%n in [0,1,n-1]: continue
            a,b=p[i],p[(i+1)%n]; c,d=p[j],p[(j+1)%n]
            if cross(a,b,c)*cross(a,b,d)<-1e-20 and cross(c,d,a)*cross(c,d,b)<-1e-20: return False
    return True

class CuratorTests(unittest.TestCase):
    def test_exact_point_triangle_distances(self):
        m=Mesh([[0,0,0],[1,0,0],[0,1,0]],[[0,1,2]])
        p=np.array([[.2,.2,1],[2,0,0],[1,1,0],[0,0,0],[.25,.25,-.4]])
        np.testing.assert_allclose(distances(p,m),[1,1,math.sqrt(.5),0,.4],atol=1e-12)

    def test_independent_tetrahedron_volume_and_sections(self):
        m=Mesh([[0,0,0],[1,0,0],[0,1,0],[0,0,1]],[[0,2,1],[0,1,3],[1,2,3],[2,0,3]])
        t=m.topology(); self.assertAlmostEqual(t['volume_m3'],1/6); self.assertEqual(t['euler'],2)
        np.testing.assert_allclose(m.section([.1,.1,.1],2),[0,.8],atol=1e-12)
        with self.assertRaisesRegex(ValueError,'positive volume'): Mesh(m.v,m.f[:,::-1]).topology()

    def test_references_topology_and_local_revision_extent(self):
        for c in CASES:
            with self.subTest(case=c):
                old,new=[Mesh(*target(c,s)) for s in ['initial','revised']]
                for m in [old,new]:
                    t=m.topology(); self.assertEqual(t['euler'],EXPECTED_EULER[c]); self.assertLess(t['triangles'],LIMITS[c]/10)
                # Compare physical vertex sets, allowing legitimate changed tessellation near the edited tunnel.
                a={tuple(q) for q in np.round(old.v,11)}; b={tuple(q) for q in np.round(new.v,11)}
                self.assertGreater(len(a&b),min(len(a),len(b))//3)
                self.assertTrue(a-b); self.assertTrue(b-a)
                self.assertGreater(max(distances(surface_samples(new,1327),old).max(),distances(surface_samples(old,1327),new).max()),3*TOL[c])

    def test_independent_analytic_material_volumes(self):
        for stage in ['initial','revised']:
            r=stage=='revised'
            # Wheel = outer polygon minus three explicit aperture polygons.
            holes=[]
            for start in [1,5,9]:
                angles=[30*i for i in range(start,start+4)]
                if r and start==1: angles[0]=45
                points=[(radius*math.cos(math.radians(a)),radius*math.sin(math.radians(a))) for radius,seq in [(.32,angles),(.12,angles[::-1])] for a in seq]
                holes.append(abs(area(points)))
            wheel=(3*.42**2-sum(holes))*.08
            # Signed volume of each triangulated twisted rectangular span, algebraically integrated.
            angles=[0,22.5,62 if r else 45,67.5,90]; A=.48*.20; R2=.24**2+.10**2
            auger=sum(.20/6*(4*A+2*A*math.cos(math.radians(b-a))-4*R2*math.sin(math.radians(b-a))) for a,b in zip(angles,angles[1:]))
            floors=[.05,.07,.085 if r else .04,.06]
            coffer=1.44*.12-sum((.12-z)*(.38**2+.38*.22+.22**2)/3 for z in floors)
            bridge=(1.6-(1.04*.26/2+.56*.50+(1.04*(.18 if r else .26)/2)))*.12
            hs=np.array([[.50,.72,.60],[.68,.92,.74],[.56,.66,.48]])
            terrain=sum(.8*.6/2*(hs[i,j]+hs[i+1,j]+hs[i+1,j+1]+hs[i,j]+hs[i+1,j+1]+hs[i,j+1])/3 for i in range(2) for j in range(2))-(.42 if r else .32)*1.2*.14
            caltrop=.36**3/3+(.0648*math.sqrt(3))/3*(3*.46+(.30 if r else .46))
            expected=dict(zip(CASES,[wheel,auger,coffer,bridge,terrain,caltrop]))
            for c,want in expected.items(): self.assertAlmostEqual(Mesh(*target(c,stage)).topology()['volume_m3'],want,places=11,msg=c+stage)

    def test_semantic_planes_apertures_and_twisted_sections(self):
        for stage in ['initial','revised']:
            r=stage=='revised'
            # Every intermediate cross section of the physical twisted panels is a simple CCW polygon.
            v,f=target('c02',stage)
            def row(angle):
                a=math.radians(angle); c,s=math.cos(a),math.sin(a)
                return np.array([(c*x-s*y,s*x+c*y) for x,y in [(-.24,-.10),(.24,-.10),(.24,.10),(-.24,.10)]])
            angles=[0,22.5,62 if r else 45,67.5,90]
            for low,high in zip(angles,angles[1:]):
                p,q=row(low),row(high)
                for t in np.linspace(.05,.95,19):
                    section=[]
                    for i in range(4):
                        section.extend([(1-t)*p[i]+t*q[i],(1-t)*p[i]+t*q[(i+1)%4]])
                    self.assertTrue(polygon_simple(section)); self.assertGreater(area(section),0)
            # The geological edit preserves the authored top's entire eight physical planes.
            m=Mesh(*target('c05',stage))
            for p in [(-.4,-.3,.0),(.4,.3,.0)]:
                hits=m.section(p,2); self.assertAlmostEqual(hits[0],0.)
            np.testing.assert_allclose(m.section([-.20,.137,.23],0),[-.8,(-.26 if r else -.16),.16,.8],atol=1e-12)
            # All four coffer wells are blind; each vertical section sees exactly bottom and floor.
            m=Mesh(*target('c03',stage))
            for x,y,z in [(-.3,-.3,.05),(.3,-.3,.07),(.3,.3,.085 if r else .04),(-.3,.3,.06)]:
                np.testing.assert_allclose(m.section([x+.013,y+.007,0],2),[0,z],atol=1e-12)

    def test_alternative_tessellation_preserves_surface_and_volume(self):
        for c in CASES:
            for stage in ['initial','revised']:
                v,f=target(c,stage); w,g=alternate(v,f)
                self.assertAlmostEqual(Mesh(v,f).topology()['volume_m3'],Mesh(w,g).topology()['volume_m3'],places=12)
                self.assertLess(distances(Mesh(w,g).t.mean(1),Mesh(v,f)).max(),1e-12)
                self.assertLess(distances(surface_samples(Mesh(v,f),341),Mesh(w,g)).max(),1e-12)
                self.assertAlmostEqual(Mesh(v,f).topology()['surface_area_m2'],Mesh(w,g).topology()['surface_area_m2'],places=12)

    def test_strict_parser_and_stray_geometry(self):
        with tempfile.TemporaryDirectory() as tmp:
            p=Path(tmp)/'bad.obj'; p.write_text('v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n')
            with self.assertRaisesRegex(ValueError,'triangulated'): Mesh.read(p)
            with self.assertRaisesRegex(ValueError,'invalid vertices'): Mesh([[0,0,0],[1,0,0],[0,float('nan'),1]],[[0,1,2]])
            v,f=target('c01','initial')
            with self.assertRaisesRegex(ValueError,'stray'): Mesh(np.vstack([v,[10,10,10]]),f).topology()

    def test_grade_keeps_native_audit_separate(self):
        with tempfile.TemporaryDirectory() as tmp:
            p=Path(tmp)/'target.obj'; write_obj(p,*target('c05','initial'))
            result=grade('c05','initial',p)
            self.assertTrue(result['passed']); self.assertEqual(result['native_gate'],'not_evaluated')

if __name__=='__main__': unittest.main()
