"""Curator-only independent targets. SI metres; no modeling-tool dependencies."""
import numpy as np

CASES = ['c01', 'c02', 'c03', 'c04', 'c05', 'c06']
LIMITS = {'c01':2400, 'c02':3600, 'c03':4000, 'c04':3600, 'c05':4000, 'c06':3000}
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
        # Cast traffic barrier; shoulder contour changes, base remains anchored.
        h, shoulder, top=(1.05,.57,.18) if r else (.9,.48,.12)
        return extrusion([(-.34,0),(.34,0),(.34,.12),(top,shoulder),(top,h),(-top,h),(-top,shoulder),(-.34,.12)],-1.2,1.2)
    if case=='c02':
        end,cy=(.60,.44) if r else (.48,.32)
        boxes=[(-.32,0,0,.32,end,.10),(-.08,0,0,.08,.12,.72)]
        cuts=[(x-.04,cy-.06,-.01,x+.04,cy+.06,.11) for x in [-.23,.23]]
        return cells(boxes,cuts)
    if case=='c03':
        end=2.0 if r else 1.7
        boxes=[(0,-.7,0,.35,.7,.20),(.35,-.7,0,.70,.7,.40),(.70,-.7,0,end,.7,.60),
               (1.05,-.7,.6,end,-.58,.80),(1.05,.58,.6,end,.7,.80)]
        return cells(boxes)
    if case=='c04':
        # Faceted shield front, inset ridge, flat central boss and flat back.
        width=.55 if r else .45; depth=-.12 if r else -.18
        outline=np.array([(0,0),(.34,.24),(width,.82),(width,1.08),(.28,1.2),(-.28,1.2),(-width,1.08),(-width,.82),(-.34,.24)])
        # Outline is CCW in XZ. Rings contract about shield centre (0,.65).
        center=np.array([0,.65]); b=Builder(); rings=[]
        for scale,y in [(1,-.04),(.86,-.08),(.26,depth)]:
            ring=outline*scale+center*(1-scale); rings.append([(x,y,z) for x,z in ring])
        for outer,inner in zip(rings,rings[1:]):
            for i in range(len(outline)):
                j=(i+1)%len(outline); b.polygon([outer[i],outer[j],inner[j],inner[i]])
        b.polygon(rings[-1])
        back=[(x,0,z) for x,z in outline]
        for i in range(len(outline)):
            j=(i+1)%len(outline); b.polygon([rings[0][i],back[i],back[j],rings[0][j]])
        b.polygon(back[::-1]); return b.result()
    if case=='c05':
        boxes=[(-.20,-.8,.2,.20,.20,.6),(-.20,-.20,.2,.20,.20,1.2)]
        if r: boxes.append((-.28,-.28,1.12,.28,.28,1.2))
        cuts=[(-.16,-.81,.24,.16,.16,.56),(-.16,-.16,.24,.16,.16,1.21)]
        return cells(boxes,cuts)
    if case=='c06':
        half,top=(.75,2.15) if r else (.65,2.05)
        # Outline includes the open-bottom doorway, so a single concave extrusion.
        p=[(-.9,0),(-half,0),(-half,top-.10),(-half+.10,top),(half-.10,top),(half,top-.10),(half,0),(.9,0),(.9,2.25),(.75,2.4),(-.75,2.4),(-.9,2.25)]
        return extrusion(p,-.15,.15)
    raise ValueError(case)

def write_obj(path,vertices,faces):
    from pathlib import Path
    lines=['# Independent curator control; metres, Z up']
    lines += ['v '+' '.join(format(float(x),'.15g') for x in p) for p in vertices]
    lines += ['f '+' '.join(str(int(x)+1) for x in f) for f in faces]
    Path(path).write_text('\n'.join(lines)+'\n')
