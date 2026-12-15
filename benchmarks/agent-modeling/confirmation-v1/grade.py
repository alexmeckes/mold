#!/usr/bin/env python3
"""Private, tool-neutral confirmation grader. Do not give contestants this module.

Uses existing OBJ parsing/axis line intersections, analytic reference surfaces,
coordinate-welded topology and bidirectional physical surface distances. Reports
are external grading evidence only; native reopening is a separate process gate.
"""
import argparse
from collections import defaultdict
import importlib.util
import json
from pathlib import Path
import sys
import numpy as np
from targets import CASES, target

ROOT=Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location('enclosure_grader',ROOT/'enclosure'/'grader.py')
legacy=importlib.util.module_from_spec(spec); spec.loader.exec_module(legacy)
require=legacy.require


def topology(v,f,loops):
    require(len(v)>2 and len(f)>0,'empty mesh')
    edges=defaultdict(list)
    for i,t in enumerate(f):
        require(len(set(t))==3,'collapsed triangle')
        for a,b in zip(t,np.roll(t,-1)):
            edges[tuple(sorted((int(a),int(b))))].append((i,int(a),int(b)))
    adj=[set() for _ in f]; boundary=defaultdict(list)
    for (a,b),uses in edges.items():
        require(len(uses)<=2,'nonmanifold edge')
        if len(uses)==2:
            i,c,d=uses[0]; j,e,g=uses[1]
            require(c==g and d==e,'inconsistent winding')
            adj[i].add(j); adj[j].add(i)
        else: boundary[a].append(b); boundary[b].append(a)
    require(all(len(x)==2 for x in boundary.values()),'nonmanifold boundary')
    seen=set(); todo=[0]
    while todo:
        i=todo.pop()
        if i not in seen: seen.add(i); todo.extend(adj[i]-seen)
    require(len(seen)==len(f),'disconnected surface')
    require(len(np.unique(f))==len(v),'unused vertices')
    count=0; unseen=set(boundary)
    while unseen:
        count+=1; todo=[next(iter(unseen))]
        while todo:
            i=todo.pop()
            if i in unseen: unseen.remove(i); todo.extend(boundary[i])
    require(count==loops,f'expected {loops} boundary loops, got {count}')
    expected=0 if loops==0 and CURRENT_CASE in ('c01','c02') else 2-loops
    # Spool has an axial bore (genus one). Other closed cases have genus zero.
    require(len(v)-len(edges)+len(f)==expected,'incorrect surface Euler characteristic')
    t=v[f]; cross=np.cross(t[:,1]-t[:,0],t[:,2]-t[:,0]); areas=np.linalg.norm(cross,axis=1)/2
    require(np.all(areas>1e-14),'zero-area triangle')
    volume=np.einsum('ij,ij->i',t[:,0],cross).sum()/6
    if loops==0: require(volume>0,'inward or zero volume')
    return areas, float(volume), np.array(list(boundary),int)


def samples(v,f,areas,seed=6421):
    # Every vertex and centroid plus deterministic area-weighted interior probes.
    rng=np.random.default_rng(seed); ids=rng.choice(len(f),size=1000,p=areas/areas.sum())
    ab=rng.random((1000,2)); mask=ab.sum(1)>1; ab[mask]=1-ab[mask]
    t=v[f[ids]]; q=t[:,0]+ab[:,0,None]*(t[:,1]-t[:,0])+ab[:,1,None]*(t[:,2]-t[:,0])
    return np.vstack([v,v[f].mean(1),q])


def distances(points,v,f):
    """Exact point-to-triangle distance; arbitrary export tessellation is allowed."""
    tri=v[f]; a=tri[:,0]; b=tri[:,1]; c=tri[:,2]; ab=b-a; ac=c-a
    nn=np.cross(ab,ac); norm=np.einsum('ij,ij->i',nn,nn)
    aa=np.einsum('ij,ij->i',ab,ab); bb=np.einsum('ij,ij->i',ab,ac); cc=np.einsum('ij,ij->i',ac,ac)
    den=aa*cc-bb*bb; out=[]
    for start in range(0,len(points),24):
        p=points[start:start+24,None,:]; ap=p-a
        d1=np.einsum('pti,ti->pt',ap,ab); d2=np.einsum('pti,ti->pt',ap,ac)
        u=(cc*d1-bb*d2)/den; w=(aa*d2-bb*d1)/den
        plane=np.einsum('pti,ti->pt',ap,nn)**2/norm
        best=np.where((u>=0)&(w>=0)&(u+w<=1),plane,np.inf)
        for s,e in ((a,b),(b,c),(c,a)):
            d=e-s; k=np.clip(np.einsum('pti,ti->pt',p-s,d)/np.einsum('ti,ti->t',d,d),0,1)
            residual=p-s-k[:,:,None]*d
            best=np.minimum(best,np.einsum('pti,pti->pt',residual,residual))
        out.extend(np.sqrt(best.min(1)))
    return np.asarray(out)


