#!/usr/bin/env python3
"""Independent geometric grader. OBJ metres are converted to mm; no kernel required."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import numpy as np

TOL = .250001

class Mesh:
    def __init__(self, vertices, faces):
        raw = np.asarray(vertices, dtype=float)
        if raw.ndim != 2 or raw.shape[1] != 3 or not np.isfinite(raw).all():
            raise ValueError('invalid/non-finite vertices')
        # Weld exact export seams (1 picometre tolerance in mm), not geometric gaps.
        keys = np.round(raw, 9)
        _, first, inverse = np.unique(keys, axis=0, return_index=True, return_inverse=True)
        self.v = raw[first]
        self.f = inverse[np.asarray(faces, dtype=int)]
        if self.f.ndim != 2 or self.f.shape[1] != 3 or not len(self.f):
            raise ValueError('no triangular faces')
        self.t = self.v[self.f]

    @classmethod
    def read(cls, path):
        v, f = [], []
        for line in Path(path).read_text().splitlines():
            p = line.split('#', 1)[0].split()
            if not p: continue
            if p[0] == 'v':
                if len(p) != 4: raise ValueError('vertices must be XYZ')
                v.append([float(x)*1000 for x in p[1:]])
            elif p[0] == 'f':
                if len(p) != 4: raise ValueError('export must be triangulated')
                ids = [int(x.split('/')[0]) for x in p[1:]]
                ids = [x-1 if x > 0 else len(v)+x for x in ids]
                if any(x < 0 or x >= len(v) for x in ids): raise ValueError('invalid OBJ index')
                f.append(ids)
        return cls(v, f)

    def topology(self):
        edges = defaultdict(list)
        for i, face in enumerate(self.f):
            for a,b in zip(face, np.roll(face,-1)):
                edges[tuple(sorted((int(a),int(b))))].append((i, int(a)<int(b)))
        if any(len(x)!=2 or x[0][1]==x[1][1] for x in edges.values()):
            raise ValueError('not a watertight consistently wound manifold')
        adj = [[] for _ in self.f]
        for pair in edges.values():
            a,b = pair[0][0],pair[1][0]; adj[a].append(b); adj[b].append(a)
        seen, todo = set(), [0]
        while todo:
            i=todo.pop()
            if i not in seen: seen.add(i); todo.extend(adj[i])
        if len(seen)!=len(self.f): raise ValueError('multiple disconnected/nested surfaces')
        cross=np.cross(self.t[:,1]-self.t[:,0], self.t[:,2]-self.t[:,0])
        if np.any(np.linalg.norm(cross,axis=1)<1e-12): raise ValueError('degenerate triangle')
        vol=np.einsum('ij,ij->i',self.t[:,0],np.cross(self.t[:,1],self.t[:,2])).sum()/6
        if vol<=0: raise ValueError('nonpositive/outward volume')
        return float(vol)

    def section(self, point, axis=2):
        """Coordinates of all surface crossings on an infinite axis-aligned line."""
        other=[i for i in range(3) if i!=axis]
        a=self.t[:,0,other]; b=self.t[:,1,other]-a; c=self.t[:,2,other]-a
        q=np.asarray(point)[other]-a
        det=b[:,0]*c[:,1]-b[:,1]*c[:,0]
        good=np.abs(det)>1e-12
        u=np.zeros(len(det)); w=u.copy()
        u[good]=(q[good,0]*c[good,1]-q[good,1]*c[good,0])/det[good]
        w[good]=(b[good,0]*q[good,1]-b[good,1]*q[good,0])/det[good]
        good &= (u>=-1e-9)&(w>=-1e-9)&(u+w<=1+1e-9)
        z=self.t[:,0,axis]+u*(self.t[:,1,axis]-self.t[:,0,axis])+w*(self.t[:,2,axis]-self.t[:,0,axis])
        z=np.sort(z[good])
        return z[np.r_[True,np.diff(z)>1e-6]] if len(z) else z

    def cap_loops(self, z):
        mask=np.all(np.abs(self.t[:,:,2]-z)<1e-5,axis=1)
        counts=defaultdict(int)
        for face in self.f[mask]:
            for a,b in zip(face,np.roll(face,-1)): counts[tuple(sorted((int(a),int(b))))]+=1
        adj=defaultdict(list)
        for (a,b),n in counts.items():
            if n==1: adj[a].append(b); adj[b].append(a)
        if not adj or any(len(x)!=2 for x in adj.values()): raise ValueError('invalid planar cap boundaries')
        loops=[]; unseen=set(adj)
        while unseen:
            start=next(iter(unseen)); cur=start; prev=None; loop=[]
            while True:
                loop.append(cur); unseen.discard(cur)
                nxt=next(x for x in adj[cur] if x!=prev)
                prev,cur=cur,nxt
                if cur==start: break
                if cur in loop: raise ValueError('invalid cap loop')
            loops.append(self.v[loop,:2])
        return loops

def require(cond, message):
    if not cond: raise ValueError(message)

def section_check(mesh, point, expected, axis=2, tolerance=TOL):
    got=mesh.section(point,axis)
    require(len(got)==len(expected) and np.all(np.abs(got-np.asarray(expected))<=tolerance),
            f'section axis {axis} at {point}: {got.tolist()} != {expected}')
    for i in range(0,len(got),2):
        require(abs((got[i+1]-got[i])-(expected[i+1]-expected[i]))<=TOL,'incorrect material thickness')

def circle_check(poly, center):
    p=poly-np.asarray(center)
    # Remove collinear edge splits: these do not count as circular sides.
    keep=[]
    for i in range(len(p)):
        a=p[i]-p[i-1]; b=p[(i+1)%len(p)]-p[i]
        if abs(a[0]*b[1]-a[1]*b[0])>1e-7*np.linalg.norm(a)*np.linalg.norm(b): keep.append(i)
    p=p[keep]
    require(len(p)>=16,'hole has fewer than 16 sides')
    lo=p.min(axis=0); hi=p.max(axis=0)
    require(np.all(np.abs((lo+hi)/2)<=TOL),'hole center shifted')
    require(np.all(np.abs(hi-lo-4)<=TOL),'hole diameter incorrect')
    # Radius is checked relative to measured center to permit independent center tolerance.
    r=np.linalg.norm(p-(lo+hi)/2,axis=1)
    require(np.all(np.abs(r-2)<=TOL/2),'hole is not circular')
    # No angular regularity requirement: count actual non-collinear sides.
    mid=(p+np.roll(p,-1,axis=0))/2
    require(np.all(np.linalg.norm(mid-(lo+hi)/2,axis=1)>=2-TOL), 'hole chords deviate excessively from circle')

def rectangle_check(poly, bounds):
    lo=poly.min(axis=0); hi=poly.max(axis=0); target=np.asarray(bounds)
    require(np.all(np.abs((lo+hi)/2-(target[:2]+target[2:])/2)<=TOL),'rectangle center incorrect')
    require(np.all(np.abs(hi-lo-(target[2:]-target[:2]))<=TOL),'rectangle dimensions incorrect')
    d=np.minimum.reduce([abs(poly[:,0]-lo[0]),abs(poly[:,0]-hi[0]),abs(poly[:,1]-lo[1]),abs(poly[:,1]-hi[1])])
    require(np.all(d<1e-5),'rectangle boundary not straight/square')
    for corner in ([lo[0],lo[1]],[lo[0],hi[1]],[hi[0],lo[1]],[hi[0],hi[1]]):
        require(np.min(np.linalg.norm(poly-corner,axis=1))<1e-5,'rectangle corner missing')

def grade_part(mesh, part, width):
    vol=mesh.topology(); h=width/2
    lo=mesh.v.min(axis=0); hi=mesh.v.max(axis=0)
    z0,z1=(0,30) if part=='body' else (30,32)
    require(np.all(np.abs(np.r_[lo,hi]-[-h,-32,z0,h,32,z1])<=TOL),'incorrect overall bounds')
    require(np.all(np.abs(hi-lo-[width,64,z1-z0])<=TOL),'incorrect overall dimensions')
    holes=[(x,y) for x in (-34,34) for y in (-19,19)]
    if part=='body':
        for z in (lo[2],2):
            # At the inside floor use actual horizontal cap elevation.
            if z==2:
                flat=mesh.t[np.ptp(mesh.t[:,:,2],axis=1)<1e-6,0,2]
                candidates=flat[np.abs(flat-2)<=TOL]; require(len(candidates)>0,'missing interior floor'); z=float(np.median(candidates))
            loops=mesh.cap_loops(z)
            require(len(loops)==5,'floor must have exactly four open holes')
            outer=max(loops,key=lambda p:np.prod(np.ptp(p,axis=0)))
            rectangle_check(outer,[-h,-32,h,32] if abs(z)<.5 else [-h+2,-30,h-2,30])
            inner=[p for p in loops if p is not outer]
            for c in holes:
                p=min(inner,key=lambda p:np.linalg.norm((p.min(0)+p.max(0))/2-c)); circle_check(p,c); inner=[q for q in inner if q is not p]
        for x,y in holes:
            for dx,dy in [(0,0),(.8,0),(-.8,.6),(0,-.9)]: section_check(mesh,[x+dx,y+dy,0],[])
            for a in np.linspace(0,2*np.pi,12,endpoint=False): section_check(mesh,[x+2.6*np.cos(a),y+2.6*np.sin(a),0],[0,2])
        for x,y in [(0,0),(-20,10),(22,-8),(-h+3,26),(h-3,-26)]: section_check(mesh,[x,y,0],[0,2])
        for z in [5.173,15.317,28.419]:
            for y in [-27.13,-9.71,11.37,27.21]: section_check(mesh,[0,y,z],[-h,-h+2,h-2,h],0,tolerance=2*TOL)
            for x in [-h+5.19,-11.13,13.17,h-5.23]: section_check(mesh,[x,0,z],[-32,-30,30,32],1,tolerance=2*TOL)
        expected=width*64*30-(width-4)*60*28-4*np.pi*4*2
    else:
        for z in (lo[2],hi[2]):
            loops=mesh.cap_loops(z); require(len(loops)==4,'lid must have three open slots')
            outer=max(loops,key=lambda p:np.prod(np.ptp(p,axis=0))); rectangle_check(outer,[-h,-32,h,32]); inner=[p for p in loops if p is not outer]
            for x in [-12,0,12]:
                p=min(inner,key=lambda p:np.linalg.norm((p.min(0)+p.max(0))/2-[x,0])); rectangle_check(p,[x-2,-11,x+2,11]); inner=[q for q in inner if q is not p]
                for dx,dy in [(0,0),(-1.3,8.7),(1.3,-8.7)]: section_check(mesh,[x+dx,dy,0],[])
        for x,y in [(-h+1,0),(h-1,0),(0,15),(6,0),(-6,0)]: section_check(mesh,[x,y,0],[30,32])
        expected=(width*64-3*4*22)*2
    # Global occupancy probes catch hidden material and cavities away from named sections.
    rng=np.random.default_rng(28491)
    for p in rng.uniform([-h,-32,z0],[h,32,z1],size=(800,3)):
        x,y,z=p
        if part=='body':
            distances=[h-abs(x),32-abs(y),z,30-z,abs(z-2),abs(abs(x)-(h-2)),abs(abs(y)-30)]
            distances += [abs(np.hypot(x-a,y-b)-2) for a,b in holes]
            inside=(z<2 or abs(x)>h-2 or abs(y)>30) and not (z<2 and any(np.hypot(x-a,y-b)<2 for a,b in holes))
        else:
            distances=[h-abs(x),32-abs(y),z-30,32-z,abs(abs(y)-11)]+[abs(abs(x-a)-2) for a in [-12,0,12]]
            inside=not any(abs(x-a)<2 and abs(y)<11 for a in [-12,0,12])
        if min(distances)<.55: continue
        crossings=mesh.section(p,2)
        actual=np.count_nonzero(crossings<z)%2==1
        require(actual==inside,'unexpected material/cavity in occupancy probe')
    # Derived conservative allowance for independent .25mm dimension variations.
    allowance=(2*(width*64+width*30+64*30) if part=='body' else 2*width*64)*TOL
    require(abs(vol-expected)<=allowance,'volume inconsistent with required solid')
    return {'triangles':len(mesh.f),'volume_mm3':vol,'bounds_mm':[lo.tolist(),hi.tolist()]}

def grade(directory, stage):
    result={'stage':stage,'passed':False,'parts':{},'errors':[]}
    total=0
    for part in ('body','lid'):
        try:
            m=Mesh.read(Path(directory)/(part+'.obj')); total+=len(m.f)
            result['parts'][part]=grade_part(m,part,100 if stage=='initial' else 120)
        except (ValueError,OSError,IndexError,OverflowError) as e:
            result['errors'].append(f'{part}: {e}')
    if total>3000: result['errors'].append(f'triangle budget exceeded: {total}')
    result['total_triangles']=total
    result['passed']=not result['errors']
    return result

if __name__=='__main__':
    parser=argparse.ArgumentParser(); parser.add_argument('--stage',choices=['initial','revised'],required=True); parser.add_argument('--input',type=Path,required=True); parser.add_argument('--out',type=Path,required=True)
    a=parser.parse_args(); result=grade(a.input,a.stage); a.out.parent.mkdir(parents=True,exist_ok=True); a.out.write_text(json.dumps(result,indent=2)+'\n'); print(json.dumps(result)); raise SystemExit(0 if result['passed'] else 1)
