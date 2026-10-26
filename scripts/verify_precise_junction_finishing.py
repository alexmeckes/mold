#!/usr/bin/env python3
"""Compose authored named-target finishing requests and audit precise recovery.

The request file contains precise command lists, with count-checked targets and
named outputs. Original quality and independent Y quality remain separate gates.
Both fixtures use their existing frozen acceptance policies; arbitrary authored
controls can reject or fail either gate.
"""
import argparse
import copy
import json
import hashlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from check import ROOT, Client, fresh_output, save
from verify_authored_path_finishing import capabilities
from verify_full_profile_junctions import read
from verify_precise_dimensional_panel import inspect, mesh, assert_precise_import, compare_snapshots
from verify_precise_dimensional_control import assert_restored_source
from verify_precise_panel_quality import quality_inputs, subdivision_request, verify_authored_parameters, target_catalog
from verify_precise_dimensional_panel import frozen_inputs, original_coarse_proof, widened_legacy_source, candidate_preservation, digest
from full_profile_junction_oracles import measure_frozen
from dimensional_junction_oracles import measure_oblique_y, joint_quality, frozen_y_target_catalog
from dimensional_junction_fidelity import y_fidelity
from verify_precise_dimensional_panel import RETAINED_WORKFLOW


def checked_commands(commands):
    """Require semantic construction dependencies; prohibit numeric target IDs."""
    def walk(value):
        if isinstance(value, dict):
            if 'source' in value and 'entity_kind' in value:
                assert value['min_count'] == value['max_count'] > 0, 'targets must have exact counts'
                source=value['source']
                assert source['kind'] in ('named','output') or (source['kind']=='query' and source['query']['kind'] in ('face_bounds','vertex_bounds','edge_bounds')), 'use named/output or bounded semantic targets'
            assert 'entities' not in value, 'numeric entity dependencies are not finishing controls'
            for child in value.values(): walk(child)
        elif isinstance(value, list):
            for child in value: walk(child)
    assert commands
    assert all(command.get('command') in ('select_target','apply_to_target') for command in commands), 'finishing uses count-checked semantic target commands'
    walk(commands)
    return copy.deepcopy(commands)


def publish_stage(client, commands, name, folder, supported_commands=()):
    before=mesh(client)
    prospective=[]
    for index,command in enumerate(commands):
        if command.get('operation',{}).get('kind')!='subdivision_constrained_fair': continue
        if index:
            prospective.append(dict(status='unavailable_before_composed_transaction',published=False,
                reason='preceding commands may create private named selections or row controls; prepare validates their composition'))
            continue
        if 'precise_inspect_fairing' not in supported_commands:
            prospective.append(dict(status='unavailable_in_executable',published=False))
            continue
        revision=inspect(client)['revision']
        measurement=client.call(dict(command='precise_inspect_fairing',expected_revision=revision,
            target=command['target'],operation=command['operation']))
        assert measurement['executor']=='cpu_planning_reference' and measurement['published'] is False
        assert inspect(client)['revision']==revision
        assert_precise_import(mesh(client),before)
        prospective.append(dict(status='measured',nonmutating=True,result=measurement))
    request=dict(command='precise_prepare',request_id=name,
                 expected_revision=inspect(client)['revision'],commands=checked_commands(commands))
    preview=client.call(request)
    assert_precise_import(mesh(client),before)
    assert inspect(client)['revision']==request['expected_revision']
    client.call(dict(command='precise_commit',token=preview['token']))
    after=mesh(client)
    assert_precise_import(after,preview['preview']['mesh'])
    assert client.call(dict(request,command='precise_apply'))['receipt']['replayed']
    assert_precise_import(mesh(client),after)
    client.call(dict(command='precise_undo',expected_revision=inspect(client)['revision']))
    assert_restored_source(mesh(client),before,after['next_id'])
    client.call(dict(command='precise_redo',expected_revision=inspect(client)['revision']))
    assert_precise_import(mesh(client),after)
    return dict(preview_private=True,replay_deduplicated=True,undo_redo=True,prospective_fairing=prospective),after,request



