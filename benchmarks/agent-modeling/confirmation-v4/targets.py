"""Curator-only independent targets. SI metres; no modeling-tool dependencies."""
import numpy as np

CASES = ['c01', 'c02', 'c03', 'c04', 'c05', 'c06']
LIMITS = {c:4000 for c in CASES}
TOL = {'c01':.004, 'c02':.003, 'c03':.004, 'c04':.004, 'c05':.003, 'c06':.004}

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
        reach=.48 if r else .36
        return extrusion([(-.06,0),(.06,0),(.06,.68),(reach,.74),(reach,.99),(.06,.91),(-.17,.91),(-.17,.72),(-.06,.68)],-.045,.045)
    if case=='c02':
        back=1.12 if r else .94
        return cells([(-.32,-.30,.42,.32,.30,.50),(-.32,.22,.50,.32,.30,back)]+[(x,y,0,x+.09,y+.09,.42) for x in [-.32,.23] for y in [-.30,.21]])
    if case=='c03':
        tip=.95 if r else .78
        return extrusion([(-.05,0),(.05,0),(.05,.86),(.48,.86),(.48,.72),(tip,1.02),(.48,1.32),(.48,1.18),(-.45,1.18),(-.45,.86),(-.05,.86)],-.035,.035)
    if case=='c04':
        inner=.33 if r else .27
        rings=[]; n=8; b=Builder()
        for radius,z in [(.30,0),(.42,.60),(inner,.60),(.20,.09)]:
            rings.append([(radius*np.cos(2*np.pi*i/n),radius*np.sin(2*np.pi*i/n),z) for i in range(n)])
        b.polygon(rings[0][::-1])
        for low,high in zip(rings,rings[1:]):
            for i in range(n):
                j=(i+1)%n; b.polygon([low[i],low[j],high[j],high[i]])
        b.polygon(rings[-1]); return b.result()
    if case=='c05':
        w=.055 if r else .035
        return cells([(-.50,-.30,0,.50,.30,.08)],[(x-w,-.20,-.01,x+w,.20,.09) for x in [-.30,0,.30]])
    if case=='c06':
        sweep=.52 if r else .32
        return extrusion([(-.65,0),(.65,0),(.65,.08),(sweep,.08),(.10,.85),(-.12,.85),(-.35,.08),(-.65,.08)],-.055,.055)
    raise ValueError(case)

def write_obj(path,vertices,faces):
    from pathlib import Path
    lines=['# Independent curator control; metres, Z up']
    lines += ['v '+' '.join(format(float(x),'.15g') for x in p) for p in vertices]
    lines += ['f '+' '.join(str(int(x)+1) for x in f) for f in faces]
    Path(path).write_text('\n'.join(lines)+'\n')
