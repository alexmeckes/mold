"""Exact projected overlap and represented cap height on the frozen housing fixture."""
from fractions import Fraction as F
from pathlib import Path
import json,sys

def cross(a,b,c):
    return (b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])

def clip(subject, triangle):
    orient=1 if cross(*triangle)>0 else -1
    for a,b in zip(triangle, triangle[1:]+triangle[:1]):
        if not subject:break
        cut=[]
        for p,q in zip(subject,subject[1:]+subject[:1]):
            dp=orient*cross(a,b,p);dq=orient*cross(a,b,q)
            if dp>=0:cut.append(p)
            if dp*dq<0:
                u=dp/(dp-dq)
                cut.append(tuple(p[k]+u*(q[k]-p[k]) for k in range(2)))
        subject=cut
    return subject

def assess(mesh, sheet):
    area=F(0);heights=[]
    for f in mesh['faces'].values():
        if f['material']!=9:continue
        xyz=[tuple(F(x) for x in mesh['vertices'][str(v)]) for v in f['vertices']]
        tri=[q[:2] for q in xyz]
        pts=clip(sheet[:],tri)
        if len(pts)<3:continue
        area+=abs(sum(p[0]*q[1]-p[1]*q[0] for p,q in zip(pts,pts[1:]+pts[:1])))/2
        a,b,c=xyz
        den=cross(a,b,c)
        for p in pts:
            z=(cross(b,c,p)*a[2]+cross(c,a,p)*b[2]+cross(a,b,p)*c[2])/den
            heights.append(z-(1+p[0]/8+p[1]/16))
    return area,heights

if __name__=='__main__':
    p=Path(sys.argv[1]);m=json.loads(p.read_bytes())
    # Input triangle strictly inside the housing walls, away from the actual aperture.
    sheet=[(F('-1.25'),F('-.125')),(F('-.75'),F('-.125')),(F(-1),F('.125'))]
    area,heights=assess(m,sheet)
    assert area==abs(cross(*sheet))/2==F(1,16)
    bore,h=assess(m,[(F('-.125'),F('-.125')),(F('.125'),F('-.125')),(F(0),F('.125'))])
    assert bore==0 and not h
    print(json.dumps(dict(area=str(area),bore_overlap=str(bore),min_cap_minus_ideal=str(min(heights)),max_cap_minus_ideal=str(max(heights)),min_float=float(min(heights)),max_float=float(max(heights))),indent=2))