def grade(case,stage,path):
    global CURRENT_CASE
    CURRENT_CASE=case
    family,components,loops,tol,cap=CASES[case]
    # Existing reader handles indices and finite values; its mm conversion is undone.
    m=legacy.Mesh.read(path); v=m.v/1000; f=m.f
    require(len(f)<=cap,f'triangle cap exceeded ({len(f)} > {cap})')
    areas,volume,boundary=topology(v,f,loops)
    cross=np.cross(v[f[:,1]]-v[f[:,0]],v[f[:,2]]-v[f[:,0]])
    if case=='c04': require(cross[:,2].sum()>0,'terrain faces downward')
    if case=='c05': require(volume>0,'hood faces inward')
    if case=='c06': require(cross[:,1].sum()>0,'cloth faces backward')
    rv,rf=target(case,stage); ra,rvol,rb=topology(rv,rf,loops)
    lo=v.min(0); hi=v.max(0)
    require(np.max(abs(np.r_[lo,hi]-np.r_[rv.min(0),rv.max(0)]))<=tol,'overall bounds differ')
    forward=distances(samples(v,f,areas),rv,rf)
    reverse=distances(samples(rv,rf,ra),v,f)
    require(forward.max()<=tol,f'extra/deviating surface: {forward.max():.6g} m')
    require(reverse.max()<=tol,f'missing/under-resolved surface: {reverse.max():.6g} m')
    if loops:
        # Boundaries must follow the reference boundary, not merely its surface.
        def segments(vertices,faces):
            e=defaultdict(int)
            for tri in faces:
                for a,b in zip(tri,np.roll(tri,-1)): e[tuple(sorted((int(a),int(b))))]+=1
            return np.array([vertices[list(k)] for k,n in e.items() if n==1])
        def edge_dist(p,s):
            a=s[:,0]; d=s[:,1]-a; out=[]
            for chunk in np.array_split(p,max(1,(len(p)+63)//64)):
                t=np.clip(np.einsum('pti,ti->pt',chunk[:,None]-a,d)/np.einsum('ti,ti->t',d,d),0,1)
                out.extend(np.sqrt(np.sum((chunk[:,None]-a-t[:,:,None]*d)**2,axis=2).min(1)))
            return max(out)
        e=segments(v,f); re=segments(rv,rf)
        require(edge_dist(np.vstack([e[:,0],e.mean(1)]),re)<=tol,'boundary deviates')
        require(edge_dist(np.vstack([re[:,0],re.mean(1)]),e)<=tol,'boundary incomplete')
    else:
        require(abs(volume-rvol)<=max(.03*rvol,1e-8),'volume differs by more than 3 percent')
        # Fixed occupancy probes catch hidden doubled/nested material and cavities.
        rng=np.random.default_rng(19721)
        p=rng.uniform(rv.min(0),rv.max(0),(140,3))
        safe=distances(p,rv,rf)>2*tol
        mm=legacy.Mesh(v*1000,f); rr=legacy.Mesh(rv*1000,rf)
        for q in p[safe]:
            lhs=np.count_nonzero(mm.section(q*1000,2)<q[2]*1000)%2
            rhs=np.count_nonzero(rr.section(q*1000,2)<q[2]*1000)%2
            require(lhs==rhs,'occupancy mismatch')
    return {'passed':True,'case':case,'stage':stage,'family':family,'triangles':len(f),'surface_tolerance_m':tol,'max_candidate_to_reference_m':float(forward.max()),'max_reference_to_candidate_m':float(reverse.max()),'volume_m3':volume if not loops else None,'native_gate':'separate fresh-process reopen/revision evidence required'}


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__); p.add_argument('--case',choices=CASES,required=True); p.add_argument('--stage',choices=['initial','revised'],required=True); p.add_argument('--input',type=Path,required=True); p.add_argument('--out',type=Path)
    args=p.parse_args()
    try: result=grade(args.case,args.stage,args.input)
    except (ValueError,OSError,IndexError,KeyError,OverflowError,FloatingPointError) as e: result={'passed':False,'case':args.case,'stage':args.stage,'error':str(e)}
    raw=json.dumps(result,indent=2)+'\n'
    if args.out:
        require(not args.out.exists(),'refusing to overwrite retained report'); args.out.parent.mkdir(parents=True,exist_ok=True); args.out.write_text(raw)
    print(raw,end=''); sys.exit(0 if result['passed'] else 1)
