#!/usr/bin/env python3
"""Frozen-source precise cuts with independent chain integrals and full recovery.

Run against an explicitly supplied, stable CLI build. Writes only fresh local
output; neither original acceptance archives nor constructor controls are edited.
"""
import argparse
import copy
import json
import math
from pathlib import Path
import sys

from check import ROOT, fresh_output, save
import precise_cut_intake as fixture
import precise_cut_oracle as oracle
from verify_core_primitive_composition import sha256
from verify_precise_connections import native_footprint, compress, output_target
from verify_precise_feature_stack import (canonical_mesh,encoded,mesh_bits,native_snapshot,
    published_unchanged,request_sequence,without_allocator)
from verify_precise_constructors import (CLIENT_RESPONSE_TIMEOUT,CompactClient,
    content_unchanged,native_check_snapshot,role_gate,snapshot,source_hashes,source_overlay)
from verify_precise_profile_solids import export_correspondence
from verify_precise_surface_solids import glb_triangles

OPERATIONS=('precise_plane_trim','precise_plane_bisect','precise_profile_cut')


def response_timeout_seconds(value):
    try:seconds=float(value)
    except (TypeError,ValueError):raise argparse.ArgumentTypeError('response timeout must be positive finite seconds <=7200')
    if not math.isfinite(seconds) or not 0.<seconds<=7200.:
        raise argparse.ArgumentTypeError('response timeout must be positive finite seconds <=7200')
    return seconds


def export_gate(client,folder,revision,mesh,outputs):
    path=folder/'model.glb'
    client.call(dict(command='precise_export_glb',expected_revision=revision,path=str(path),
        target=output_target(mesh,outputs),placement=[0.,0.,0.],max_world_error=fixture.TOLERANCE))
    triangles=glb_triangles(path);report=export_correspondence(triangles,mesh)
    worst=0.
    for triangle in triangles:
        for p in triangle:
            errors=[max(abs(a-b) for a,b in zip(p,q)) for q in mesh['vertices'].values()]
            worst=max(worst,min(errors))
    assert worst<fixture.TOLERANCE
    report.update(maximum_decoded_position_error=worst,
        decoded_signed_volume=oracle.volume(triangles),export_volume_is_diagnostic=True)
    return report,sha256(path)


def checkpoint(client,path):
    state=native_snapshot(client,path)
    budget=native_footprint(path.read_bytes())
    assert budget['bytes']<=fixture.CHECKPOINT_BUDGET
    assert 'precise_cutting_v1' in state['required_capabilities']
    if budget['json_encoding']=='compact':assert budget['pretty_bytes']>fixture.CHECKPOINT_BUDGET
    budget.update(byte_limit=fixture.CHECKPOINT_BUDGET,history_pruned=False,
        retained_history_transactions=len(state['history']))
    return state,budget


def invalid_actions(case):
    result=[]
    for feature in fixture.features(case,True):
        kind=feature['operation']['operation']
        if kind not in ('plane_trim','plane_bisect','profile_cut'):continue
        params=copy.deepcopy(feature['operation']['params'])
        if kind=='profile_cut':params['depth']=0.
        elif kind=='plane_bisect':params['separation']=0.
        else:params['plane']['normal']=[0.,0.,0.]
        result.append((feature['name'],dict(action='edit_'+kind,name=feature['name'],params=params)))
    if case=='intake':
        valid=fixture.commands(case,False)[0]['action']['edits'][0]
        result.append(('coupled_batch',dict(action='edit_batch',edits=[valid,result[-1][1]])))
    return result


