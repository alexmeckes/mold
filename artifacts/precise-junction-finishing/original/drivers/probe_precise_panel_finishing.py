#!/usr/bin/env python3
"""Bounded private geometry/quality probes on one unchanged precise checkpoint.

Every candidate is discarded. No recovery or final publication claim is made.
Only the newly authored fairing motion radius varies; all original targets,
quality domains, pins, tolerance controls and subdivision count remain fixed.
"""
import argparse
import copy
import json
from pathlib import Path
from check import ROOT, Client, fresh_output, save
from verify_full_profile_junctions import read
from verify_precise_dimensional_panel import (mesh, inspect, digest, frozen_inputs,
    candidate_preservation, widened_legacy_source, original_coarse_proof)
from verify_precise_panel_quality import quality_inputs, verify_authored_parameters
from full_profile_junction_oracles import measure_frozen
from dimensional_junction_oracles import joint_quality
from verify_precise_dimensional_panel import RETAINED_WORKFLOW, assert_precise_import
from verify_precise_junction_finishing import checked_commands


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary',type=Path,required=True)
    parser.add_argument('--candidate',type=Path,required=True)
    parser.add_argument('--stages',type=Path,required=True)
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--metal',action='store_true')
    parser.add_argument('--motions',type=float,nargs='+',default=[.01,.005,.0025,.001,.0001])
    args=parser.parse_args()
    assert args.out.resolve().is_relative_to((ROOT/'artifacts/local').resolve())
    folder=fresh_output(args.out)
    commands=[c for stage in json.loads(args.stages.read_text()) for c in stage]
    checked_commands(commands)
    fixture,_,_=frozen_inputs()
    native=read(args.candidate)
    report=dict(status='unexecuted',publication_claim=False,attempts=[],
        original_coarse_target_proof=original_coarse_proof(args.candidate),
        authored_parameters_sha256=verify_authored_parameters(native,fixture))
    client=Client(args.binary.resolve(),folder,not args.metal,response_timeout=1800,recording_mode='jsonl')
    try:
        report['executor']=client.call(dict(command='capabilities'))
        client.call(dict(command='precise_load',path=str(args.candidate.resolve()),expected_revision=0))
        base=mesh(client)
        targets,_=quality_inputs()
        baseline=measure_frozen(read(RETAINED_WORKFLOW/'reference/quality_transitioned/model.mesh.json.gz'),targets)
        # A prefix identifies whether physical joining rows reject independently.
        prefix=[c for c in commands if c.get('operation',{}).get('kind')!='subdivision_constrained_fair']
        for index,motion in enumerate([None,*args.motions]):
            candidate=copy.deepcopy(prefix if motion is None else commands)
            if motion is not None:
                for c in candidate:
                    if c.get('operation',{}).get('kind')=='subdivision_constrained_fair':
                        c['operation']['params']['constraints']['solver']['max_displacement']=motion
                count=len(base['faces'])
                candidate += [dict(command='select_target',name='probe_whole_component',target=dict(
                    source=dict(kind='query',query=dict(kind='face_bounds',min=[-32.,-32.,-4.],max=[32.,32.,4.],mode='contained')),
                    entity_kind='face',min_count=count,max_count=count)),
                    dict(command='apply_to_target',target=dict(source=dict(kind='named',name='probe_whole_component'),
                        entity_kind='face',min_count=count,max_count=count),operation=dict(kind='subdivide'),output_prefix='probe_cc1')]
            request=dict(command='precise_prepare',request_id='private-probe-'+str(index),
                         expected_revision=inspect(client)['revision'],commands=candidate)
            try:
                result=client.call(request)
            except AssertionError:
                result=client.records[-1]['response']
                if result.get('ok') is not False: raise
            entry=dict(kind='rows_prefix' if motion is None else 'fair_and_cc1',motion=motion,
                       request_sha256=digest(request),response=result if result.get('ok') is False else dict(ok=True))
            assert_precise_import(mesh(client),base)
            assert inspect(client)['revision']==request['expected_revision']
            if result.get('ok') is not False:
                preview=result['preview']['mesh']
                if motion is None:
                    entry['preservation']=candidate_preservation(widened_legacy_source(fixture['source']),fixture['source'],preview,fixture)
                    save(folder/'rows-prefix.mesh.json',preview)
                else:
                    quality=joint_quality(baseline,measure_frozen(preview,targets))
                    entry['quality']=quality
                    save(folder/('motion-'+str(motion)+'-cc1.mesh.json'),preview)
                client.call(dict(command='precise_discard',token=result['token']))
                assert_precise_import(mesh(client),base)
            report['attempts'].append(entry)
            save(folder/'report.json',report)
            if motion is None and result.get('ok') is False: break
            if entry.get('quality',{}).get('status')=='passed': break
        report['status']='completed_private_probes'
    finally:
        save(folder/'report.json',report)
        client.close()

if __name__=='__main__':main()
