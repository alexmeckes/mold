"""Private independent physical targets; Python/numpy only, never native tool output."""
import numpy as np

CASES=['c01','c02','c03','c04','c05','c06']
LIMITS={c:4000 for c in CASES}
TOL={c:.003 for c in CASES}
TOL['c05']=.004
EXPECTED_EULER={'c01':-4,'c02':2,'c03':2,'c04':-6,'c05':0,'c06':2}

class Builder:
    def __init__(self): self.v=[]; self.f=[]; self.ids={}
    def vertex(self,p):
        p=tuple(float(x) for x in p)
        if p not in self.ids: self.ids[p]=len(self.v); self.v.append(p)
        return self.ids[p]
    def polygon(self,ps):
        ids=[self.vertex(p) for p in ps]
        for i in range(1,len(ids)-1): self.f.append((ids[0],ids[i],ids[i+1]))
    def result(self): return np.asarray(self.v),np.asarray(self.f,dtype=int)

def write_obj(path,vertices,faces):
    from pathlib import Path
    lines=['# Independently authored curator polyhedral target; SI metres, Z up']
    lines+=['v '+' '.join(format(float(x),'.15g') for x in p) for p in vertices]
    lines+=['f '+' '.join(str(int(i)+1) for i in f) for f in faces]
    Path(path).write_text('\n'.join(lines)+'\n')

def cells(boxes,cuts=()):
    """Independent exact exposed-cell boundary, used only by terrain stock and controls."""
    coords=[sorted({q[k] for b in list(boxes)+list(cuts) for q in (b[:3],b[3:])}) for k in range(3)]
    shape=tuple(len(q)-1 for q in coords); mask=np.zeros(shape,dtype=bool)
    for ijk in np.ndindex(shape):
        p=[(coords[k][i]+coords[k][i+1])/2 for k,i in enumerate(ijk)]
        contains=lambda b: all(b[k]<p[k]<b[k+3] for k in range(3))
        mask[ijk]=any(contains(b) for b in boxes) and not any(contains(b) for b in cuts)
    b=Builder()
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
                if np.cross(np.array(ps[1])-ps[0],np.array(ps[2])-ps[0])[axis]*side<0: ps.reverse()
                b.polygon(ps)
    return b.result()

def triangulate_planar(poly):
    """Preserve valid convex fans; ear-clip only a concave cell's invalid fan."""
    p=np.asarray(poly); n=len(p)
    def cross(a,b,c):
        u=b-a; v=c-a; return u[0]*v[1]-u[1]*v[0]
    fan=[(0,i,i+1) for i in range(1,n-1)]
    if all(cross(p[a],p[b],p[c])>1e-12 for a,b,c in fan): return fan
    ids=list(range(n)); out=[]
    while len(ids)>3:
        for j in range(len(ids)):
            a,b,c=[ids[k%len(ids)] for k in [j-1,j,j+1]]
            if cross(p[a],p[b],p[c])<=1e-12: continue
            def inside(q): return min(cross(p[a],p[b],q),cross(p[b],p[c],q),cross(p[c],p[a],q))>=-1e-12
            if any(inside(p[k]) for k in ids if k not in (a,b,c)): continue
            out.append((a,b,c)); ids.pop(j); break
        else: raise ValueError('invalid planar target cell')
    out.append(tuple(ids)); return out

def planar_solid(polygons,z0,z1):
    """Thicken a planar cell complex; shared seams are not material-boundary walls."""
    b=Builder(); edges={}
    for p in polygons:
        p=[tuple(float(x) for x in q) for q in p]
        for order,z in [(p,z1),(p[::-1],z0)]:
            # Project the lower winding back to CCW while retaining its old valid fan.
            projected=order if z==z1 else [(-q[0],q[1]) for q in order]
            for tri in triangulate_planar(projected): b.polygon([(*order[k],z) for k in tri])
        for a,c in zip(p,p[1:]+p[:1]):
            key=tuple(sorted((a,c)))
            if key in edges: edges[key]=None
            else: edges[key]=(a,c)
    for edge in edges.values():
        if edge is None: continue
        a,c=edge; b.polygon([(*a,z0),(*c,z0),(*c,z1),(*a,z1)])
    return b.result()

