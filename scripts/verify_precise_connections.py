#!/usr/bin/env python3
"""Frozen f64 connection controls and original-source joined intake acceptance.

Use --checkpoint-preflight before the complete recovery cycle. Topology-only
operations can have no GPU dispatch; moving resample/stitch recipes execute on
the configured executor, independently of the geometric acceptance oracle.
"""
import argparse
import copy
import gzip
import hashlib
import json
from pathlib import Path
import sys

from check import ROOT, fresh_output, save
import precise_connection_intake as fixture
from verify_core_primitive_composition import sha256
from verify_precise_feature_stack import (canonical_mesh,encoded,mesh_bits,native_snapshot,
    published_unchanged,request_sequence,without_allocator)
from verify_precise_constructors import (CLIENT_RESPONSE_TIMEOUT,CHECKPOINT_BUDGET,
    CompactClient,content_unchanged,native_check_snapshot,role_gate,snapshot,source_hashes,source_overlay)
from verify_precise_profile_solids import export_correspondence
from verify_precise_surface_solids import glb_triangles

OPERATIONS=('precise_open_boundary','precise_cap_boundary','precise_resample_boundary',
            'precise_bridge_loops','precise_stitch_loops')


def output_target(mesh,outputs):
    targets=[fixture.target(name[:-6],'faces',minimum=len(value['entities']))
        for name,value in outputs.items() if name.endswith('.faces') and value['entities']]
    assert targets
    return fixture.union(targets,'face',len(mesh['faces']))


def export_gate(client,folder,revision,mesh,outputs,case,changed):
    path=folder/'model.glb'
    client.call(dict(command='precise_export_glb',expected_revision=revision,path=str(path),
        target=output_target(mesh,outputs),placement=[0.,0.,0.],max_world_error=fixture.TOLERANCE))
    triangles=glb_triangles(path);report=export_correspondence(triangles,mesh)
    vertices={};faces={};pairs=set()
    for i,tri in enumerate(triangles):
        ids=[]
        for p in tri:
            matches=[key for key,q in mesh['vertices'].items() if max(abs(a-b) for a,b in zip(p,q))<=fixture.TOLERANCE]
            assert len(matches)==1,(p,matches)
            key=matches[0];vertices[key]=p;ids.append(key)
        faces[str(i)]=dict(vertices=ids,corner_uvs=[[0.,0.],[1.,0.],[0.,1.]])
        pairs.update(tuple(sorted(pair)) for pair in zip(ids,ids[1:]+ids[:1]))
    decoded=dict(vertices=vertices,faces=faces,edges={str(i):dict(vertices=list(pair)) for i,pair in enumerate(sorted(pairs))})
    report.update(fixture.geometry_gate(decoded,case,changed,export=True))
    return report,sha256(path)


def full_geometry(mesh,outputs,case,changed):
    report=dict(assembly=fixture.geometry_gate(mesh,case,changed))
    for feature in fixture.features(case,changed):
        if feature['operation']['operation'] not in ('cap_boundary','bridge_loops'):continue
        for owner in fixture.members(outputs,feature['name']+'.faces'):
            face=mesh['faces'][owner]
            chart=([[0.,0.],[1.,0.],[0.,1.]] if len(face['vertices'])==3 else
                   [[0.,0.],[1.,0.],[1.,1.],[0.,1.]])
            assert face['corner_uvs']==chart
            pairs={frozenset(pair) for pair in zip(face['vertices'],face['vertices'][1:]+face['vertices'][:1])}
            assert all(e.get('seam',False) for e in mesh['edges'].values() if frozenset(e['vertices']) in pairs)
            if feature['operation']['operation']=='cap_boundary':
                assert mesh['game_attributes']['uv1'][owner]==chart
            else:
                # UV1 follows each endpoint's exact adjacent boundary owner.
                ids=face['vertices'];uv1=[]
                for pair in ((ids[0],ids[1]),(ids[2],ids[3])):
                    adjacent=[f for key,f in mesh['faces'].items() if key!=owner and
                        any(set((a,b))==set(pair) for a,b in zip(f['vertices'],f['vertices'][1:]+f['vertices'][:1]))]
                    assert len(adjacent)==1
                    parent=adjacent[0]
                    parent_id=next(key for key,f in mesh['faces'].items() if f is parent)
                    uv1.extend(mesh['game_attributes']['uv1'][parent_id][parent['vertices'].index(v)] for v in pair)
                assert mesh['game_attributes']['uv1'][owner]==uv1
    if case=='stitch':
        seams=outputs['seam.edges.loop_0']['entities']
        assert all(mesh['edges'][str(e['id'])].get('seam',False) for e in seams)
    if case=='intake':
        report['source_preservation']=fixture.intake_preservation_gate(mesh,outputs,changed)
        report['connectors']=fixture.connector_gate(mesh,outputs,changed)
        duct=fixture.members(outputs,'collar.faces','elbow.faces','transition_place.faces',
            'refine.faces','inlet_join.faces','outlet_join.faces')
        component=fixture.selected_mesh(mesh,duct)
        audit=fixture.audit(component)
        assert audit['components']==1 and audit['boundary_edges']==0 and audit['euler_characteristic']==0,audit
        fixture.closed_vertex_fans(component)
        source=fixture.original.expected('intake',changed)
        volume=sum(source[name][1] for name in ('collar','elbow','transition'))
        volume+=sum(fixture.expected('intake',changed)['connector_volumes'].values())
        error=abs(audit['signed_volume']-volume)
        assert error<fixture.TOLERANCE,(audit,volume,error)
        audit.update(expected_signed_volume=volume,absolute_volume_error=error)
        report['joined_duct']=audit
    return report


