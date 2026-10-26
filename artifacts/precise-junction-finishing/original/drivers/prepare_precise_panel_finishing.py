#!/usr/bin/env python3
"""Author a bounded transition fairing attempt from frozen panel coordinates.

The complete 2890-sample gate remains independent; this is an attempt, not a
passing fixture. Sample correspondence retains an original face-center point.
"""
import argparse
import math
from collections import defaultdict
from pathlib import Path
from check import ROOT, fresh_output, save
from verify_full_profile_junctions import read


def bounds_target(low,high,count):
    return dict(source=dict(kind='query',query=dict(kind='face_bounds',min=low,max=high,mode='contained')),
                entity_kind='face',min_count=count,max_count=count)


def blending_params(mesh, patch):
    polygons=[f['vertices'] for f in patch]
    uses=defaultdict(list)
    for q in polygons:
        for a,b in zip(q,q[1:]+q[:1]): uses[tuple(sorted((a,b)))].append((a,b))
    nxt={v[0][0]:v[0][1] for v in uses.values() if len(v)==1}
    boundary=[min(nxt)]
    while nxt[boundary[-1]]!=boundary[0]: boundary.append(nxt[boundary[-1]])
    rim=set(boundary)
    vertices={v for q in polygons for v in q}
    neighbors=defaultdict(set)
    for a,b in uses: neighbors[a].add(b);neighbors[b].add(a)
    candidates=[]
    for index,a in enumerate(boundary):
        b=boundary[(index+1)%len(boundary)]
        na,nb=neighbors[a]-rim,neighbors[b]-rim
        if len(na)!=1 or len(nb)!=1:continue
        c,d=next(iter(na)),next(iter(nb))
        if d not in neighbors[c]:continue
        following=[]
        for q in polygons:
            if c not in q:continue
            j=q.index(c)
            if q[(j+1)%4]==d: pair=(q[(j+3)%4],q[(j+2)%4])
            elif q[(j+3)%4]==d: pair=(q[(j+1)%4],q[(j+2)%4])
            else:continue
            if pair[0]!=a and pair[1]!=b and not (set(pair)&rim):following.append(pair)
        if len(following)!=1:continue
        e,f=following[0]
        pts=lambda v:mesh['vertices'][str(v)]
        # Prefer center-adjacent strips. This ranking does not change targets.
        score=sum((pts(v)[0]+3.5)**2+pts(v)[1]**2 for v in (c,d,e,f))
        candidates.append((score,index,(a,b),(c,d),(e,f)))
    assert candidates,'bounded patch contains no two-depth joining strip'
    _,index,first,second,third=min(candidates)
    points=lambda row:[mesh['vertices'][str(v)] for v in row]
    rows=[points(row) for row in (first,second,third)]
    directions=[[b[k]-a[k] for k in range(3)] for a,b in zip(rows[0],rows[1])]
    # Retain the authored first-row tangent; independently preserve second depth
    # direction with zero falloff. A slight physical spacing edit exercises rows.
    spacing=[[math.dist(a,b)*(1.000001 if depth==0 else 1.) for a,b in zip(rows[depth],rows[depth+1])] for depth in range(2)]
    return dict(boundary_anchor=mesh['vertices'][str(boundary[0])],anchor_tolerance=1e-8,
        rows=[dict(start_station=index,directions=directions,spacing=spacing,slope_falloff=0.)],
        max_displacement=.001,max_distance=.001,max_boundary_angle_radians=1.5,allow_sheet_boundary=False)


def stages(mesh, bending=.01, motion=.01, left=-4.7):
    low,high=[left,-1.8,-2.],[-2.2,1.8,2.]
    count={-4.7:40,-5.:52}[left]
    patch=[f for f in mesh['faces'].values() if all(all(a<=p<=b for a,p,b in zip(low,mesh['vertices'][str(v)],high)) for v in f['vertices'])]
    assert len(patch)==count
    # Stable authored coordinate ordering selects the leftmost control witness;
    # IDs are not persisted into construction dependencies.
    face=min(patch,key=lambda f:tuple(sum(mesh['vertices'][str(v)][i] for v in f['vertices'])/4 for i in range(3)))
    points=[mesh['vertices'][str(v)] for v in face['vertices']]
    face_low=[min(p[i] for p in points)-1e-9 for i in range(3)]
    face_high=[max(p[i] for p in points)+1e-9 for i in range(3)]
    center=[sum(p[i] for p in points)/4 for i in range(3)]
    selections=[dict(command='select_target',name='localized_transition',target=bounds_target(low,high,count)),
                dict(command='select_target',name='retained_center_sample',target=bounds_target(face_low,face_high,1))]
    target=dict(source=dict(kind='named',name='localized_transition'),entity_kind='face',min_count=count,max_count=count)
    constraints=dict(positions=[dict(sample=dict(face='retained_center_sample',corner=0,triangle=0,barycentric=[0,0,1]),target=center)],
                     frames=[],views=[],max_angle_radians=.1,
                     solver=dict(regularization=.001,iterations=256,tolerance=.0001,max_displacement=motion,max_error=.0001))
    blend=dict(command='apply_to_target',target=target,output_prefix='joining_rows',operation=dict(kind='boundary_blending_rows',params=blending_params(mesh,patch)))
    return [selections+[blend,dict(command='apply_to_target',target=target,output_prefix='fair_transition',operation=dict(
        kind='subdivision_constrained_fair',pins='joining_rows.vertices.controls',params=dict(constraints=constraints,bending_weight=bending,min_bending_reduction=0.)))]]


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--mesh',type=Path,default=ROOT/'artifacts/precise-modeling-boundary/original-quality-2/reference/cage.mesh.json.gz')
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--bending',type=float,default=.01)
    parser.add_argument('--left',type=float,choices=[-4.7,-5.],default=-4.7)
    parser.add_argument('--motion',type=float,default=.01)
    args=parser.parse_args()
    assert args.out.resolve().is_relative_to((ROOT/'artifacts/local').resolve())
    folder=fresh_output(args.out)
    save(folder/'stages.json',stages(read(args.mesh),args.bending,args.motion,args.left))

if __name__=='__main__':main()