def handwheel(revised):
    rings=[]
    for radius in [.12,.32,.42]:
        ring=[]
        for i in range(12):
            angle=np.deg2rad(45 if revised and i==1 and radius<.42 else 30*i)
            ring.append((radius*np.cos(angle),radius*np.sin(angle)))
        rings.append(ring)
    ps=[rings[0]]
    for k in [0,1]:
        for i in range(12):
            if k==0 and i not in [0,4,8]: continue
            j=(i+1)%12; ps.append([rings[k][i],rings[k+1][i],rings[k+1][j],rings[k][j]])
    return planar_solid(ps,0.,.08)

def auger(revised):
    b=Builder(); rows=[]
    for j in range(5):
        angle=np.deg2rad(62 if revised and j==2 else 22.5*j)
        c,s=np.cos(angle),np.sin(angle)
        rows.append(np.array([(c*x-s*y,s*x+c*y,.2*j) for x,y in [(-.24,-.10),(.24,-.10),(.24,.10),(-.24,.10)]]))
    b.polygon(rows[0][::-1]); b.polygon(rows[-1])
    # These diagonals define genuinely noncoplanar physical panels, not a grading demand on tessellation.
    for low,high in zip(rows,rows[1:]):
        for i in range(4):
            j=(i+1)%4
            b.polygon([low[i],low[j],high[j]]); b.polygon([low[i],high[j],high[i]])
    return b.result()

def coffer(revised):
    b=Builder(); all_top=[]
    floors=[.05,.07,.085 if revised else .04,.06]
    for k,(cx,cy) in enumerate([(-.3,-.3),(.3,-.3),(.3,.3),(-.3,.3)]):
        outer=[(cx+dx*.30,cy+dy*.30,.12) for dx,dy in [(-1,-1),(1,-1),(1,1),(-1,1)]]
        mouth=[(cx+dx*.19,cy+dy*.19,.12) for dx,dy in [(-1,-1),(1,-1),(1,1),(-1,1)]]
        floor=[(cx+dx*.11,cy+dy*.11,floors[k]) for dx,dy in [(-1,-1),(1,-1),(1,1),(-1,1)]]
        for i in range(4):
            j=(i+1)%4
            b.polygon([outer[i],outer[j],mouth[j],mouth[i]])
            b.polygon([mouth[i],mouth[j],floor[j],floor[i]])
        b.polygon(floor)
        all_top.append(outer)
    # Shared quadrant boundaries have full matching edges; exterior and underside retain those seams.
    for i in range(2):
        for j in range(2):
            x0,x1=[-.6,0.,.6][i:i+2]; y0,y1=[-.6,0.,.6][j:j+2]
            p=[(x0,y0),(x1,y0),(x1,y1),(x0,y1)]
            b.polygon([(*q,0.) for q in p[::-1]])
            for a,c in zip(p,p[1:]+p[:1]):
                if a[0]==c[0] and abs(a[0])==.6 or a[1]==c[1] and abs(a[1])==.6:
                    b.polygon([(*a,0.),(*c,0.),(*c,.12),(*a,.12)])
    return b.result()

def bridge(revised):
    outer=[(-.8,0.),(.8,0.),(.8,1.),(-.8,1.)]; o=(0.,.5)
    # CCW triangles partition the full rectangle; one triangular void is inside each sector.
    holes=[[(0.,.38),(-.52,.12),(.52,.12)],[(.18,.5),(.68,.22),(.68,.78)],
           [(0.,.70 if revised else .62),(.52,.88),(-.52,.88)],[(-.18,.5),(-.68,.78),(-.68,.22)]]
    ps=[]
    for k in range(4):
        q=[o,outer[k],outer[(k+1)%4]]; h=holes[k]
        for i in range(3):
            j=(i+1)%3; ps.append([q[i],q[j],h[j],h[i]])
    # Build in XY first, then rigidly rotate into XZ with depth in Y.
    v,f=planar_solid(ps,-.06,.06)
    return np.column_stack([v[:,0],-v[:,2],v[:,1]]),f