def section_gate(client,folder,revision,outputs,changed):
    """Compare read-only reusable profiles against frozen source intersections."""
    plane=dict(origin=[0.,0.,-.6875],normal=[0.,0.,1.])
    request=dict(command='precise_inspect_section',expected_revision=revision,
        target=fixture.joined.target('collar_split','negative',minimum=len(outputs['collar_split.negative']['entities'])),plane=plane)
    before=snapshot(client);answer=client.call(request);content_unchanged(before,snapshot(client))
    save(folder/'section.json',answer)
    report=answer['report'];assert report['source_revision']==revision
    assert len(report['regions'])==1
    region=report['regions'][0];assert len(region['holes'])==1
    shift=[0.,0.,-fixture.controls(changed)['bisect']['separation']/2]
    triangles=[fixture.shifted(r['points'],shift) for r in fixture.source('intake',changed)]
    loops=oracle.section_loops(oracle.section_segments(triangles,plane))
    expected_area=abs(oracle.section_area(loops,plane['normal']))
    actual_area=abs(oracle.section_area([region['outer']]+region['holes'],plane['normal']))
    assert abs(actual_area-expected_area)<fixture.TOLERANCE
    frame=report['frame'];profile=region['profile']
    source_loops=[profile['outer']]+[h['points'] for h in profile['holes']]
    assert len(source_loops)==2
    worst=0.
    segments=[(a,b) for loop in loops for a,b in zip(loop,loop[1:]+loop[:1])]
    for loop,world in zip(source_loops,[region['outer']]+region['holes']):
        assert len(loop)==len(world)
        for point,p in zip(loop,world):
            q=oracle.add(frame['origin'],oracle.add(oracle.mul(frame['x'],point[0]),oracle.mul(frame['y'],point[1])))
            assert max(abs(a-b) for a,b in zip(p,q))<fixture.TOLERANCE
            errors=[]
            for a,b in segments:
                edge=oracle.sub(b,a);t=max(0.,min(1.,oracle.dot(oracle.sub(p,a),edge)/oracle.dot(edge,edge)))
                errors.append(math_distance(p,oracle.add(a,oracle.mul(edge,t))))
            worst=max(worst,min(errors))
    actual_segments=[(a,b) for loop in [region['outer']]+region['holes'] for a,b in zip(loop,loop[1:]+loop[:1])]
    for loop in loops:
        for p in loop:
            errors=[]
            for a,b in actual_segments:
                edge=oracle.sub(b,a);t=max(0.,min(1.,oracle.dot(oracle.sub(p,a),edge)/oracle.dot(edge,edge)))
                errors.append(math_distance(p,oracle.add(a,oracle.mul(edge,t))))
            worst=max(worst,min(errors))
    assert worst<fixture.TOLERANCE
    # Bidirectional source-curve coverage, area and hole count are independent.
    return dict(expected_area=expected_area,area=actual_area,absolute_area_error=abs(actual_area-expected_area),
        maximum_source_section_residual=worst,read_only_published_state_unchanged=True),report


def math_distance(a,b):return oracle.dot(oracle.sub(a,b),oracle.sub(a,b))**.5


