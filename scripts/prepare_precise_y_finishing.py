#!/usr/bin/env python3
"""Rebuild the retained independent Y junction, then freeze precise finishing inputs.

No source, acceptance domain, row controls or fairing thresholds are retuned.
Writes only a fresh ignored artifacts/local directory. The legacy construction
step is explicit; subsequent physical rows and constrained fairing use f64 plans.
"""
import argparse
import copy
import hashlib
from pathlib import Path
from check import ROOT, Client, fresh_output, save
from verify_full_profile_junctions import read
from verify_precise_dimensional_panel import mesh, inspect, widened_legacy_source, assert_precise_import, digest, stored_f32_metadata, exact_payload
from dimensional_junction_oracles import frozen_y_target_catalog
from verify_precise_junction_finishing import checked_commands

RETAINED = ROOT/'artifacts/dimensional-junction-modeling/fixtures/baseline'


def named(name, count, kind='face'):
    return dict(source=dict(kind='named', name=name), entity_kind=kind,
                min_count=count, max_count=count)


def verify_finishing_preservation(source_folder, run_folder):
    """Audit actual pre-subdivision stage outputs against immutable Y source."""
    source_folder, run_folder = Path(source_folder), Path(run_folder)
    candidate = read(source_folder/'candidate.precise.native.json')['payload']['initial']
    source = candidate['mesh']
    incoming = read(source_folder/'report.json')['incoming_source_positions']
    selected = {str(e['id']) for e in candidate['selections']['y_fair_patch']['entities'] if e['kind'] == 'face'}
    exterior = {str(v) for f, face in source['faces'].items() if f not in selected for v in face['vertices']}
    report = {}
    for executor in ('reference', 'metal'):
        stages = sorted((run_folder/executor).glob('stage_*.mesh.json'))
        checks = []
        for path in stages:
            actual = read(path)
            for field in ('faces', 'edges', 'game_attributes'):
                assert exact_payload(stored_f32_metadata(actual[field]), stored_f32_metadata(source[field])), (executor, path.name, field)
            assert all(exact_payload(actual['vertices'][v], p) for v, p in incoming.items()), (executor, path.name, 'incoming mouth')
            assert all(exact_payload(actual['vertices'][v], source['vertices'][v]) for v in exterior), (executor, path.name, 'exterior')
            checks.append(dict(stage=path.stem, topology_and_attributes_exact=True,
                               incoming_vertices_fixed=len(incoming), exterior_vertices_fixed=len(exterior)))
        report[executor] = checks
    save(run_folder/'y-preservation.json', report)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    assert args.out.resolve().is_relative_to((ROOT/'artifacts/local').resolve())
    folder = fresh_output(args.out)
    fixture = read(RETAINED/'fixture.json')
    assert read(RETAINED/fixture['frozen_targets']) == frozen_y_target_catalog()
    source_native = folder/'legacy-source.native.json'
    save(source_native, read(RETAINED/fixture['source_native']))
    report = dict(status='unexecuted', source_scope='pristine retained independent Y source; exact legacy dimensional junction before precise finishing',
                  binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                  retained_inputs={str(p.relative_to(ROOT)):hashlib.sha256(p.read_bytes()).hexdigest()
                                   for p in [RETAINED/'fixture.json', RETAINED/fixture['source_native'], RETAINED/fixture['frozen_targets']]})
    records = folder/'reference-prepare'
    records.mkdir()
    client = Client(args.binary.resolve(), records, True, response_timeout=1800, recording_mode='jsonl')
    def apply(name, commands):
        return client.call(dict(command='apply', request_id=name,
                                expected_revision=client.call(dict(command='inspect'))['revision'], commands=commands))
    try:
        client.call(dict(command='load', path=str(source_native), expected_revision=0))
        if client.call(dict(command='inspect')).get('program'):
            apply('bake-source', [dict(command='bake_program')])
        report['stage'] = 'retained_legacy_dimensional_junction'
        apply('junction', [dict(command='apply_to_target', target=fixture['target'],
                               operation=dict(kind='dimensional_profile_junction', params=fixture['params']), output_prefix='junction')])
        steps = fixture['finishing_steps']
        assert [s['action']['operation']['kind'] for s in steps] == ['boundary_blending_rows','subdivision_constrained_fair']
        rows, fair = [copy.deepcopy(s['action']) for s in steps]
        sample = fair['operation']['params']['constraints']['positions'][0]['sample']
        apply('freeze-finishing-regions', [
            dict(command='select_target', name='y_joining_patch', target=rows['target']),
            dict(command='select_target', name='y_fair_patch', target=fair['target']),
            dict(command='select_target', name='y_fair_sample', target=sample['face'])])
        source = client.call(dict(command='get_mesh'))['mesh']
        save(folder/'junction-source.mesh.json', source)
        client.call(dict(command='precise_begin', expected_revision=client.call(dict(command='inspect'))['revision']))
        actual = mesh(client)
        assert_precise_import(actual, widened_legacy_source(source))
        candidate = folder/'candidate.precise.native.json'
        client.call(dict(command='precise_save', path=str(candidate)))
        sample['face'] = 'y_fair_sample'
        fair['operation']['pins'] = 'joining_rows.vertices.controls'
        stages = [[dict(command='apply_to_target', target=named('y_joining_patch',21),
                        operation=rows['operation'], output_prefix='joining_rows')],
                  [dict(command='apply_to_target', target=named('y_fair_patch',30),
                        operation=fair['operation'], output_prefix='fairing')]]
        for stage in stages:
            checked_commands(stage)
        save(folder/'stages.json', stages)
        incoming = {str(v):actual['vertices'][str(v)] for section in fixture['incoming_sections'] for v in section['vertices']}
        report.update(status='prepared', stage='complete', precise_source_sha256=digest(actual),
                      source_vertices=len(actual['vertices']), source_faces=len(actual['faces']),
                      source_next_id=actual['next_id'], incoming_source_positions=incoming,
                      source_faces_sha256=digest(actual['faces']), source_edges_sha256=digest(actual['edges']),
                      source_attributes_sha256=digest(actual['game_attributes']),
                      candidate=str(candidate), stages=str(folder/'stages.json'),
                      row_params=rows['operation']['params'], fair_params=fair['operation']['params'])
        save(folder/'frozen-y-targets.json', frozen_y_target_catalog())
    except AssertionError:
        response = client.records[-1]['response'] if client.records else None
        if response and response.get('ok') is False:
            report.update(status='operation_rejected', rejection=response)
        else:
            raise
    finally:
        save(folder/'report.json', report)
        client.close()
    if report['status'] != 'prepared':
        raise SystemExit('Y source preparation incomplete: '+report['status'])


if __name__ == '__main__':
    main()
