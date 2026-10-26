#!/usr/bin/env python3
"""Localize frozen Y failures against an actual unmodified precise CC1 control.

This is diagnosis only: it never changes targets, source coordinates, thresholds,
finishing controls or the required one-pass evaluation policy.
"""
import argparse
import hashlib
import math
from collections import defaultdict
from pathlib import Path
from check import Client, fresh_output, save
from verify_full_profile_junctions import read
from verify_precise_dimensional_panel import mesh, inspect, exact_payload
from verify_precise_panel_quality import subdivision_request
from dimensional_junction_oracles import oblique_y_regions, oblique_y_target, variant_parameters
from profile_transition_metrics import height_at
from curved_profile_metrics import normal, angle


def source_support(source):
    """Conservative supports of the kernel's binary-crease CC1 affine masks.

    Face/edge point allocation order is asserted against actual child connectivity
    below. Over-approximating smooth masks cannot classify a mutable mask fixed.
    """
    faces = source['faces']
    support, incidence, incident, hard = {}, defaultdict(list), defaultdict(list), defaultdict(set)
    for f in sorted(faces, key=int):
        ids = list(map(str, faces[f]['vertices']))
        for i,v in enumerate(ids):
            incident[v].append(f)
            incidence[tuple(sorted((int(v), int(ids[(i+1)%len(ids)]))))].append(f)
    next_id = source['next_id']
    for f in sorted(faces,key=int):
        support[str(next_id)] = set(map(str, faces[f]['vertices']))
        next_id += 1
    edges = {tuple(sorted(e['vertices'])):e for e in source['edges'].values()}
    for pair in sorted(incidence):
        adj = incidence[pair]
        is_hard = len(adj)==1 or edges[pair]['crease']==1
        if is_hard:
            points = set(map(str,pair))
            hard[str(pair[0])].add(str(pair[1])); hard[str(pair[1])].add(str(pair[0]))
        else:
            assert edges[pair]['crease']==0 and len(adj)==2
            points = {str(v) for f in adj for v in faces[f]['vertices']}
        support[str(next_id)] = points
        next_id += 1
    for v in source['vertices']:
        if len(hard[v])>=3: support[v]={v}
        elif len(hard[v])==2: support[v]={v}|hard[v]
        else: support[v]={str(u) for f in incident[v] for u in faces[f]['vertices']}
    return support


def triangles(mesh):
    for f,face in mesh['faces'].items():
        q=list(map(str,face['vertices']))
        indices=([(0,1,3),(1,2,3)] if face.get('quad_diagonal')=='one_three' else [(0,1,2),(0,2,3)])
        for t in indices:
            ids=[q[i] for i in t]
            yield f,ids,[mesh['vertices'][v] for v in ids]


def expected_children(source):
    # Validate the allocation-order interpretation against every actual child quad.
    face_points={f:str(source['next_id']+i) for i,f in enumerate(sorted(source['faces'],key=int))}
    pairs=sorted({tuple(sorted((int(q[i]),int(q[(i+1)%len(q)]))))
                  for face in source['faces'].values() for q in [face['vertices']] for i in range(len(q))})
    edge_points={pair:str(source['next_id']+len(face_points)+i) for i,pair in enumerate(pairs)}
    expected={}
    for f,face in source['faces'].items():
        q=list(map(str,face['vertices']))
        for i,v in enumerate(q):
            after=tuple(sorted((int(v),int(q[(i+1)%len(q)]))))
            before=tuple(sorted((int(q[(i-1)%len(q)]),int(v))))
            expected[(v,edge_points[after],face_points[f],edge_points[before])] = dict(source_face=f, source_corner=i)
    return expected


def validate_child_connectivity(source, actual):
    expected = expected_children(source)
    connectivity = [tuple(map(str, face['vertices'])) for face in actual['faces'].values()]
    assert len(connectivity) == len(set(connectivity)) == len(expected), 'CC1 duplicate/missing child quad'
    assert set(connectivity) == set(expected), 'CC1 support allocation mismatches actual topology'
    return {f:expected[tuple(map(str,face['vertices']))] for f,face in actual['faces'].items()}


def fixed_support(ids, masks, fixed):
    return set().union(*(masks[v] for v in ids)) <= fixed