def reuse_section(binary,folder,reference,section,response_timeout=CLIENT_RESPONSE_TIMEOUT):
    """Actually construct and place the exact inspector ProfileSource and frame."""
    folder.mkdir();client=CompactClient(binary,folder,reference,response_timeout=response_timeout)
    failure=None
    try:
        caps=client.call(dict(command='capabilities'));client.call(dict(command='precise_begin',expected_revision=0))
        frame=section['frame'];source=section['regions'][0]['profile'];height=.3125
        matrix=[[frame[axis][row] for axis in ('x','y','normal')] for row in range(3)]
        features=[dict(name='section_sweep',operation=dict(operation='profile_sweep',source=source,
            params=dict(path=[[0.,0.,0.],[0.,0.,height]],up=[0.,1.,0.],cap_ends=True))),
            dict(name='section_place',target=fixture.joined.target('section_sweep','faces',minimum=1,maximum=2048),
            operation=dict(operation='place',params=dict(matrix=matrix,offset=frame['origin'])))]
        receipt=client.call(dict(command='precise_apply',expected_revision=0,request_id='section-reuse',
            commands=[dict(command='precise_feature_stack',action=dict(action='define',features=features))]))
        state=native_snapshot(client,folder/'model.precise.json')
        assert (folder/'model.precise.json').stat().st_size<=fixture.CHECKPOINT_BUDGET
        mesh=state['content']['mesh'];topology=fixture.topology(mesh,1,0)
        area=abs(oracle.section_area([section['regions'][0]['outer']]+section['regions'][0]['holes'],frame['normal']))
        topology.update(fixture.check_volume(mesh,area*height))
        expected=[p for ring in [section['regions'][0]['outer']]+section['regions'][0]['holes'] for p in ring]
        expected += [oracle.add(p,oracle.mul(frame['normal'],height)) for p in expected[:]]
        error=max(min(math_distance(p,q) for q in expected) for p in mesh['vertices'].values())
        assert error<fixture.TOLERANCE
        assert state['content']['feature_stack']['features']==features
        export,glb=export_gate(client,folder,1,mesh,state['content']['outputs'])
        compress(folder/'model.precise.json')
        report=dict(status='passed',backend=caps['backend'],adapter=caps['adapter'],client_response_timeout_seconds=response_timeout,
            exact_returned_profile_and_frame_used=True,geometry=topology,maximum_position_error=error,export=export)
        save(folder/'report.json',report)
        return report,dict(mesh=mesh_bits(mesh),outputs=role_gate(mesh,state['content']['outputs']),glb_sha256=glb,features=features)
    except BaseException as error:failure=error;raise
    finally:
        try:client.close()
        except BaseException:
            if failure is None:raise