TERRAIN_X=[-.8,0.,.8]
TERRAIN_Y=[-.6,0.,.6]
TERRAIN_H=np.array([[.50,.72,.60],[.68,.92,.74],[.56,.66,.48]])

def terrain_triangles():
    out=[]
    for i in range(2):
        for j in range(2):
            p=[(TERRAIN_X[a],TERRAIN_Y[b],TERRAIN_H[a,b]) for a,b in [(i,j),(i+1,j),(i+1,j+1),(i,j+1)]]
            out.extend([np.array([p[0],p[1],p[2]]),np.array([p[0],p[2],p[3]])])
    return out

def clip_x(poly,value,keep_greater):
    out=[]
    for a,b in zip(poly,list(poly[1:])+[poly[0]]):
        ina=a[0]>=value-1e-12 if keep_greater else a[0]<=value+1e-12
        inb=b[0]>=value-1e-12 if keep_greater else b[0]<=value+1e-12
        if ina: out.append(a)
        if ina!=inb:
            t=(value-a[0])/(b[0]-a[0]); p=a+t*(b-a); p[0]=value; out.append(p)
    clean=[]
    for p in out:
        if not clean or np.linalg.norm(p-clean[-1])>1e-12: clean.append(p)
    if len(clean)>1 and np.linalg.norm(clean[0]-clean[-1])<1e-12: clean.pop()
    return clean

def terrain(revised):
    left=-.26 if revised else -.16; xs=[-.8,left,0.,.16,.8]
    boxes=[(-.8,-.6,0.,0.,0.,.4),(0.,-.6,0.,.8,0.,.4),(-.8,0.,0.,0.,.6,.4),(0.,0.,0.,.8,.6,.4)]
    v,f=cells(boxes,[(left,-.6,.16,.16,.6,.30)])
    b=Builder()
    for tri in v[f]:
        if not np.all(tri[:,2]==.4): b.polygon(tri)
    top_polys=[]
    for tri in terrain_triangles():
        for lo,hi in zip(xs,xs[1:]):
            p=clip_x(list(tri),lo,True)
            if len(p)<3: continue
            p=clip_x(p,hi,False)
            if len(p)<3: continue
            # Reject clipping remnants whose projected area vanishes.
            area=sum(p[i][0]*p[(i+1)%len(p)][1]-p[i][1]*p[(i+1)%len(p)][0] for i in range(len(p)))/2
            if area>1e-12: top_polys.append(p); b.polygon(p)
    # Perimeter edges of these clipped graph faces match the lower stock grid exactly.
    for p in top_polys:
        for a,c in zip(p,p[1:]+p[:1]):
            if abs(a[0]-c[0])<1e-12 and abs(abs(a[0])-.8)<1e-12 or abs(a[1]-c[1])<1e-12 and abs(abs(a[1])-.6)<1e-12:
                b.polygon([(a[0],a[1],.4),(c[0],c[1],.4),c,a])
    return b.result()

def refine_four(v,f):
    b=Builder()
    for a,c,d in v[f]:
        ac=(a+c)/2; cd=(c+d)/2; da=(d+a)/2
        for p in [[a,ac,da],[ac,c,cd],[da,cd,d],[ac,cd,da]]: b.polygon(p)
    return b.result()

def caltrop(revised):
    centre=np.array([[-.18,-.18,.18],[.18,.18,.18],[.18,-.18,-.18],[-.18,.18,-.18]])
    b=Builder()
    for missing in range(4):
        face=[centre[i] for i in range(4) if i!=missing]
        if np.dot(np.cross(face[1]-face[0],face[2]-face[0]),np.mean(face,0))<0: face.reverse()
        centroid=np.mean(face,0); normal=centroid/np.linalg.norm(centroid)
        height=.30 if revised and missing==0 else .46
        tip=centroid+height*normal
        for i in range(3): b.polygon([face[i],face[(i+1)%3],tip])
    return refine_four(*b.result())

def target(case,stage):
    if stage not in ['initial','revised']: raise ValueError(stage)
    r=stage=='revised'
    return {'c01':handwheel,'c02':auger,'c03':coffer,'c04':bridge,'c05':terrain,'c06':caltrop}[case](r)