def rejection_actions(case):
    features={f['name']:f for f in fixture.features(case,True)}
    result=[]
    if case in ('intake','resample-bridge'):
        p=copy.deepcopy(features['refine']['operation']['params']);p['count']=15
        result.append(('resample_count',dict(action='edit_resample_boundary',name='refine',params=p)))
        name='inlet_join' if case=='intake' else 'join'
        p=copy.deepcopy(features[name]['operation']['params']);p['first_anchors'][0][0]+=.03125
        result.append(('bridge_anchor',dict(action='edit_bridge_loops',name=name,params=p)))
    elif case=='annular-cap':
        p=copy.deepcopy(features['cap']['operation']['params']);p['anchors'][0][0]+=.03125
        result.append(('cap_anchor',dict(action='edit_cap_boundary',name='cap',params=p)))
    else:
        for name in ('anchor','displacement'):
            p=copy.deepcopy(features['seam']['operation']['params'])
            if name=='anchor':p['first_anchors'][0][0]+=.03125
            else:p['max_displacement']=.01
            result.append((name,dict(action='edit_stitch_loops',name='seam',params=p)))
    if case=='intake':
        valid=fixture.original.commands('intake',False)[0]['action']['edits'][0]
        result.append(('coupled_batch',dict(action='edit_batch',edits=[valid,result[0][1]])))
    return result


def native_footprint(data):
    """Count compact/pretty forms without parsing or reformatting numeric tokens.

    The native writer uses serde_json's two-space pretty formatter. Preserve its
    original UTF-8 strings, escaping, field order and float spellings exactly.
    """
    pretty=compact=depth=0;quoted=False;escaped=False;previous=None
    for index,value in enumerate(data):
        if quoted:
            pretty+=1;compact+=1
            if escaped:escaped=False
            elif value==92:escaped=True
            elif value==34:quoted=False
            continue
        if value in b' \t\r\n':continue
        compact+=1
        if value==34:quoted=True;pretty+=1
        elif value in (123,91):
            pretty+=1;depth+=1
            following=index+1
            while following<len(data) and data[following] in b' \t\r\n':following+=1
            if data[following]!=(125 if value==123 else 93):pretty+=1+2*depth
        elif value in (125,93):
            depth-=1
            if previous!=(123 if value==125 else 91):pretty+=1+2*depth
            pretty+=1
        elif value==44:pretty+=2+2*depth
        elif value==58:pretty+=2
        else:pretty+=1
        previous=value
    assert not quoted and depth==0
    encoding='pretty' if data.startswith(b'{\n') else 'compact'
    assert len(data)==(pretty if encoding=='pretty' else compact)
    return dict(bytes=len(data),json_encoding=encoding,pretty_bytes=pretty,
        compact_bytes=compact,pretty_size_method='preserve native lexical tokens; two-space serde_json formatting')


def checkpoint(client,path):
    state=native_snapshot(client,path)
    size=path.stat().st_size
    assert size<=CHECKPOINT_BUDGET,(size,CHECKPOINT_BUDGET)
    assert 'precise_connections_v1' in state['required_capabilities']
    footprint=native_footprint(path.read_bytes())
    if footprint['json_encoding']=='compact':assert footprint['pretty_bytes']>CHECKPOINT_BUDGET
    footprint.update(byte_limit=CHECKPOINT_BUDGET,history_pruned=False)
    return state,footprint


