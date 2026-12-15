#!/usr/bin/env python3
"""Curator-only tool-independent finite-sample geometric acceptance, SI metres."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import numpy as np
from targets import CASES, LIMITS, TOL, target

class Mesh:
    def __init__(self, vertices, faces):
        raw=np.asarray(vertices,dtype=float); f=np.asarray(faces,dtype=int)
        if raw.ndim!=2 or raw.shape[1]!=3 or not len(raw) or not np.isfinite(raw).all(): raise ValueError('invalid vertices')
        if f.ndim!=2 or f.shape[1]!=3 or not len(f): raise ValueError('triangulated faces required')
        if f.min()<0 or f.max()>=len(raw): raise ValueError('invalid vertex index')
        # Round only seam keys at 1e-10 metre; authored physical coordinates stay intact.
        _,first,inverse=np.unique(np.round(raw,10),axis=0,return_index=True,return_inverse=True)
        self.v=raw[first]; self.f=inverse[f]; self.t=self.v[self.f]
    @classmethod
    def read(cls,path):
        vertices=[]; faces=[]
        for line in Path(path).read_text().splitlines():
            p=line.split('#',1)[0].split()
            if not p: continue
            if p[0]=='v':
                if len(p)!=4: raise ValueError('only XYZ vertices allowed')
                vertices.append([float(q) for q in p[1:]])
            elif p[0]=='f':
                if len(p)!=4: raise ValueError('export must be triangulated')
                ids=[int(q.split('/')[0]) for q in p[1:]]
                if 0 in ids: raise ValueError('zero OBJ index')
                faces.append([q-1 if q>0 else len(vertices)+q for q in ids])
        return cls(vertices,faces)
    def topology(self):
        canonical=np.sort(self.f,axis=1)
        if len(np.unique(canonical,axis=0))!=len(self.f): raise ValueError('duplicate face')
        if len(np.unique(self.f))!=len(self.v): raise ValueError('unused/stray vertex')
        area=np.linalg.norm(np.cross(self.t[:,1]-self.t[:,0],self.t[:,2]-self.t[:,0]),axis=1)/2
        if np.any(area<1e-14): raise ValueError('zero-area triangle')
        edges=defaultdict(list)
        for i,f in enumerate(self.f):
            for a,b in zip(f,np.roll(f,-1)): edges[tuple(sorted((int(a),int(b))))].append((i,a<b))
        if any(len(v)!=2 for v in edges.values()): raise ValueError('closed two-manifold required')
        if any(v[0][1]==v[1][1] for v in edges.values()): raise ValueError('inconsistent winding')
        adj=[[] for _ in self.f]
        for pair in edges.values():
            a,b=pair[0][0],pair[1][0]; adj[a].append(b); adj[b].append(a)
        seen=set(); todo=[0]
        while todo:
            i=todo.pop()
            if i not in seen: seen.add(i); todo.extend(adj[i])
        if len(seen)!=len(self.f): raise ValueError('disconnected/nested surface')
        # Edge manifold alone does not detect pinched vertices: require one link cycle.
        links=defaultdict(list)
        for f in self.f:
            for i in range(3): links[int(f[i])].append((int(f[(i+1)%3]),int(f[(i+2)%3])))
        for pairs in links.values():
            graph=defaultdict(set)
            for a,b in pairs: graph[a].add(b); graph[b].add(a)
            if any(len(v)!=2 for v in graph.values()): raise ValueError('nonmanifold vertex link')
            seen_link=set(); stack=[next(iter(graph))]
            while stack:
                q=stack.pop()
                if q not in seen_link: seen_link.add(q); stack.extend(graph[q])
            if len(seen_link)!=len(graph): raise ValueError('pinched vertex')
        volume=np.einsum('ij,ij->i',self.t[:,0],np.cross(self.t[:,1],self.t[:,2])).sum()/6
        if volume<=0: raise ValueError('outward positive volume required')
        return {'vertices':len(self.v),'triangles':len(self.f),'euler':len(self.v)-len(edges)+len(self.f), 'volume_m3':float(volume),'surface_area_m2':float(area.sum())}
    def section(self,p,axis):
        other=[i for i in range(3) if i!=axis]
        a=self.t[:,0,other]; b=self.t[:,1,other]-a; c=self.t[:,2,other]-a
        q=np.asarray(p)[other]-a; det=b[:,0]*c[:,1]-b[:,1]*c[:,0]; good=abs(det)>1e-14
        u=np.zeros(len(det)); w=u.copy()
        u[good]=(q[good,0]*c[good,1]-q[good,1]*c[good,0])/det[good]
        w[good]=(b[good,0]*q[good,1]-b[good,1]*q[good,0])/det[good]
        good &= (u>=-1e-10)&(w>=-1e-10)&(u+w<=1+1e-10)
        s=self.t[:,0,axis]+u*(self.t[:,1,axis]-self.t[:,0,axis])+w*(self.t[:,2,axis]-self.t[:,0,axis])
        s=np.sort(s[good]); return s[np.r_[True,np.diff(s)>1e-9]] if len(s) else s

def surface_samples(mesh,seed):
    rng=np.random.default_rng(seed); ts=mesh.t
    out=[mesh.v,ts.mean(axis=1),(ts[:,0]+ts[:,1])/2,(ts[:,1]+ts[:,2])/2,(ts[:,2]+ts[:,0])/2]
    area=np.linalg.norm(np.cross(ts[:,1]-ts[:,0],ts[:,2]-ts[:,0]),axis=1)/2
    # 625 area-stratified probes per square metre, plus each face's vertices,
    # centre and edge midpoints. Small faces are always sampled.
    for t,a in zip(ts,area):
        n=max(1,int(np.ceil(a/.0016))); uv=rng.random((n,2)); fold=uv.sum(axis=1)>1; uv[fold]=1-uv[fold]
        out.append(t[0]+uv[:,:1]*(t[1]-t[0])+uv[:,1:]*(t[2]-t[0]))
    return np.concatenate(out)

def distances(points,mesh):
    # Exact point-to-triangle distance for each finite probe (plane or segment).
    a=mesh.t[:,0]; e=mesh.t[:,1]-a; f=mesh.t[:,2]-a
    ee=(e*e).sum(1); ff=(f*f).sum(1); ef=(e*f).sum(1); det=ee*ff-ef*ef
    n=np.cross(e,f); nn=(n*n).sum(1); result=[]
    for start in range(0,len(points),64):
        p=points[start:start+64,None,:]; q=p-a
        qe=(q*e).sum(2); qf=(q*f).sum(2)
        u=(qe*ff-qf*ef)/det; w=(qf*ee-qe*ef)/det
        d=np.full(u.shape,np.inf)
        interior=(u>=0)&(w>=0)&(u+w<=1)
        plane=(q*n).sum(2)**2/nn; d[interior]=plane[interior]
        for x,y in [(mesh.t[:,0],mesh.t[:,1]),(mesh.t[:,1],mesh.t[:,2]),(mesh.t[:,2],mesh.t[:,0])]:
            edge=y-x; delta=p-x
            t=np.clip((delta*edge).sum(2)/(edge*edge).sum(1),0,1)
            ds=((delta-t[:,:,None]*edge)**2).sum(2); d=np.minimum(d,ds)
        result.append(np.sqrt(np.maximum(d.min(1),0)))
    return np.concatenate(result)

def grade(case,stage,path):
    report={'case':case,'stage':stage,'passed':False,'native_gate':'not_evaluated','errors':[]}
    try:
        m=Mesh.read(path)
        if len(m.f)>LIMITS[case]: raise ValueError('triangle budget exceeded')
        actual=m.topology(); ref=Mesh(*target(case,stage)); expected=ref.topology(); tol=TOL[case]
        report['mesh']=actual; report['expected_euler']=expected['euler']; report['surface_tolerance_m']=tol
        if actual['euler']!=expected['euler']: raise ValueError('incorrect handle/opening topology')
        if max(abs(m.v.min(0)-ref.v.min(0)).max(),abs(m.v.max(0)-ref.v.max(0)).max())>tol: raise ValueError('incorrect world-frame bounds')
        # Both directions matter: reference-to-export detects omitted material/features,
        # export-to-reference detects extraneous surfaces, bevels and filled openings.
        forward=distances(surface_samples(m,48171),ref)
        reverse=distances(surface_samples(ref,39733),m)
        report['sampled_surface_max_m']={'export_to_target':float(forward.max()),'target_to_export':float(reverse.max())}
        report['surface_probe_counts']=[len(forward),len(reverse)]
        if max(forward.max(),reverse.max())>tol+1e-9: raise ValueError('surface distance exceeds physical tolerance')
        allowance=expected['surface_area_m2']*tol*1.3
        if abs(actual['volume_m3']-expected['volume_m3'])>allowance: raise ValueError('material volume differs from target')
        rng=np.random.default_rng(63119); points=rng.uniform(ref.v.min(0)-.04,ref.v.max(0)+.04,size=(700,3))
        clearance=distances(points,ref); count=0
        for i,p in enumerate(points):
            if clearance[i]<3*tol: continue
            axis=i%3; a=ref.section(p,axis); b=m.section(p,axis)
            if (np.count_nonzero(a<p[axis])%2)!=(np.count_nonzero(b<p[axis])%2): raise ValueError('unexpected material/cavity occupancy')
            count+=1
        report['occupancy_probes']=count; report['passed']=True
    except (ValueError,OSError,IndexError,OverflowError,UnicodeError) as e: report['errors'].append(str(e))
    return report

def main():
    p=argparse.ArgumentParser(); p.add_argument('--case',choices=CASES,required=True); p.add_argument('--stage',choices=['initial','revised'],required=True); p.add_argument('--input',type=Path,required=True); p.add_argument('--out',type=Path,required=True); a=p.parse_args()
    # Exclusive create protects retained reports; it also blocks overwrite on failure.
    a.out.parent.mkdir(parents=True,exist_ok=True)
    with a.out.open('x') as out:
        result=grade(a.case,a.stage,a.input); out.write(json.dumps(result,indent=2)+'\n')
    print(json.dumps({'case':a.case,'stage':a.stage,'passed':result['passed'],'report':str(a.out)}))
    raise SystemExit(0 if result['passed'] else 1)
if __name__=='__main__': main()
