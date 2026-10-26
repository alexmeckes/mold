#!/usr/bin/env python3
"""Bounded synthetic precise-document control; no original-panel fidelity claim."""
import argparse
import copy
import gzip
import hashlib
import json
import shutil
from pathlib import Path
from check import Client, ROOT, fresh_output, save
from verify_authored_path_finishing import capabilities
from verify_curved_dimensional_control import control_program, check_fixed_fields
from verify_full_profile_junctions import read
from verify_precise_dimensional_panel import (
    widened_legacy_source, assert_precise_import, inspect, mesh, rejected, compare_snapshots, native_audits)

RETAINED = ROOT / 'artifacts/inverse-profile-charts/synthetic'
DEFAULT_BINARY = ROOT / 'target/release/mesh-cli'


def effective_fixture(original, small_motion):
    fixture = copy.deepcopy(original)
    assert [p['blend_length'] for p in fixture['params']['incoming']] == [2., 2., 2.]
    fixture['params']['background_mapping'] = 'normal_offset'
    fixture['params']['background_normal'] = 'area_weighted_geometric'
    if small_motion:
        for incoming in fixture['params']['incoming']:
            incoming['blend_length'] = 1024.
    return fixture


def field_coverage(source):
    attributes = source.get('game_attributes', {})
    return dict(uv0_faces=sum(bool(f.get('corner_uvs')) for f in source['faces'].values()),
        uv1_faces=len(attributes.get('uv1', {})), color_faces=len(attributes.get('colors', {})),
        material_values=sorted({f['material'] for f in source['faces'].values()}),
        shading_values=sorted({f.get('shading', 'legacy-default-flat') for f in source['faces'].values()}),
        nonzero_crease_edges=sum(e.get('crease', 0.) != 0. for e in source['edges'].values()),
        seam_edges=sum(bool(e.get('seam', False)) for e in source['edges'].values()),
        scope='outside faces retain UV0/UV1/colors/material/shading; exact boundary edge payload includes seams/creases; nondefault seams/creases/shading unexercised when counts/values show defaults')


def assert_restored_source(actual, source, min_next_id=None):
    # Undo restores authored content while ID allocation keeps its highwater.
    assert actual['next_id'] >= max(source['next_id'], min_next_id or source['next_id']), 'persistent ID highwater regressed'
    expected = copy.deepcopy(source)
    expected['next_id'] = actual['next_id']
    assert_precise_import(actual, expected)


def request(client, target, params, name):
    return dict(command='precise_prepare', request_id=name, expected_revision=inspect(client)['revision'],
        commands=[dict(command='apply_to_target', target=target,
            operation=dict(kind='dimensional_profile_junction', params=params), output_prefix='control')])


def publish(client, target, params, name, source):
    prepared_request = request(client, target, params, name)
    preview = client.call(prepared_request)
    assert_restored_source(mesh(client), source)
    assert inspect(client)['revision'] == prepared_request['expected_revision']
    committed = client.call(dict(command='precise_commit', token=preview['token']))
    result = mesh(client)
    replay = client.call(dict(prepared_request, command='precise_apply'))
    assert replay['receipt']['replayed'] is True
    assert_precise_import(mesh(client), result)
    assert inspect(client)['revision'] == committed['current_revision']
    return result, prepared_request