def compress(path):
    with path.open('rb') as source,path.with_suffix('.json.gz').open('wb') as destination:
        with gzip.GzipFile(filename='',mode='wb',fileobj=destination,mtime=0) as stream:stream.write(source.read())
    path.unlink()


def run_case(binary,folder,reference,case,preflight=False):
    folder.mkdir();client=CompactClient(binary,folder,reference,response_timeout=CLIENT_RESPONSE_TIMEOUT)
    report=dict(status='running',stages={},checkpoint_preflight=preflight)
    paired={};states={};roles={};source=None;failure=None
    try:
        caps=client.call(dict(command='capabilities'));backend=caps['backend']
        assert (backend=='explicit-reference')==reference
        if not reference:assert caps['adapter']
        report.update(backend=backend,adapter=caps['adapter'],execution_scope=
            'CPU logical topology/publication; zero-recipe open/cap/bridge may not dispatch; resampling/moving stitch use configured position executor')
        client.call(dict(command='precise_begin',expected_revision=0))
        for name in OPERATIONS:save(folder/(name+'.discovery.json'),client.call(dict(command='describe_operation',operation=name)))
        stages=[('baseline',False,1),('changed',True,2),('returned',False,3 if preflight else 5)]
        for label,changed,revision in stages:
            out=folder/label;out.mkdir()
            request=dict(command='precise_apply',request_id=label,expected_revision=revision-1,
                commands=fixture.commands(case,changed,define=label=='baseline'))
            if not preflight:
                before=snapshot(client)
                preview=client.call(dict(request,command='precise_prepare'))
                full_geometry(preview['preview']['mesh'],preview['preview']['outputs'],case,changed)
                content_unchanged(before,snapshot(client))
                if label=='changed':receipt=client.call(dict(command='precise_commit',token=preview['token']))
                else:
                    client.call(dict(command='precise_discard',token=preview['token']))
                    client.call(dict(command='precise_commit',token=preview['token']),ok=False)
                    content_unchanged(before,snapshot(client));receipt=client.call(request)
            else:receipt=client.call(request)
            assert receipt['current_revision']==revision
            assert [p['program_step'] for p in receipt['receipt']['provenance']]==['$base']+[f['name'] for f in fixture.features(case,changed)]
            assert all(p['backend']==backend for p in receipt['receipt']['provenance'])
            if not preflight:
                before=snapshot(client);assert client.call(request)['receipt']['replayed']
                content_unchanged(before,snapshot(client))
            path=out/'model.precise.json';state,budget=checkpoint(client,path)
            assert len(state['history'])=={'baseline':1,'changed':2,'returned':3}[label]
            budget['retained_history_transactions']=len(state['history'])
            stack=state['content']['feature_stack'];assert stack['features']==fixture.features(case,changed)
            if source is None:source=stack['source']
            assert stack['source']==source
            mesh=client.call(dict(command='precise_get_mesh'))['mesh']
            assert mesh_bits(mesh)==mesh_bits(state['content']['mesh'])
            roles[label]=role_gate(mesh,state['content']['outputs'])
            geometry=full_geometry(mesh,state['content']['outputs'],case,changed)
            report['stages'][label]=dict(geometry=geometry,checkpoint=budget)
            states[label]=state
            if preflight:
                compress(path);continue
            export,glb_hash=export_gate(client,out,revision,mesh,state['content']['outputs'],case,changed)
            report['stages'][label]['export']=export
            paired[label]=dict(mesh=mesh_bits(mesh),outputs=roles[label],glb_sha256=glb_hash)
            if label=='changed':
                before=snapshot(client);report['rejections']=[]
                for name,action in rejection_actions(case):
                    for mode in ('precise_apply','precise_prepare'):
                        native_before=native_check_snapshot(client,folder) if name=='coupled_batch' and mode=='precise_apply' else None
                        rejected=client.call(dict(command=mode,request_id=name+'-'+mode,expected_revision=revision,
                            commands=[dict(command='precise_feature_stack',action=action)]),ok=False)
                        diagnostic=rejected['diagnostic']
                        while diagnostic.get('cause'):diagnostic=diagnostic['cause']
                        assert diagnostic['code'] in ('invalid_geometry','unsupported_operation'),rejected
                        report['rejections'].append(dict(name=name,mode=mode,diagnostic=diagnostic))
                        content_unchanged(before,snapshot(client))
                        if native_before is not None:
                            published_unchanged(native_before,native_check_snapshot(client,folder))
                            report['coupled_invalid_batch_full_native_unchanged']=True
                client.call(dict(command='precise_load',expected_revision=revision,path=str(path)))
                assert encoded(state)==encoded(native_check_snapshot(client,folder))
                client.call(dict(command='precise_undo',expected_revision=2))
                assert without_allocator(mesh_bits(client.call(dict(command='precise_get_mesh'))['mesh']))==without_allocator(mesh_bits(states['baseline']['content']['mesh']))
                client.call(dict(command='precise_redo',expected_revision=3))
                assert without_allocator(mesh_bits(client.call(dict(command='precise_get_mesh'))['mesh']))==without_allocator(mesh_bits(mesh))
            if label in ('baseline','returned'):
                client.call(dict(command='precise_load',expected_revision=revision,path=str(path)))
                reopened=folder/'reopened.precise.json';native_snapshot(client,reopened)
                assert reopened.read_bytes()==path.read_bytes();reopened.unlink()
            compress(path)
        assert canonical_mesh(states['baseline']['content']['mesh'])==canonical_mesh(states['returned']['content']['mesh'])
        assert roles['baseline']==roles['returned']
        paired.update(source=source,requests=request_sequence(client.records,folder))
        report.update(status='passed',baseline_return_exact=True,source_controls_frozen=True,
            native_budget_checked=True,maximum_checkpoint_bytes=max(v['checkpoint']['bytes'] for v in report['stages'].values()),
            maximum_pretty_checkpoint_bytes=max(v['checkpoint']['pretty_bytes'] for v in report['stages'].values()),
            full_recovery_exercised=not preflight,
            immediate_snapshot_scope='published mesh/revision/outputs/selections/feature controls/source summary/undo-redo availability; excludes native history/ledger')
        return report,paired
    except BaseException as error:
        failure=error;report.update(status='failed',error=str(error) or type(error).__name__);raise
    finally:
        try:
            try:client.close()
            except BaseException as error:
                if failure is None:raise
                report['shutdown_error']=str(error) or type(error).__name__
        finally:save(folder/'report.json',report)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode',choices=('reference','gpu','both'),default='both')
    parser.add_argument('--case',choices=fixture.CASES,action='append',dest='cases')
    parser.add_argument('--checkpoint-preflight',action='store_true')
    args=parser.parse_args();out=fresh_output(args.out);binary=args.binary.resolve()
    frozen=fixture.frozen_original();binary_hash=sha256(binary);sources=source_hashes()
    source_overlay(out,sources)
    save(out/'frozen-controls.json',dict(original=frozen,connections={case:{label:fixture.features(case,changed)
        for label,changed in (('baseline',False),('changed',True))} for case in args.cases or fixture.CASES}))
    save(out/'metadata.json',dict(binary_sha256=binary_hash,source_sha256=sources,invocation=sys.argv,
        original_controls_sha256=fixture.CONTROLS_SHA256,original_evidence_archive_sha256=fixture.ARCHIVE_SHA256,
        position_volume_tolerance=fixture.TOLERANCE,checkpoint_budget=CHECKPOINT_BUDGET,
        client_response_timeout_seconds=CLIENT_RESPONSE_TIMEOUT,checkpoint_preflight=args.checkpoint_preflight,
        optimization='paused',binary_copy_retained=False))
    reports={};paired={};errors={}
    try:
        for mode in (('reference','gpu') if args.mode=='both' else (args.mode,)):
            reports[mode]={};paired[mode]={};(out/mode).mkdir()
            try:
                for case in args.cases or fixture.CASES:
                    reports[mode][case],paired[mode][case]=run_case(binary,out/mode/case,mode=='reference',case,args.checkpoint_preflight)
                    print(mode+' '+case+': passed',flush=True)
            except KeyboardInterrupt:raise
            except BaseException as error:errors[mode]=str(error) or type(error).__name__
        assert not errors,errors
        if args.mode=='both':assert paired['reference']==paired['gpu'],'exact CPU/GPU mesh/fields/roles/source/GLB/requests mismatch'
        assert sha256(binary)==binary_hash,'binary changed during workflow'
        assert source_hashes()==sources,'sources changed during workflow'
        assert fixture.frozen_original()==frozen
        save(out/'summary.json',dict(status='passed',acceptance_complete=not args.checkpoint_preflight,
            checkpoint_preflight=args.checkpoint_preflight,exact_cpu_gpu=args.mode=='both',frozen_hashes_verified=True,reports=reports))
    except BaseException as error:
        save(out/'summary.json',dict(status='failed',acceptance_complete=False,error=str(error) or type(error).__name__,mode_errors=errors,completed=reports));raise


if __name__=='__main__':main()
