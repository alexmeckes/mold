#!/usr/bin/env python3
"""Bounded, observable orientation attempt on an unchanged retained source."""
import argparse
import hashlib
import json
import time
from pathlib import Path
from check import ROOT, Client, fresh_output, save
from verify_full_profile_junctions import read
from verify_precise_dimensional_panel import mesh, inspect, assert_precise_import
from prepare_precise_reconstruction import named_commands
from prepare_precise_orientation import prepare


def run(binary, candidate, folder, fixture, reference, max_work, seconds):
    source, operation, proof = prepare(fixture)
    save(folder/'authoring-proof.json',proof)
    save(folder/'source.mesh.json',source)
    save(folder/'operations.json',dict(source_path=str((folder/'source.mesh.json').resolve()),operation=operation))
    report = dict(status='unexecuted',fixture=fixture,
        binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
        budget=dict(max_work=max_work,wall_seconds=seconds,poll_seconds=1,
                    native_load_and_conflict_response_seconds=1800,
                    quick_job_response_seconds=60,
                    cancellation='cooperative; guards may complete after cancellation'),
        candidate_gate='unexecuted',recovery='unexecuted',cc1_frozen_gate='unexecuted',
        nonlinear_feasibility='unresolved',executor_scope='CPU planning diagnostic; configured backend recorded separately')
    save(folder/'budget.json',report['budget'])
    client = Client(binary,folder,reference,response_timeout=1800,recording_mode='jsonl')
    try:
        report['capabilities'] = client.call(dict(command='capabilities'))
        save(folder/'operation-schema.json',client.call(dict(command='describe_operation',operation='subdivision_surface_fit')))
        report['stage'] = 'native_load'
        client.call(dict(command='precise_load',path=str(candidate.resolve()),expected_revision=0))
        baseline = mesh(client)
        assert_precise_import(baseline,source)
        stages = named_commands(source,operation)
        report['stage'] = 'authorize_named_selections'
        for index,commands in enumerate(stages[:-1]):
            client.call(dict(command='precise_apply',request_id=f'orientation-select-{index}',expected_revision=inspect(client)['revision'],commands=commands))
        edit = stages[-1][0]
        revision = inspect(client)['revision']
        request = dict(expected_revision=revision,target=edit['target'],operation=edit['operation'])
        report['stage'] = 'conflict_inspection'
        report['conflicts'] = client.call(dict(command='precise_inspect_surface_fit_conflicts',**request))
        save(folder/'conflicts.json',report['conflicts'])
        client.response_timeout = 60
        report['stage'] = 'bounded_job'
        state = client.call(dict(command='precise_start_surface_fit',max_work=max_work,**request))
        deadline = time.monotonic()+seconds
        cancel_sent = False
        while state['state']['status'] == 'running':
            save(folder/'progress.json',state)
            print(json.dumps(dict(fixture=fixture,job_id=state['job_id'],state=state['state'])),flush=True)
            if time.monotonic() >= deadline and not cancel_sent:
                state = client.call(dict(command='precise_cancel_surface_fit',job_id=state['job_id']))
                cancel_sent = True
                report['budget_exhaustion'] = 'wall clock; cancellation requested'
            else:
                time.sleep(1)
                state = client.call(dict(command='precise_poll_surface_fit',job_id=state['job_id']))
        save(folder/'terminal-job.json',state)
        report['job'] = state
        report['status'] = state['state']['status']
        if 'work' in state['state'].get('guard_reason','').lower():
            report['budget_exhaustion'] = 'declared work budget; see exact guard_reason'
        assert inspect(client)['revision'] == revision
        assert_precise_import(mesh(client),baseline)
        report['nonmutating'] = True
        if report['status'] == 'completed':
            report['publication_required'] = 'diagnostic completion is not a published candidate; prepare repeats planning'
        return report
    except TimeoutError as error:
        report.update(status='response_timeout',timeout=str(error),
                      budget_exhaustion='declared per-response window; no feasibility conclusion')
        return report
    except Exception as error:
        report.update(status='driver_error',exception_type=type(error).__name__,
                      exception=str(error),failure_scope='exact recorded stage; no feasibility conclusion')
        return report
    finally:
        save(folder/'report.json',report)
        try:
            client.close()
        except Exception as error:
            report['shutdown_error'] = dict(exception_type=type(error).__name__,exception=str(error))
            save(folder/'report.json',report)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ('binary','candidate','out'): parser.add_argument('--'+key,type=Path,required=True)
    parser.add_argument('--fixture',choices=['original','y'],required=True)
    parser.add_argument('--max-work',type=int,required=True)
    parser.add_argument('--seconds',type=float,required=True)
    parser.add_argument('--metal',action='store_true')
    args = parser.parse_args()
    assert 1 <= args.max_work <= 1_000_000 and args.seconds > 0
    assert args.out.resolve().is_relative_to((ROOT/'artifacts/local').resolve())
    folder = fresh_output(args.out)
    candidate = folder/'source.native.json'
    save(candidate,read(args.candidate))
    report = run(args.binary.resolve(),candidate,folder,args.fixture,not args.metal,args.max_work,args.seconds)
    print(json.dumps(dict(status=report['status'],candidate_gate=report['candidate_gate'])))


if __name__ == '__main__':
    main()