def diagnose(source, finished, control, candidate):
    selected={str(e['id']) for e in candidate['selections']['y_fair_patch']['entities']}
    fixed={str(v) for f,face in source['faces'].items() if f not in selected for v in face['vertices']}
    masks=source_support(source)
    attribution = validate_child_connectivity(source, finished)
    validate_child_connectivity(source, control)
    actual_tris=list(triangles(finished))
    assert control['vertices'].keys()==finished['vertices'].keys()
    assert control['faces'].keys()==finished['faces'].keys()
    for f,ids,_ in actual_tris:
        assert all(v in masks for v in ids)
        assert finished['faces'][f]['vertices']==control['faces'][f]['vertices']
    target=oblique_y_target(variant_parameters('baseline'))
    def point(x,y):
        hits=[]
        for f,ids,tri in actual_tris:
            try: h=height_at([tri],x,y)
            except ValueError: continue
            support=set().union(*(masks[v] for v in ids))
            immutable=fixed_support(ids,masks,fixed)
            same=all(exact_payload(finished['vertices'][v],control['vertices'][v]) for v in ids)
            if immutable: assert same, (f,ids,'fixed support unexpectedly moved')
            hits.append(dict(face=f,triangle=ids,source_parent=attribution[f],source_support=sorted(support,key=int),
                             source_support_fixed=immutable,cc1_vertices_equal_control_bits=same))
        assert hits
        actual=height_at([t for _,_,t in actual_tris],x,y)
        baseline=height_at([t for _,_,t in triangles(control)],x,y)
        expected=target(x,y)
        return dict(x=x,y=y,target_height=expected,actual_height=actual,control_height=baseline,
                    height_error=abs(actual-expected),all_hits_have_fixed_support=all(h['source_support_fixed'] for h in hits),hits=hits)
    rows=[]
    for r in oblique_y_regions('baseline'):
        dx=(r['x_max']-r['x_min'])/16;dy=(r['y_max']-r['y_min'])/16
        grid=[[point(r['x_min']+i*dx,r['y_min']+j*dy) for i in range(17)] for j in range(17)]
        heights=[p for row in grid for p in row]
        normals=[]
        for j in range(16):
            for i in range(16):
                ps=[grid[j][i],grid[j][i+1],grid[j+1][i],grid[j+1][i+1]]
                ns=[normal(*(p[field] for p in ps),dx,dy) for field in ('actual_height','target_height')]
                normals.append(dict(x=ps[0]['x'],y=ps[0]['y'],normal_error_degrees=math.degrees(angle(*ns)),
                                    all_stencil_hits_have_fixed_support=all(p['all_hits_have_fixed_support'] for p in ps),stencil=ps))
        fh=[p for p in heights if p['all_hits_have_fixed_support']]
        fn=[p for p in normals if p['all_stencil_hits_have_fixed_support']]
        rows.append(dict(domain=r['name'],worst_height=max(heights,key=lambda p:p['height_error']),
                         worst_normal=max(normals,key=lambda p:p['normal_error_degrees']),
                         worst_fixed_height=max(fh,key=lambda p:p['height_error']) if fh else None,
                         worst_fixed_normal=max(fn,key=lambda p:p['normal_error_degrees']) if fn else None,
                         fixed_height_samples=len(fh),fixed_normal_stencils=len(fn)))
    return dict(policy='unchanged frozen baseline1156samples; actual unmodified-source precise CC1 control',
                conclusion_scope='only the retained y_fair_patch30face finishing domain; broader240face dimensional reconstruction remains outside this impossibility witness',
                fixed_source_vertices=len(fixed),source_support_policy='conservative full CC1 mask support, including binary crease/boundary rules',domains=rows)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--binary',type=Path,required=True);p.add_argument('--candidate',type=Path,required=True)
    p.add_argument('--finished',type=Path,required=True);p.add_argument('--out',type=Path,required=True)
    args=p.parse_args();folder=fresh_output(args.out)
    native=read(args.candidate);source=native['payload']['initial']['mesh']
    client=Client(args.binary.resolve(),folder,True,response_timeout=1800,recording_mode='jsonl')
    try:
        client.call(dict(command='precise_load',path=str(args.candidate.resolve()),expected_revision=0))
        current=mesh(client)
        req=subdivision_request(current,inspect(client)['revision'],1)
        req['commands'][0]=dict(command='select_target',name='whole_precise_component',target=dict(
            source=dict(kind='query',query=dict(kind='face_bounds',mode='contained',
                min=[min(p[i] for p in current['vertices'].values()) for i in range(3)],
                max=[max(p[i] for p in current['vertices'].values()) for i in range(3)])),
            entity_kind='face',min_count=len(current['faces']),max_count=len(current['faces'])))
        client.call(req);control=mesh(client);save(folder/'unmodified-source-cc1.mesh.json',control)
        result=diagnose(source,read(args.finished),control,native['payload']['initial'])
        result['inputs_sha256']={str(path):hashlib.sha256(path.read_bytes()).hexdigest() for path in (args.binary,args.candidate,args.finished)}
        result['executor']='explicit-reference'
        save(folder/'diagnosis.json',result)
    finally:client.close()

if __name__=='__main__':main()
