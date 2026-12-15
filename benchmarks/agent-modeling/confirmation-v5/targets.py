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

def orient_polygon(builder, points, outward):
    ps=np.asarray(points,float)
    n=np.cross(ps[1]-ps[0],ps[2]-ps[0])
    if np.dot(n,outward)<0: ps=ps[::-1]
    builder.polygon(ps)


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


def relief(xs,ys,fx,gy):
    """A closed slab; additive piecewise linear graph has planar grid cells."""
    b=Builder()
    top=lambda i,j:(xs[i],ys[j],.08+fx[i]+gy[j])
    bottom=lambda i,j:(xs[i],ys[j],0.)
    for i in range(len(xs)-1):
        for j in range(len(ys)-1):
            b.polygon([top(i,j),top(i+1,j),top(i+1,j+1),top(i,j+1)])
            b.polygon([bottom(i,j+1),bottom(i+1,j+1),bottom(i+1,j),bottom(i,j)])
    for i in range(len(xs)-1):
        b.polygon([bottom(i,0),bottom(i+1,0),top(i+1,0),top(i,0)])
        j=len(ys)-1
        b.polygon([bottom(i+1,j),bottom(i,j),top(i,j),top(i+1,j)])
    for j in range(len(ys)-1):
        b.polygon([bottom(0,j+1),bottom(0,j),top(0,j),top(0,j+1)])
        i=len(xs)-1
        b.polygon([bottom(i,j),bottom(i,j+1),top(i,j+1),top(i,j)])
    return b.result()


def bevel_block(top):
    """Planar main faces, twelve bevel strips and eight corner triangles."""
    from itertools import product
    a=.34; b=.26; out=Builder()
    for axis in range(3):
        others=[k for k in range(3) if k!=axis]
        for sign in [-1,1]:
            ps=[]
            for u,w in [(-1,-1),(1,-1),(1,1),(-1,1)]:
                p=np.zeros(3); p[axis]=a*sign; p[others]=[b*u,b*w]
                if axis==2 and sign==1: p[2]=top
                ps.append(p)
            normal=np.zeros(3); normal[axis]=sign; orient_polygon(out,ps,normal)
    def vert(signs,axis):
        p=np.array(signs,dtype=float)*b; p[axis]=signs[axis]*a
        if axis==2 and signs[2]==1: p[2]=top
        return p
    for axis in range(3):
        others=[k for k in range(3) if k!=axis]
        for s1,s2 in product([-1,1],repeat=2):
            ps=[]
            for end,which in [(-1,others[0]),(1,others[0]),(1,others[1]),(-1,others[1])]:
                signs=[0,0,0]; signs[axis]=end; signs[others[0]]=s1; signs[others[1]]=s2
                ps.append(vert(signs,which))
            normal=np.zeros(3); normal[others]=[s1,s2]; orient_polygon(out,ps,normal)
    for signs in product([-1,1],repeat=3):
        orient_polygon(out,[vert(signs,axis) for axis in range(3)],np.array(signs))
    return out.result()


def target(case, stage):
    if stage not in ['initial','revised']: raise ValueError(stage)
    r=stage=='revised'
    if case=='c01':
        # A four-station vehicle hull, independent lower/upper tapers along Y.
        sections=[(-.80,-.24,.24,.14,.36),(-.30,-.42,.42,.04,.52),(.35,-.34,.34,.08,.46),(.75,-.16,.16,.18,.30)]
        if r: sections[1]=(-.30,-.50,.42,.04,.52)
        rows=[[(xl,y,zl),(xr,y,zl),(xr,y,zh),(xl,y,zh)] for y,xl,xr,zl,zh in sections]
        return capped_rows(rows)
    if case=='c02':
        # An irregular bent low-poly trunk with horizontal octagonal sections.
        stations=[(0.,0.,0.,.21),(.08,-.02,.35,.19),(.20,.03,.70,.16),(.10,.10,1.05,.13),(-.04,.13,1.35,.09)]
        if r: stations[3]=(.10,.22,1.05,.13)
        rows=[[(cx+rad*np.cos(2*np.pi*i/8),cy+rad*np.sin(2*np.pi*i/8),z) for i in range(8)] for cx,cy,z,rad in stations]
        return capped_rows(rows)
    if case=='c03':
        return relief([-.60,-.30,0.,.30,.60],[-.40,-.20,.10,.40],[0.,.06,.09,.04,0.],[0.,.02,.13 if r else .07,0.])
    if case=='c04':
        # A single flat XY token; extrusion helper's XZ maps to XY and Y to -Z.
        notch=-.10 if r else .04
        profile=[(-.24,-.55),(.18,-.55),(.02,-.08),(.35,-.08),(-.12,.57),(-.03,.16),(-.34,.16),(-.12,notch)]
        v,f=extrusion(profile,-.06,0.)
        return np.column_stack([v[:,0],v[:,2],-v[:,1]]),f
    if case=='c05':
        return bevel_block(.46 if r else .34)
    if case=='c06':
        # A connected docking cradle with just one upper rail notch.
        boxes=[(-.60,-.40,0.,.60,.40,.10),(-.60,-.40,.10,-.48,.40,.50),(.48,-.40,.10,.60,.40,.50),(-.48,.28,.10,.48,.40,.50)]
        cuts=[(.47,-.12,.17 if r else .28,.61,.12,.51)]
        return cells(boxes,cuts)
    raise ValueError(case)


def write_obj(path,vertices,faces):
    from pathlib import Path
    lines=['# Independent curator control; metres, Z up']
    lines += ['v '+' '.join(format(float(x),'.15g') for x in p) for p in vertices]
    lines += ['f '+' '.join(str(int(x)+1) for x in f) for f in faces]
    Path(path).write_text('\n'.join(lines)+'\n')
