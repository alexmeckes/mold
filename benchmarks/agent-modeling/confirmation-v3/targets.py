"""Curator-only independent targets. SI metres; no modeling-tool dependencies."""
import numpy as np

CASES = ['c01', 'c02', 'c03', 'c04', 'c05', 'c06']
LIMITS = {c:4000 for c in CASES}
TOL = {'c01':.006, 'c02':.003, 'c03':.006, 'c04':.004, 'c05':.003, 'c06':.005}

class Builder:
    def __init__(self): self.v=[]; self.f=[]; self.ids={}
    def vertex(self,p):
        p=tuple(float(x) for x in p)
        if p not in self.ids: self.ids[p]=len(self.v); self.v.append(p)
        return self.ids[p]
    def polygon(self, ps):
        ids=[self.vertex(p) for p in ps]
        for i in range(1,len(ids)-1): self.f.append((ids[0],ids[i],ids[i+1]))
    def result(self): return np.asarray(self.v), np.asarray(self.f,dtype=int)

def cells(boxes, cuts=()):
    """Exact boundary of a union of orthogonal solids minus rectangular voids."""
    coords=[sorted({q[k] for b in list(boxes)+list(cuts) for q in (b[:3],b[3:])}) for k in range(3)]
    shape=tuple(len(q)-1 for q in coords); mask=np.zeros(shape,dtype=bool)
    for ijk in np.ndindex(shape):
        p=[(coords[k][i]+coords[k][i+1])/2 for k,i in enumerate(ijk)]
        contains=lambda b: all(b[k]<p[k]<b[k+3] for k in range(3))
        mask[ijk]=any(contains(b) for b in boxes) and not any(contains(b) for b in cuts)
    b=Builder()
    # Every exposed grid-cell rectangle is tessellated independently; exact seams weld.
    for ijk in np.ndindex(shape):
        if not mask[ijk]: continue
        for axis in range(3):
            other=[k for k in range(3) if k!=axis]
            for side in [-1,1]:
                j=list(ijk); j[axis]+=side
                if 0<=j[axis]<shape[axis] and mask[tuple(j)]: continue
                ps=[]
                for u,w in [(0,0),(1,0),(1,1),(0,1)]:
                    p=[0.,0.,0.]; p[axis]=coords[axis][ijk[axis]+(side==1)]
                    p[other[0]]=coords[other[0]][ijk[other[0]]+u]
                    p[other[1]]=coords[other[1]][ijk[other[1]]+w]; ps.append(p)
                normal=np.cross(np.array(ps[1])-ps[0],np.array(ps[2])-ps[0])
                if normal[axis]*side<0: ps.reverse()
                b.polygon(ps)
    return b.result()

def earclip(poly):
    p=np.asarray(poly); ids=list(range(len(p))); fs=[]
    def cross(a,b,c): return np.cross(b-a,c-a).item()
    while len(ids)>3:
        found=False
        for j in range(len(ids)):
            a,b,c=[ids[k%len(ids)] for k in [j-1,j,j+1]]
            if cross(p[a],p[b],p[c])<=1e-12: continue
            def inside(q): return min(cross(p[a],p[b],q),cross(p[b],p[c],q),cross(p[c],p[a],q))>=-1e-12
            if any(inside(p[k]) for k in ids if k not in (a,b,c)): continue
            fs.append((a,b,c)); ids.pop(j); found=True; break
        if not found: raise ValueError('invalid profile')
    fs.append(tuple(ids)); return fs

def extrusion(profile, y0, y1):
    # Positive XZ profile; XZ's positive normal is -Y.
    p=np.asarray(profile); n=len(p)
    v=np.array([(x,y,z) for y in [y0,y1] for x,z in p])
    f=[]
    for a,b,c in earclip(p): f.extend([(a,b,c),(c+n,b+n,a+n)])
    for a in range(n):
        b=(a+1)%n; f.extend([(a,a+n,b+n),(a,b+n,b)])
    return v,np.asarray(f)

def target(case, stage):
    r=stage=='revised'
    if case=='c01':
        # Alternating battlements on a continuous parapet, no coincident solids.
        h=1.25 if r else 1.10
        return cells([(-1.5,-.18,0,1.5,.18,.72)]+[(x,-.18,.72,x+.40,.18,h) for x in [-1.5,-.4,.7]])
    if case=='c02':
        shelf=.72 if r else .60
        return cells([(-.5,-.3,0,.5,.3,.08),(-.5,.22,.08,.5,.3,1.2),(-.5,-.3,.08,-.42,.22,1.2),(.42,-.3,.08,.5,.22,1.2),(-.42,-.3,shelf,.42,.22,shelf+.06)])
    if case=='c03':
        jaw=.16 if r else .12
        # A flat open jaw key; fork notch opens through the left end.
        return extrusion([(-.65,-.24),(-.30,-.24),(-.20,-.09),(.65,-.09),(.75,0),(.65,.09),(-.20,.09),(-.30,.24),(-.65,.24),(-.65,jaw),(-.38,jaw),(-.38,-jaw),(-.65,-jaw)],-.035,.035)
    if case=='c04':
        plateau=1.2 if r else .8
        return extrusion([(-1.6,0),(1.6,0),(1.6,.12),(plateau,.65),(-.8,.65),(-1.6,.12)],-.60,.60)
    if case=='c05':
        bore=.13 if r else .10
        return cells([(-.35,-.35,0,.35,.35,.7)],[(-bore,-.36,.25,bore,.36,.45),(-.36,-bore,.25,.36,bore,.45)])
    if case=='c06':
        crown=.58 if r else .45
        b=Builder(); n=8; rings=[]
        for radius,z in [(.16,0),(.40,.18),(.40,.30),(.22,crown)]:
            rings.append([(radius*np.cos(2*np.pi*i/n),radius*np.sin(2*np.pi*i/n),z) for i in range(n)])
        b.polygon(rings[0][::-1])
        for low,high in zip(rings,rings[1:]):
            for i in range(n):
                j=(i+1)%n; b.polygon([low[i],low[j],high[j],high[i]])
        b.polygon(rings[-1]); return b.result()
    raise ValueError(case)

def write_obj(path,vertices,faces):
    from pathlib import Path
    lines=['# Independent curator control; metres, Z up']
    lines += ['v '+' '.join(format(float(x),'.15g') for x in p) for p in vertices]
    lines += ['f '+' '.join(str(int(x)+1) for x in f) for f in faces]
    Path(path).write_text('\n'.join(lines)+'\n')
