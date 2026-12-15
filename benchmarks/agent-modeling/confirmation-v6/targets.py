"""Curator-only independent targets. SI metres; no modeling-tool dependencies."""
import numpy as np

CASES = ['c01', 'c02', 'c03', 'c04', 'c05', 'c06']
LIMITS = {c:4000 for c in CASES}
TOL = {'c01':.004, 'c02':.004, 'c03':.003, 'c04':.003, 'c05':.003, 'c06':.003}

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
    def cross(a,b,c):
        u=b-a; w=c-a
        return u[0]*w[1]-u[1]*w[0]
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

def capped_rows(rows):
    """Closed boundary between homologous convex polygon rows."""
    b=Builder(); rows=np.asarray(rows,float); n=rows.shape[1]
    b.polygon(rows[0][::-1])
    for low,high in zip(rows,rows[1:]):
        for i in range(n):
            j=(i+1)%n; b.polygon([low[i],low[j],high[j],high[i]])
    b.polygon(rows[-1]); v,f=b.result()
    volume=np.einsum('ij,ij->i',v[f[:,0]],np.cross(v[f[:,1]],v[f[:,2]])).sum()/6
    return v,f if volume>0 else f[:,::-1]


def write_obj(path,vertices,faces):
    from pathlib import Path
    lines=['# Independent curator control; metres, Z up']
    lines += ['v '+' '.join(format(float(x),'.15g') for x in p) for p in vertices]
    lines += ['f '+' '.join(str(int(x)+1) for x in f) for f in faces]
    Path(path).write_text('\n'.join(lines)+'\n')

EXPECTED_EULER={c:(0 if c=='c03' else 2) for c in CASES}

def roof(chimney_top):
    b=Builder(); xs=[-.7,0.,.15,.4,.7]; ys=[-.5,.05,.3,.5]
    shape=(len(xs)-1,len(ys)-1)
    def height(i,j,x): return chimney_top if (i,j)==(2,1) else .55-.4*abs(x)
    for i,j in np.ndindex(shape):
        corners=[(xs[i],ys[j]),(xs[i+1],ys[j]),(xs[i+1],ys[j+1]),(xs[i],ys[j+1])]
        top=[(x,y,height(i,j,x)) for x,y in corners]
        b.polygon(top); b.polygon([(x,y,0.) for x,y in corners[::-1]])
        for k,(di,dj) in enumerate([(0,-1),(1,0),(0,1),(-1,0)]):
            ni,nj=i+di,j+dj; a,c=corners[k],corners[(k+1)%4]
            ha,hc=height(i,j,a[0]),height(i,j,c[0])
            if 0<=ni<shape[0] and 0<=nj<shape[1]:
                la,lc=height(ni,nj,a[0]),height(ni,nj,c[0])
            else: la=lc=0.
            if ha>la+1e-12 or hc>lc+1e-12:
                b.polygon([(a[0],a[1],la),(c[0],c[1],lc),(c[0],c[1],hc),(a[0],a[1],ha)])
    return b.result()

def link(bulge):
    b=Builder(); n=12
    # Four homologous oval rings bound a through-hole; local outer radius change.
    rings=[]
    for outer,z in [(False,0.),(True,0.),(True,.12),(False,.12)]:
        ring=[]
        for i in range(n):
            a=2*np.pi*i/n; rx,ry=(.55,.36) if outer else (.35,.19)
            if outer and i==0: rx=bulge
            x=rx*np.cos(a)
            ring.append((x,ry*np.sin(a),0. if z==0. else .12+.10*x))
        rings.append(ring)
    for k in range(4):
        low,high=rings[k],rings[(k+1)%4]
        for i in range(n):
            j=(i+1)%n; b.polygon([low[i],low[j],high[j],high[i]])
    return b.result()

def boulder(apex_x):
    b=Builder(); points=[(-.50,-.20),(-.20,-.42),(.25,-.38),(.48,-.10),(.42,.25),(.08,.43),(-.30,.35),(-.48,.10)]
    heights=[.20,.32,.24,.38,.29,.36,.23,.31]
    # Explicit triangulated top fan is geometry, not a tessellation preference.
    apex=(apex_x,-.04,.76)
    b.polygon([(x,y,0.) for x,y in points[::-1]])
    for i,(x,y) in enumerate(points):
        j=(i+1)%len(points); q=points[j]
        b.polygon([(x,y,0.),(*q,0.),(*q,heights[j]),(x,y,heights[i])])
        b.polygon([(x,y,heights[i]),(*q,heights[j]),apex])
    return b.result()

def target(case,stage):
    if stage not in ['initial','revised']: raise ValueError(stage)
    r=stage=='revised'
    if case=='c01':
        rings=[(.10,0.),(.10,.40),(.31,.44),(.47 if r else .40,.54),(.26,.72),(.07,.82)]
        return capped_rows([[(rad*np.cos(2*np.pi*i/12),rad*np.sin(2*np.pi*i/12),z) for i in range(12)] for rad,z in rings])
    if case=='c02': return roof(.98 if r else .82)
    if case=='c03': return link(.67 if r else .55)
    if case=='c04': return boulder(.15 if r else .03)
    if case=='c05':
        return cells([(-.36,-.30,0.,.36,.10,.22),(-.32,.10,0.,-.16,.48,.12),(-.08,.10,0.,.08,.74 if r else .60,.12),(.16,.10,0.,.32,.44,.12)])
    if case=='c06':
        p=[(0.,.50),(-.35,.35),(-.50,0.),(-.35,-.35),(0.,-.50),(.16,-.34),(-.10,-.25),(-.32 if r else -.22,0.),(-.10,.25),(.16,.34)]
        v,f=extrusion(p,-.08,0.)
        return np.column_stack([v[:,0],v[:,2],-v[:,1]]),f
    raise ValueError(case)
