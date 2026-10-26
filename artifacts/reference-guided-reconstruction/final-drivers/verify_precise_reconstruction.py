#!/usr/bin/env python3
"""Execute one predeclared reconstruction attempt, preserving honest rejection."""
import argparse
import copy
import hashlib
import json
from pathlib import Path
from check import ROOT,Client,fresh_output,save
from verify_full_profile_junctions import read
from verify_precise_dimensional_panel import mesh,inspect,assert_precise_import
from verify_precise_dimensional_control import assert_restored_source
from prepare_precise_reconstruction import named_commands,audit_reconstruction,resolved_operation
from verify_precise_panel_quality import quality_inputs,subdivision_request
from full_profile_junction_oracles import measure_frozen
from dimensional_junction_oracles import measure_oblique_y,joint_quality
from dimensional_junction_fidelity import y_fidelity
from verify_precise_dimensional_panel import RETAINED_WORKFLOW


def attempt(client,request):
    try:return client.call(request)
    except AssertionError:
        response=client.records[-1]['response']
        if response.get('ok') is False:return response
        raise


def run(binary,candidate,config,inputs,folder,reference,fixture):
    config=copy.deepcopy(config)
    config['operation']=resolved_operation(config['operation'])
    client=Client(binary,folder,reference,response_timeout=1800,recording_mode='jsonl')
    report=dict(status='unexecuted',candidate_gate='unexecuted',fixture=fixture,primary_subdivision_passes=1,
        binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest())
    try:
        report['capabilities']=client.call(dict(command='capabilities'))
        save(folder/'surface-fit-schema.json',client.call(dict(command='describe_operation',operation='subdivision_surface_fit')))
        save(folder/'influence-schema.json',client.call(dict(command='describe_command',command_name='precise_inspect_influence')))
        report['stage']='native_load'
        client.call(dict(command='precise_load',path=str(candidate),expected_revision=0))
        base=mesh(client);source=read(config['source_path']);assert_precise_import(base,source)
        stages=named_commands(source,config['operation'])
        for i,commands in enumerate(stages[:-1]):
            client.call(dict(command='precise_apply',request_id=f'authorize-selections-{i}',expected_revision=inspect(client)['revision'],commands=commands))
        edit=stages[-1][0]
        # Add independently frozen diagnostic witnesses as separate sample names.
        diagnostic=copy.deepcopy(config['operation'])
        diagnostic['faces']=sorted({p['sample']['face'] for p in inputs['frozen_witness_samples']})
        diagnostic['params']['constraints']['positions']=inputs['frozen_witness_samples']
        diagnostic['params']['constraints']['frames']=[]
        extra=named_commands(source,diagnostic)
        selects=[c for stage in extra[:-1] for c in stage if c['name'].startswith('reconstruction_sample_')]
        # Prefix names to avoid replacing authored control selections.
        for c in selects:c['name']='witness_'+c['name']
        for i in range(0,len(selects),256):
            client.call(dict(command='precise_apply',request_id=f'witness-selections-{i}',expected_revision=inspect(client)['revision'],commands=selects[i:i+256]))
        witness_samples=extra[-1][0]['operation']['params']['constraints']['positions']
        for p in witness_samples:p['sample']['face']='witness_'+p['sample']['face']
        report['influence']=[]
        for label,samples in [('authored',edit['operation']['params']['constraints']['positions']),('frozen_witnesses',witness_samples)]:
            rev=inspect(client)['revision']
            response=client.call(dict(command='precise_inspect_influence',expected_revision=rev,target=edit['target'],pins='reconstruction_pins',samples=samples))
            assert inspect(client)['revision']==rev;assert_precise_import(mesh(client),base)
            save(folder/(label+'-influence.json'),response)
            report['influence'].append(dict(kind=label,samples=len(samples),fully_fixed=sum(r['fully_fixed'] for r in response['report']['samples']),nonmutating=True))
        revision=inspect(client)['revision']
        report['stage']='surface_fit_inspection'
        report['inspection']=attempt(client,dict(command='precise_inspect_surface_fit',expected_revision=revision,target=edit['target'],operation=edit['operation']))
        assert inspect(client)['revision']==revision;assert_precise_import(mesh(client),base)
        request=dict(command='precise_prepare',request_id='reconstruct-reference-surface',expected_revision=revision,commands=[edit])
        report['stage']='prepare';preview=attempt(client,request)
        if preview.get('ok') is False:
            report.update(status='operation_rejected',rejection=preview,atomic=True)
            assert inspect(client)['revision']==revision;assert_precise_import(mesh(client),base)
            return report
        client.call(dict(command='precise_commit',token=preview['token']))
        cage=mesh(client);assert_precise_import(cage,preview['preview']['mesh'])
        report['preservation']=audit_reconstruction(source,cage,config['operation'])
        assert client.call(dict(request,command='precise_apply'))['receipt']['replayed']
        client.call(dict(command='precise_undo',expected_revision=inspect(client)['revision']));assert_restored_source(mesh(client),base,cage['next_id'])
        client.call(dict(command='precise_redo',expected_revision=inspect(client)['revision']));assert_precise_import(mesh(client),cage)
        native=folder/'editable-cage.native.json';client.call(dict(command='precise_save',path=str(native)))
        assert native.stat().st_size<=64*1024*1024
        client.call(dict(command='precise_load',expected_revision=inspect(client)['revision'],path=str(native)))
        assert_precise_import(mesh(client),cage)
        # Named target survives reopening; no numeric-ID continuation.
        client.call(dict(command='precise_apply',request_id='native-named-continuation',expected_revision=inspect(client)['revision'],commands=[dict(command='select_target',name='recovered_domain',target=edit['target'])]))
        current=mesh(client);req=subdivision_request(current,inspect(client)['revision'],1)
        req['commands'][0]=dict(command='select_target',name='whole_precise_component',target=dict(source=dict(kind='query',query=dict(kind='face_bounds',mode='contained',min=[min(p[i] for p in current['vertices'].values()) for i in range(3)],max=[max(p[i] for p in current['vertices'].values()) for i in range(3)])),entity_kind='face',min_count=len(current['faces']),max_count=len(current['faces'])))
        client.call(req);cc1=mesh(client);save(folder/'finished-cage.mesh.json',cage);save(folder/'cc1.mesh.json',cc1)
        if fixture=='original':
            targets,_=quality_inputs();baseline=measure_frozen(read(RETAINED_WORKFLOW/'reference/quality_transitioned/model.mesh.json.gz'),targets)
            report['quality']=joint_quality(baseline,measure_frozen(cc1,targets));status=report['quality']['status']
        else:
            report['quality']=measure_oblique_y(cc1);report['acceptance']=y_fidelity(report['quality']);status=report['acceptance']['status']
        report.update(status='passed' if status=='passed' else 'quality_failed',candidate_gate=status,stage='complete',lifecycle=True)
        return report
    finally:
        save(folder/'report.json',report);client.close()


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for arg in ('binary','candidate','config','influence','out'):p.add_argument('--'+arg,type=Path,required=True)
    p.add_argument('--fixture',choices=['y','original'],required=True);p.add_argument('--metal',action='store_true')
    a=p.parse_args();assert a.out.resolve().is_relative_to((ROOT/'artifacts/local').resolve())
    folder=fresh_output(a.out);candidate=folder/'source.native.json';save(candidate,read(a.candidate))
    report=run(a.binary.resolve(),candidate.resolve(),read(a.config),read(a.influence),folder,not a.metal,a.fixture)
    print(json.dumps(dict(status=report['status'],stage=report['stage'],candidate_gate=report['candidate_gate'])))

if __name__=='__main__':main()
