"""Synthetic controls only; no contestant artifacts are used."""
import tempfile
import unittest
from pathlib import Path
import numpy as np
from grader import Mesh, grade, grade_part, circle_check, section_check, rectangle_check


def fixture(part='body', width=100, blind=False, shift=0, seam=False):
    h=width/2
    xs=sorted(set([-h,-h+2,-38,-30,-14,-10,-2,2,10,14,30,38,h-2,h]))
    ys=[-32,-30,-23,-15,-11,11,15,23,30,32]
    faces={}
    def tri(a,b,c):
        key=tuple(sorted((tuple(a),tuple(b),tuple(c))))
        if key in faces: del faces[key]
        else: faces[key]=(tuple(a),tuple(b),tuple(c))
    def prism(points,za,zb):
        a,b,c=points
        tri((*a,za),(*c,za),(*b,za));tri((*a,zb),(*b,zb),(*c,zb))
        for p,q in [(a,b),(b,c),(c,a)]:
            if p < q:
                tri((*p,za),(*q,za),(*q,zb));tri((*p,za),(*q,zb),(*p,zb))
            else:
                tri((*p,za),(*q,za),(*p,zb));tri((*q,za),(*q,zb),(*p,zb))
    for x0,x1 in zip(xs,xs[1:]):
        for y0,y1 in zip(ys,ys[1:]):
            cx,cy=(x0+x1)/2,(y0+y1)/2
            corners=[(x0,y0),(x1,y0),(x1,y1),(x0,y1)]
            base=[(corners[0],corners[1],corners[2]),(corners[0],corners[2],corners[3])]
            if part=='lid':
                if any(abs(cx-a)<2 and abs(cy)<11 for a in [-12,0,12]): continue
                for t in base: prism(t,30,32)
            else:
                hole=abs(abs(cx)-34)<.01 and abs(abs(cy)-19)<.01
                if hole:
                    # CCW inner circle, each quadrant faces one square corner.
                    ring=[(cx+shift+2*np.cos(a),cy+2*np.sin(a)) for a in np.linspace(-3*np.pi/4,5*np.pi/4,17)[:-1]]
                    base=[]
                    for k in range(4):
                        c=corners[k]; nxt=corners[(k+1)%4]
                        for j in range(4): base.append((c,ring[(4*k+j+1)%16],ring[4*k+j]))
                        base.append((c,nxt,ring[(4*k+4)%16]))
                    if blind:
                        for j in range(16): prism(((cx+shift,cy),ring[j],ring[(j+1)%16]),0,1)
                for t in base: prism(t,0,2)
                if abs(cx)>h-2 or abs(cy)>30:
                    for t in base: prism(t,2,30)
    vertices=[]; fs=[]; ids={}
    for face in faces.values():
        f=[]
        for p in face:
            if seam:
                f.append(len(vertices)); vertices.append(p)
            else:
                if p not in ids: ids[p]=len(vertices); vertices.append(p)
                f.append(ids[p])
        fs.append(f)
    return Mesh(vertices,fs)


def write_obj(mesh,path):
    path.write_text(''.join('v %.12g %.12g %.12g\n'%tuple(p/1000) for p in mesh.v)+''.join('f %d %d %d\n'%tuple(f+1) for f in mesh.f))

class Controls(unittest.TestCase):
    def test_positive_stages_and_seams(self):
        for width in (100,120):
            for part in ('body','lid'):
                with self.subTest(width=width,part=part): grade_part(fixture(part,width,seam=True),part,width)
    def test_blind_recess(self):
        # Independent ray control catches a plug even if cap analysis fails first.
        m=fixture(blind=True)
        with self.assertRaises(ValueError): section_check(m,[-34,-19,0],[])
        with self.assertRaises(ValueError): grade_part(m,'body',100)
    def test_shifted_hole_with_good_outer_bounds(self):
        m=fixture(shift=.6)
        self.assertTrue(np.allclose(m.v.min(0),[-50,-32,0]))
        with self.assertRaises(ValueError): grade_part(m,'body',100)
    def test_low_sides_and_non_circle(self):
        for n in [8,12]:
            a=np.arange(n)*2*np.pi/n
            with self.assertRaises(ValueError): circle_check(np.c_[2*np.cos(a),2*np.sin(a)],(0,0))
        a=np.arange(32)*2*np.pi/32
        with self.assertRaises(ValueError): circle_check(np.c_[2*np.cos(a),1.7*np.sin(a)],(0,0))
    def test_allowed_combined_feature_tolerances(self):
        a=np.arange(32)*2*np.pi/32
        circle_check(np.c_[2.12*np.cos(a)+.24,2.12*np.sin(a)-.24],(0,0))
        rectangle_check(np.array([[-2.12,-11.12],[2.12,-11.12],[2.12,11.12],[-2.12,11.12]])+[.24,-.24],[-2,-11,2,11])
        grade_part(fixture(shift=.24),'body',100)
    def test_thickness_directly(self):
        m=fixture('lid')
        m.v[:,2]=np.where(m.v[:,2]<31,30.2,31.8); m.t=m.v[m.f]
        with self.assertRaises(ValueError): section_check(m,[6,0,0],[30,32])

    def test_reverse_and_extra_shell(self):
        m=fixture('lid')
        with self.assertRaises(ValueError): Mesh(m.v,m.f[:,::-1]).topology()
        with self.assertRaises(ValueError): Mesh(np.r_[m.v,m.v+[0,0,5]],np.r_[m.f,m.f+len(m.v)]).topology()
    def test_io_missing_finite_and_stage(self):
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)
            self.assertFalse(grade(p,'initial')['passed'])
            for part in ['body','lid']: write_obj(fixture(part),p/(part+'.obj'))
            self.assertTrue(grade(p,'initial')['passed'])
            self.assertFalse(grade(p,'revised')['passed'])
            (p/'body.obj').write_text('v nan 0 0\nf 1 1 1\n')
            self.assertFalse(grade(p,'initial')['passed'])

if __name__=='__main__': unittest.main()