def run_case(binary,folder,reference,case,preflight=False,response_timeout=CLIENT_RESPONSE_TIMEOUT):
    folder.mkdir();client=CompactClient(binary,folder,reference,response_timeout=response_timeout)
    report=dict(status='running',stages={},checkpoint_preflight=preflight,client_response_timeout_seconds=response_timeout)
    paired={};states={};roles={};source=None;failure=None;section=None
    try:
        caps=client.call(dict(command='capabilities'));backend=caps['backend']
        assert (backend=='explicit-reference')==reference
        if not reference:assert caps['adapter']
        report.update(backend=backend,adapter=caps['adapter'],execution_scope=
            'CPU logical topology/publication; configured executor constructs generated f64 position recipes')
        client.call(dict(command='precise_begin',expected_revision=0))
        for name in OPERATIONS:save(folder/(name+'.discovery.json'),client.call(dict(command='describe_operation',operation=name)))
        save(folder/'precise_inspect_section.discovery.json',client.call(dict(command='describe_command',command_name='precise_inspect_section')))
        stages=[('baseline',False,1),('changed',True,2),('returned',False,3 if preflight else 5)]
        for label,changed,revision in stages:
            out=folder/label;out.mkdir()
            request=dict(command='precise_apply',request_id=label,expected_revision=revision-1,
                commands=fixture.commands(case,changed,define=label=='baseline'))
            if not preflight and label!='returned':
                before=snapshot(client);preview=client.call(dict(request,command='precise_prepare'))
                fixture.geometry_gate(preview['preview']['mesh'],preview['preview']['outputs'],case,changed)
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
            stack=state['content']['feature_stack'];assert stack['features']==fixture.features(case,changed)
            if source is None:source=stack['source']
            assert stack['source']==source
            mesh=client.call(dict(command='precise_get_mesh'))['mesh']
            assert mesh_bits(mesh)==mesh_bits(state['content']['mesh'])
            roles[label]=role_gate(mesh,state['content']['outputs'])
            geometry=fixture.geometry_gate(mesh,state['content']['outputs'],case,changed)
            report['stages'][label]=dict(geometry=geometry,checkpoint=budget);states[label]=state
            if preflight:compress(path);continue
            export,glb_hash=export_gate(client,out,revision,mesh,state['content']['outputs'])
            report['stages'][label]['export']=export
            paired[label]=dict(mesh=mesh_bits(mesh),outputs=roles[label],glb_sha256=glb_hash)
            if case=='intake' and label=='baseline':
                report['section'],section=section_gate(client,out,revision,state['content']['outputs'],changed)
            if label=='changed':
                before=snapshot(client);report['rejections']=[]
                for name,action in invalid_actions(case):
                    for mode in ('precise_apply','precise_prepare'):
                        rejected=client.call(dict(command=mode,request_id=name+'-'+mode,expected_revision=revision,
                            commands=[dict(command='precise_feature_stack',action=action)]),ok=False)
                        diagnostic=rejected['diagnostic']
                        while diagnostic.get('cause'):diagnostic=diagnostic['cause']
                        assert diagnostic['code'] in ('invalid_geometry','unsupported_operation'),rejected
                        report['rejections'].append(dict(name=name,mode=mode,diagnostic=diagnostic))
                        content_unchanged(before,snapshot(client))
                if case=='intake':
                    # The retained changed checkpoint predates read-only export,
                    # inspections and every rejected command. Compare one final
                    # full state against it; only allocator reservations may grow.
                    published_unchanged(state,native_check_snapshot(client,folder))
                    report['coupled_invalid_batch_full_native_unchanged']=True
                    report['invalid_native_before_reused_changed_checkpoint']=True
                    report['invalid_native_comparison_scope']='full history/ledger/content before read-only export and all failed apply/prepare commands; allocator reservations allowed'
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
            full_recovery_exercised=not preflight,source_baked=False,original_constructor_cycle_retained=case=='intake')
        return report,paired,section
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
    parser.add_argument('--binary',type=Path,required=True)
    parser.add_argument('--mode',choices=('reference','gpu','both'),default='both')
    parser.add_argument('--case',choices=fixture.CASES,action='append',dest='cases')
    parser.add_argument('--checkpoint-preflight',action='store_true')
    parser.add_argument('--response-timeout',type=response_timeout_seconds,default=CLIENT_RESPONSE_TIMEOUT,
        metavar='SECONDS',help='per-response client wait (positive finite <=7200; default600); changes no engine bounds')
    args=parser.parse_args();out=fresh_output(args.out);binary=args.binary.resolve()
    frozen=fixture.frozen_original();binary_hash=sha256(binary);sources=source_hashes();source_overlay(out,sources)
    clearance={label:fixture.clearance_audit(changed) for label,changed in (('baseline',False),('changed',True))}
    save(out/'frozen-controls.json',dict(original_sha256=fixture.CONTROLS_SHA256,
        original_archive_sha256=fixture.ARCHIVE_SHA256,cutting={label:fixture.controls(changed)
        for label,changed in (('baseline',False),('changed',True))},clearance=clearance))
    save(out/'metadata.json',dict(binary_sha256=binary_hash,source_sha256=sources,invocation=sys.argv,
        original_controls_sha256=fixture.CONTROLS_SHA256,original_evidence_archive_sha256=fixture.ARCHIVE_SHA256,
        position_volume_tolerance=fixture.TOLERANCE,checkpoint_budget=fixture.CHECKPOINT_BUDGET,
        client_response_timeout_seconds=args.response_timeout,checkpoint_preflight=args.checkpoint_preflight,
        optimization='paused',binary_copy_retained=False))
    reports={};paired={};errors={}
    try:
        for mode in (('reference','gpu') if args.mode=='both' else (args.mode,)):
            reports[mode]={};paired[mode]={};(out/mode).mkdir()
            try:
                for case in args.cases or fixture.CASES:
                    report,pair,section=run_case(binary,out/mode/case,mode=='reference',case,args.checkpoint_preflight,response_timeout=args.response_timeout)
                    reports[mode][case]=report;paired[mode][case]=pair
                    if section is not None:
                        reuse,reuse_pair=reuse_section(binary,out/mode/'section-reuse',mode=='reference',section,response_timeout=args.response_timeout)
                        reports[mode]['section-reuse']=reuse;paired[mode]['section-reuse']=reuse_pair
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