def run(binary,folder,candidate,stages,fixture,alternatives=()):
    folder.mkdir()
    client=Client(binary,folder,folder.name=='reference',response_timeout=1800,recording_mode='jsonl')
    report=dict(status='unexecuted',stage='native_load',fixture=fixture,primary_subdivision_passes=1)
    snapshots={}
    try:
        report['executor']=capabilities(client,folder.name=='reference')
        if folder.name=='metal': assert 'metal' in json.dumps(report['executor']['adapter']).lower()
        client.call(dict(command='precise_load',path=str(candidate.resolve()),expected_revision=0))
        precise_capabilities=client.call(dict(command='capabilities'))
        report['precise_capabilities']=precise_capabilities
        supported_commands=precise_capabilities.get('precise_geometry',{}).get('supported_commands',[])
        for operation in ('boundary_blending_rows','subdivision_constrained_fair'):
            save(folder/(operation+'-schema.json'),client.call(dict(command='describe_operation',operation=operation)))
        base=mesh(client)
        report['attempts']=[]
        attempts=[stages,*alternatives]
        for attempt_index,stages in enumerate(attempts):
            report['stages']=[]
            for index,commands in enumerate(stages):
                report['stage']='finish_'+str(index)
                lifecycle,snapshot,_=publish_stage(client,commands,'attempt_'+str(attempt_index)+'_finish_'+str(index),folder,supported_commands)
                if fixture=='original':
                    frozen,_,_=frozen_inputs()
                    lifecycle['preservation']=candidate_preservation(widened_legacy_source(frozen['source']),frozen['source'],snapshot,frozen)
                report['stages'].append(lifecycle)
                snapshots['stage_'+str(index)]=snapshot
            report['stage']='whole_component_cc1'
            current=mesh(client)
            snapshots['finished_cage']=current
            cc_request=subdivision_request(current,inspect(client)['revision'],1)
            cc_request['request_id']='attempt_'+str(attempt_index)+'_cc1'
            cc_request['commands'][0]=dict(command='select_target',name='whole_precise_component',
                target=dict(source=dict(kind='query',query=dict(kind='face_bounds',mode='contained',
                    min=[min(p[i] for p in current['vertices'].values()) for i in range(3)],
                    max=[max(p[i] for p in current['vertices'].values()) for i in range(3)])),
                    entity_kind='face',min_count=len(current['faces']),max_count=len(current['faces'])))
            client.call(cc_request)
            snapshots['cc1']=mesh(client)
            if fixture=='original':
                targets,_=quality_inputs()
                measured=measure_frozen(snapshots['cc1'],targets)
                baseline=measure_frozen(read(RETAINED_WORKFLOW/'reference/quality_transitioned/model.mesh.json.gz'),targets)
                report['quality']=joint_quality(baseline,measured)
                report['status']='passed' if report['quality']['status']=='passed' else 'quality_failed'
            else:
                report['quality']=measure_oblique_y(snapshots['cc1'])
                report['acceptance']=y_fidelity(report['quality'])
                report['status']='passed' if report['acceptance']['status']=='passed' else 'quality_failed'
            save(folder/'quality.json',report['quality'])
            report['attempts'].append(dict(index=attempt_index,status=report['status'],quality=report['quality'],stages=copy.deepcopy(report['stages'])))
            save(folder/('attempt_'+str(attempt_index)+'-quality.json'),report['quality'])
            for key,value in list(snapshots.items()):
                if not key.startswith('attempt_'): snapshots['attempt_'+str(attempt_index)+'_'+key]=value
            if report['status']=='passed' or attempt_index==len(attempts)-1: break
            # Retry authored controls from the same immutable source in this live
            # document. No target, tolerance or failing output is accepted.
            highwater=mesh(client)['next_id']
            client.call(dict(command='precise_undo',expected_revision=inspect(client)['revision']))
            for _ in stages:
                client.call(dict(command='precise_undo',expected_revision=inspect(client)['revision']))
            assert_restored_source(mesh(client),base,highwater)
        report['chosen_attempt']=attempt_index
        report['quality_evaluation_policy']='each authored attempt is subdivided exactly once from the same original cage; no second-pass substitution'
        report['stage']='composed_native_recovery'
        composed=mesh(client)
        registry=inspect(client)
        native=folder/'composed.native.json'
        client.call(dict(command='precise_save',path=str(native.resolve())))
        assert native.stat().st_size<=64*1024*1024
        if fixture=='original':
            frozen,_,_=frozen_inputs()
            report['recovered_original_intent']=dict(coarse_target_proof=original_coarse_proof(native),
                authored_parameters_sha256=verify_authored_parameters(read(native),frozen))
        client.call(dict(command='precise_load',expected_revision=inspect(client)['revision'],path=str(native.resolve())))
        assert_precise_import(mesh(client),composed)
        reopened=inspect(client)
        assert reopened['selections']==registry['selections']
        assert reopened['outputs']==registry['outputs']
        client.call(dict(command='precise_undo',expected_revision=inspect(client)['revision']))
        assert_restored_source(mesh(client),current,composed['next_id'])
        client.call(dict(command='precise_redo',expected_revision=inspect(client)['revision']))
        assert_precise_import(mesh(client),composed)
        assert client.call(dict(cc_request,command='precise_apply'))['receipt']['replayed']
        assert_precise_import(mesh(client),composed)
        client.call(dict(command='precise_apply',request_id='recovered-output-continuation',
            expected_revision=inspect(client)['revision'],commands=[dict(command='select_target',
                name='recovered_cc1_quads',target=dict(source=dict(kind='output',step='cc1',role='quads'),
                    entity_kind='face',min_count=len(composed['faces']),max_count=len(composed['faces'])))]))
        assert_precise_import(mesh(client),composed)
        assert len(inspect(client)['selections']['recovered_cc1_quads']['entities'])==len(composed['faces'])
        report['composed_native_recovery']=dict(exact=True,registries_exact=True,replay_after_load=True,named_output_continuation=True,native_bytes=native.stat().st_size,
            continuation='recovered history undo to authored finished cage, redo to exact first subdivision')
        report['stage']='complete'
        return report,snapshots
    except AssertionError:
        response=client.records[-1]['response'] if client.records else None
        if response and response.get('ok') is False:
            report.update(status='operation_rejected',rejection=response)
            return report,snapshots
        report['status']='verification_failed'
        raise
    except TimeoutError as error:
        report.update(status='transport_timeout_unresolved',error=str(error),publication_outcome='not established; no resend')
        raise
    finally:
        for name,snapshot in snapshots.items(): save(folder/(name+'.mesh.json'),snapshot)
        save(folder/'report.json',report)
        client.close()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--candidate',type=Path,required=True)
    parser.add_argument('--stages',type=Path,required=True,help='JSON array of precise command lists')
    parser.add_argument('--alternate-stages',type=Path,action='append',default=[],help='next authored controls only after a published quality failure; same live source')
    parser.add_argument('--fixture',choices=['original','independent_y'],required=True)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--out',type=Path,required=True)
    args=parser.parse_args()
    assert args.out.resolve().is_relative_to((ROOT/'artifacts/local').resolve())
    folder=fresh_output(args.out)
    stages=json.loads(args.stages.read_text())
    if args.fixture=='independent_y': save(folder/'frozen-y-targets.json',frozen_y_target_catalog())
    assert stages
    alternatives=[json.loads(path.read_text()) for path in args.alternate_stages]
    for attempt in [stages,*alternatives]:
        assert attempt
        for commands in attempt: checked_commands(commands)
    report,snapshots=dict(binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        candidate_native_sha256=hashlib.sha256(args.candidate.read_bytes()).hexdigest(),
        authored_stages_sha256=digest(stages),alternate_stages_sha256=[digest(attempt) for attempt in alternatives],optimization='paused'),{}
    if args.fixture=='original':
        frozen,_,hashes=frozen_inputs()
        native=read(args.candidate)
        assert_precise_import(native['payload']['initial']['mesh'],widened_legacy_source(frozen['source']))
        targets,_=quality_inputs()
        report['original_inputs']=dict(source_sha256=hashes,coarse_target_proof=original_coarse_proof(args.candidate),
            authored_parameters_sha256=verify_authored_parameters(native,frozen),
            frozen_quality_targets_sha256=digest(target_catalog(targets)))
    try:
        with ThreadPoolExecutor(max_workers=2) as pool:
            pending={executor:pool.submit(run,args.binary.resolve(),folder/executor,args.candidate,stages,args.fixture,alternatives)
                     for executor in ('reference','metal')}
            for executor,future in pending.items():
                report[executor],snapshots[executor]=future.result()
        assert report['reference']['status']==report['metal']['status']
        assert snapshots['reference'].keys()==snapshots['metal'].keys()
        report['comparisons']={key:compare_snapshots(value,snapshots['metal'][key]) for key,value in snapshots['reference'].items()}
        report['status']=report['reference']['status']
        if 'quality' in report['reference'] and 'quality' in report['metal']:
            report['cpu_metal_quality_reports_equal']=digest(report['reference']['quality'])==digest(report['metal']['quality'])
            assert report['cpu_metal_quality_reports_equal']
    finally: save(folder/'report.json',report)
    if report.get('status')!='passed': raise SystemExit('Precise finishing incomplete: '+str(report.get('status')))

if __name__=='__main__': main()