def run(binary, folder, native, fixture):
    reference = folder.name == 'reference'
    folder.mkdir()
    client = Client(binary, folder, reference, response_timeout=900, recording_mode='jsonl')
    report = dict(status='unexecuted', stage='initialization', original_fidelity='unexecuted; separate immutable original-panel gate')
    snapshots = {}
    try:
        report['executor'] = capabilities(client, reference)
        if not reference:
            assert 'metal' in json.dumps(report['executor']['adapter']).lower()
        client.call(dict(command='load', expected_revision=0, path=str(native)))
        source = client.call(dict(command='get_mesh'))['mesh']
        assert source == fixture['source']
        program = control_program(source, fixture)
        action = program['steps'][0]['action']
        client.call(dict(command='apply', request_id='freeze-control-target',
            expected_revision=client.call(dict(command='inspect'))['revision'],
            commands=[dict(command='select_target', name='precise_control_patch', target=action['target'])]))
        client.call(dict(command='precise_begin', expected_revision=client.call(dict(command='inspect'))['revision']))
        expected = widened_legacy_source(source)
        assert_precise_import(mesh(client), expected)
        snapshots['source'] = expected
        target = dict(source=dict(kind='named', name='precise_control_patch'), entity_kind='face',
            min_count=len(fixture['faces']), max_count=len(fixture['faces']))
        report['stage'] = 'precise_operation'
        try:
            result, prepared_request = publish(client, target, fixture['params'], 'precise-control', expected)
        except AssertionError:
            response = client.records[-1]['response']
            if response.get('ok') is not False:
                raise
            assert_precise_import(mesh(client), expected)
            assert inspect(client)['revision'] == 0
            report.update(status='construction_rejected', construction_response=response, rejection_atomic=True)
            return report, snapshots
        snapshots['baseline'] = result
        report['field_coverage'] = field_coverage(expected)
        report['baseline_fields'] = {}
        check_fixed_fields(expected, result, fixture, report['baseline_fields'])
        report['stage'] = 'history_and_native'
        client.call(dict(command='precise_undo', expected_revision=inspect(client)['revision']))
        assert_restored_source(mesh(client), expected, result['next_id'])
        client.call(dict(command='precise_redo', expected_revision=inspect(client)['revision']))
        assert_precise_import(mesh(client), result)
        saved = folder / 'candidate.native.json'
        client.call(dict(command='precise_save', path=str(saved)))
        assert saved.stat().st_size <= 64 * 1024 * 1024
        report['native_audits'] = native_audits(saved)
        client.call(dict(command='precise_load', path=str(saved), expected_revision=inspect(client)['revision']))
        assert_precise_import(mesh(client), result)
        replay = client.call(dict(prepared_request, command='precise_apply'))
        assert replay['receipt']['replayed']
        assert_precise_import(mesh(client), result)
        report['lifecycle'] = dict(preview_private=True, replay_deduplicated=True, undo_redo_exact=True,
            native_exact=True, native_bytes=saved.stat().st_size, replay_after_load=True,
            source_next_id=expected['next_id'], constructed_next_id=result['next_id'], undo_preserves_id_highwater=True)
        client.call(dict(command='precise_undo', expected_revision=inspect(client)['revision']))
        assert_restored_source(mesh(client), expected, result['next_id'])
        report['stage'] = 'parameter_change'
        changed = copy.deepcopy(fixture['params'])
        changed['incoming'][0]['width'] *= 1.01
        report['parameter_change'] = dict(method='undo to identical imported source then fresh precise request',
            field='incoming[0].width', baseline=fixture['params']['incoming'][0]['width'], changed=changed['incoming'][0]['width'])
        try:
            varied, _ = publish(client, target, changed, 'precise-control-width-plus-one-percent', expected)
        except AssertionError:
            response = client.records[-1]['response']
            if response.get('ok') is not False:
                raise
            assert_restored_source(mesh(client), expected, result['next_id'])
            report['parameter_change'].update(status='rejected', response=response, atomic=True)
            report['status'] = 'baseline_passed_parameter_change_rejected'
            return report, snapshots
        assert sorted(map(tuple, varied['vertices'].values())) != sorted(map(tuple, result['vertices'].values())), 'parameter change produced identical physical positions'
        report['parameter_change']['physical_position_multiset_changed'] = True
        report['parameter_change']['fixed_fields'] = {}
        check_fixed_fields(expected, varied, fixture, report['parameter_change']['fixed_fields'])
        snapshots['changed'] = varied
        report['parameter_change']['status'] = 'passed'
        report['stage'] = 'projection_miss'
        client.call(dict(command='precise_undo', expected_revision=inspect(client)['revision']))
        assert_restored_source(mesh(client), expected, varied['next_id'])
        miss = copy.deepcopy(fixture['params'])
        for position in miss['background']['mesh']['vertices'].values():
            position[2] += 100.
        miss_request = request(client, target, miss, 'precise-projection-miss')
        report['projection_miss'] = rejected(client, miss_request)
        assert 'normal chart point exceeds its distance envelope' in str(report['projection_miss']['response']), 'rejection did not demonstrate the intended normal-chart projection miss'
        report.update(status='passed_bounded_control', stage='complete')
        return report, snapshots
    finally:
        for name, snapshot in snapshots.items():
            save(folder / (name + '.mesh.json'), snapshot)
        save(folder / 'report.json', report)
        client.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=DEFAULT_BINARY)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--binary-label', default='intermediate snapshot', help='Evidence label; use final only for the completed verified build')
    parser.add_argument('--small-motion-control', action='store_true', help='Explicitly replace nominal blend lengths 2 with 1024; separate limited control')
    args = parser.parse_args()
    assert args.out.resolve().is_relative_to((ROOT / 'artifacts/local').resolve())
    folder = fresh_output(args.out)
    binary = folder / 'mesh-cli'
    shutil.copy2(args.binary.resolve(), binary)
    input_fixture = RETAINED / 'input-fixture.json.gz'
    source_native = RETAINED / 'source.native.json.gz'
    fixture = effective_fixture(read(input_fixture), args.small_motion_control)
    save(folder / 'effective-fixture.json', fixture)
    native = folder / 'source.native.json'
    with gzip.open(source_native, 'rb') as stream:
        native.write_bytes(stream.read())
    report = dict(status='unexecuted', control='explicit blend1024 small-motion control' if args.small_motion_control else 'nominal blend2 synthetic control',
        original_panel_acceptance=False, binary_label=args.binary_label, binary_source=str(args.binary.resolve()), source_sha256=hashlib.sha256(source_native.read_bytes()).hexdigest(),
        fixture_sha256=hashlib.sha256(input_fixture.read_bytes()).hexdigest(), binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest())
    try:
        snapshots = {}
        for executor in ('reference', 'metal'):
            outcome, snapshots[executor] = run(binary, folder / executor, native, fixture)
            report[executor] = outcome
        assert report['reference']['status'] == report['metal']['status']
        assert snapshots['reference'].keys() == snapshots['metal'].keys()
        report['snapshot_comparisons'] = {name: compare_snapshots(value, snapshots['metal'][name])
            for name, value in snapshots['reference'].items()}
        report['status'] = report['reference']['status']
    finally:
        save(folder / 'report.json', report)
    if report['status'] != 'passed_bounded_control':
        raise SystemExit('Precise synthetic control incomplete: ' + report['status'])


if __name__ == '__main__':
    main()
