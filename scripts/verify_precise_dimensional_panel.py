#!/usr/bin/env python3
"""Verify the exact retained original panel through the explicit precise boundary.

Writes only a new artifacts/local directory. Runs reference and actual GPU CLI
sessions; a construction rejection is retained evidence, never acceptance.
"""
import argparse
import copy
import hashlib
import json
import shutil
import struct
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from probe_original_dimensional_junction import (
    RETAINED_WORKFLOW, load_original_source, prepare_faired_source, source_sections)
from verify_authored_path_finishing import capabilities
from verify_full_profile_junctions import read
from full_profile_junction_oracles import frozen_targets, incoming_section_witnesses, exact_outside_patch
from verify_modeling_composition import load_program

RETAINED = ROOT / 'artifacts/inverse-profile-charts'
SPANS = [[0, 1], [1, 2], [2, 4], [4, 5], [5, 9], [9, 10], [10, 12], [12, 13], [13, 14]]


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(',', ':')).encode()).hexdigest()


def frozen_inputs():
    fixture = read(RETAINED / 'source/fixture.json.gz')
    program = read(RETAINED / 'original/attempted-program.json.gz')
    source = read(RETAINED / 'original/source.mesh.json.gz')
    witnesses = read(ROOT / 'docs/examples/full-profile-junction-witnesses.json')['sections']
    validate_inputs(fixture, program, source, witnesses)
    paths = [RETAINED / p for p in ('source/fixture.json.gz', 'original/attempted-program.json.gz',
                                  'original/source.mesh.json.gz')]
    paths += [RETAINED_WORKFLOW / p for p in (
        'authored-surface-paths.jsonl', 'authored-path-finishing.jsonl',
        'reference/legacy-cage/model.mesh.json.gz', 'reference/source/model.mesh.json.gz',
        'reference/quality_transitioned/model.mesh.json.gz')]
    return fixture, program, dict((str(p.relative_to(ROOT)), hashlib.sha256(p.read_bytes()).hexdigest()) for p in paths)


def validate_inputs(fixture, program, source, witnesses):
    assert fixture['source'] == source, 'retained source mismatch'
    action = program['steps'][-1]['action']
    assert fixture['params'] == action['operation']['params'], 'authored parameters changed'
    assert len(fixture['faces']) == len(set(fixture['faces'])) == 242
    assert set(map(str, fixture['faces'])) <= source['faces'].keys()
    assert action['target']['min_count'] == action['target']['max_count'] == 242
    assert len(witnesses) == 3 and sum(len(w['positions']) for w in witnesses) == 45
    assert len(fixture['params']['incoming']) == 3
    for incoming in fixture['params']['incoming']:
        assert incoming['boundary_count'] == 15
        assert incoming['bands']['spans'] == SPANS, 'original nine physical bands changed'
    assert fixture['params']['background_mapping'] == 'normal_offset'
    assert fixture['params']['background_normal'] == 'area_weighted_geometric'
    assert all(point in source['vertices'].values() for w in witnesses for point in w['positions'])


def quality_domains():
    targets = frozen_targets(
        load_program(RETAINED_WORKFLOW / 'authored-surface-paths.jsonl'),
        load_program(RETAINED_WORKFLOW / 'authored-path-finishing.jsonl'),
        read(RETAINED_WORKFLOW / 'reference/legacy-cage/model.mesh.json.gz'),
        read(RETAINED_WORKFLOW / 'reference/source/model.mesh.json.gz'))
    domains = [region for region, _ in targets]
    assert len(domains) == 10 and sum(r['nx'] * r['ny'] for r in domains) == 2890
    return dict(status='frozen_targets_verified', domains=domains, required_samples=2890,
                candidate_measurement='unexecuted', subdivision_required=True)


def widened_legacy_source(source):
    """Decode legacy JSON positions as stored binary32, then widen losslessly.

    The legacy serializer emits short f32 decimals. Precise serialization emits
    the full f64 value of those same stored bits; no authored target is changed.
    All non-position semantic data remains untouched.
    """
    expected = copy.deepcopy(source)
    expected['vertices'] = {
        vertex: [struct.unpack('<f', struct.pack('<f', coordinate))[0] for coordinate in point]
        for vertex, point in source['vertices'].items()}
    return expected


def exact_payload(actual, expected):
    if isinstance(actual, float) or isinstance(expected, float):
        return isinstance(actual, (int, float)) and isinstance(expected, (int, float)) and struct.pack('<d', actual) == struct.pack('<d', expected)
    if isinstance(actual, dict) and isinstance(expected, dict):
        return actual.keys() == expected.keys() and all(exact_payload(actual[key], expected[key]) for key in actual)
    if isinstance(actual, list) and isinstance(expected, list):
        return len(actual) == len(expected) and all(exact_payload(a, b) for a, b in zip(actual, expected))
    return type(actual) is type(expected) and actual == expected


def stored_f32_metadata(value):
    """Decode typed mesh metadata (UVs, colors, creases) without touching IDs."""
    if isinstance(value, float):
        return struct.unpack('<f', struct.pack('<f', value))[0]
    if isinstance(value, dict):
        return {key: stored_f32_metadata(item) for key, item in value.items()}
    if isinstance(value, list):
        return [stored_f32_metadata(item) for item in value]
    return value


def assert_precise_import(actual, expected):
    assert exact_payload(stored_f32_metadata({k: v for k, v in actual.items() if k != 'vertices'}),
                         stored_f32_metadata({k: v for k, v in expected.items() if k != 'vertices'})), 'precise import changed non-position payload'
    assert actual['vertices'].keys() == expected['vertices'].keys()
    for vertex, position in expected['vertices'].items():
        assert [struct.pack('<d', value) for value in actual['vertices'][vertex]] == [
            struct.pack('<d', value) for value in position], 'precise import changed stored position bits'


def candidate_preservation(source, legacy_source, candidate, fixture):
    witnesses = read(ROOT / 'docs/examples/full-profile-junction-witnesses.json')['sections']
    sections = source_sections(legacy_source, witnesses)
    mouths = [str(vertex) for section in sections for vertex in section['vertices']]
    assert len(mouths) == len(set(mouths)) == 45
    retained = set(source['faces']) - set(map(str, fixture['faces']))
    fixed = set(mouths) | {str(vertex) for face in retained for vertex in source['faces'][face]['vertices']}
    assert_precise_import(dict(vertices={v: candidate['vertices'][v] for v in fixed}),
                          dict(vertices={v: source['vertices'][v] for v in fixed}))
    return dict(mouth_positions_bit_exact=45,
        incoming=incoming_section_witnesses(source, candidate, sections),
        exterior=exact_outside_patch(source, candidate, fixture['faces']),
        fixed_position_bit_checks=len(fixed), physical_bands_per_mouth=9)


def native_audits(path):
    retained = read(path)['payload']
    rows = []
    for entry in retained.get('history', []):
        for plan in entry.get('plans', []):
            audit = plan.get('audit')
            if audit is not None:
                rows.append(dict(coarse_target_count=(len(audit['coarse_targets']) if 'coarse_targets' in audit else None),
                    coarse_targets_sha256=(digest(audit['coarse_targets']) if 'coarse_targets' in audit else None),
                    coarse_scale=audit.get('coarse_scale'), complete_audit_sha256=digest(audit)))
    return rows


def original_coarse_proof(native_path):
    catalog_path = RETAINED / 'coarse/catalog.json.gz'
    catalog = read(catalog_path)
    assert catalog['kind'] == 'dimensional_coarse_ideal_guides'
    expected = {str(row['vertex']): row['ideal'] for row in catalog['targets']}
    assert len(expected) == len(catalog['targets']) == 208
    scale_bits = struct.pack('<d', catalog['scale'])
    assert all(struct.pack('<d', row['scale']) == scale_bits for row in catalog['targets'])
    entries = read(native_path)['payload']['history']
    audits = []
    for entry in entries:
        commands = [(index, command) for index, command in enumerate(entry['commands'])
                    if command['command'] in ('operation', 'apply_to_target')]
        plans = entry.get('plans', [])
        provenance = entry['receipt']['provenance']
        assert len(plans) == len(commands) == len(provenance), 'precise command/plan correspondence mismatch'
        assert [row['operation_index'] for row in provenance] == [index for index, _ in commands], 'precise operation provenance mismatch'
        for (_, command), plan in zip(commands, plans):
            if command['operation']['kind'] == 'dimensional_profile_junction':
                assert plan.get('audit') and plan['audit'].get('coarse_targets'), 'dimensional construction audit missing'
                audits.append(plan['audit'])
    assert len(audits) == 1, 'original construction must retain exactly one dimensional target audit'
    actual = audits[0]
    assert exact_payload(actual['coarse_targets'], expected), 'original coarse target keys or f64 ideal bits changed'
    assert struct.pack('<d', actual['coarse_scale']) == scale_bits, 'original coarse precision scale bits changed'
    bit_catalog = bytearray(scale_bits)
    for vertex in sorted(expected, key=int):
        bit_catalog.extend(struct.pack('<Q', int(vertex)))
        for coordinate in expected[vertex]:
            bit_catalog.extend(struct.pack('<d', coordinate))
    return dict(target_count=208, all_vertex_keys_and_ideal_f64_bits_unchanged=True,
        coarse_scale_f64_bits_unchanged=True, coarse_scale=catalog['scale'],
        canonical_target_bits_sha256=hashlib.sha256(bit_catalog).hexdigest(),
        catalog_transport_sha256=hashlib.sha256(catalog_path.read_bytes()).hexdigest())


def inspect(client):
    return client.call(dict(command='precise_inspect'))


def mesh(client):
    return client.call(dict(command='precise_get_mesh'))['mesh']


def rejected(client, request):
    before, revision = mesh(client), inspect(client)['revision']
    response = client.call(request, ok=False)
    assert_precise_import(mesh(client), before)
    assert inspect(client)['revision'] == revision
    return dict(response=response, atomic=True)


def lifecycle(client, folder, target):
    """Exercise document mechanics independently of construction acceptance."""
    before, rev = mesh(client), inspect(client)['revision']
    commands = [dict(command='select_target', name='lifecycle_target', target=target)]
    request = dict(command='precise_prepare', request_id='precise-lifecycle', expected_revision=rev, commands=commands)
    preview = client.call(request)
    assert_precise_import(mesh(client), before)
    assert inspect(client)['revision'] == rev
    committed = client.call(dict(command='precise_commit', token=preview['token']))
    replay = client.call(dict(command='precise_apply', request_id='precise-lifecycle', expected_revision=rev, commands=commands))
    assert replay['receipt']['replayed'] is True
    assert inspect(client)['revision'] == committed['current_revision']
    current = inspect(client)['revision']
    client.call(dict(command='precise_undo', expected_revision=current))
    assert_precise_import(mesh(client), before)
    client.call(dict(command='precise_redo', expected_revision=inspect(client)['revision']))
    assert_precise_import(mesh(client), before)
    native = folder / 'precise.native.json'
    client.call(dict(command='precise_save', path=str(native)))
    assert native.stat().st_size <= 64 * 1024 * 1024
    client.call(dict(command='precise_load', path=str(native), expected_revision=inspect(client)['revision']))
    assert_precise_import(mesh(client), before)
    again = client.call(dict(command='precise_apply', request_id='precise-lifecycle', expected_revision=rev, commands=commands))
    assert again['receipt']['replayed'] is True
    assert_precise_import(mesh(client), before)
    oversized = folder / 'oversized.native.json'
    with oversized.open('wb') as stream:
        stream.truncate(64 * 1024 * 1024 + 1)
    oversized_rejection = rejected(client, dict(command='precise_load', path=str(oversized), expected_revision=inspect(client)['revision']))
    oversized.unlink()
    return dict(preview_private=True, replay_deduplicated=True, undo_redo_mesh_equal=True,
                native_bytes=native.stat().st_size, native_exact=True, replay_after_load=True,
                oversized_checkpoint_rejection=oversized_rejection)


def run_backend(binary, folder, reference, fixture, program):
    folder.mkdir()
    client = Client(binary, folder, reference, response_timeout=900, recording_mode='jsonl')
    report = dict(status='unexecuted')
    try:
        report['executor'] = capabilities(client, reference)
        if not reference:
            assert 'metal' in json.dumps(report['executor']['adapter']).lower(), 'actual Metal adapter required'
        load_original_source(client, folder, report)
        source, _ = prepare_faired_source(client, folder, report)
        assert source == fixture['source'], 'reconstructed source differs from exact frozen source'
        action = program['steps'][-1]['action']
        client.call(dict(command='apply', request_id='freeze-precise-target',
            expected_revision=client.call(dict(command='inspect'))['revision'],
            commands=[dict(command='select_target', name='original_precise_patch', target=action['target'])]))
        client.call(dict(command='precise_begin', expected_revision=client.call(dict(command='inspect'))['revision']))
        precise_source = widened_legacy_source(source)
        assert_precise_import(mesh(client), precise_source)
        report['import'] = dict(status='passed', source_comparison='exact stored binary32 source widened losslessly to binary64; connectivity and attributes unchanged',
            source_sha256=digest(source), precise_source_sha256=digest(precise_source))
        target = dict(source=dict(kind='named', name='original_precise_patch'), entity_kind='face', min_count=242, max_count=242)
        resolved = client.call(dict(command='precise_resolve', target=target))['selection']
        assert {str(e['id']) for e in resolved['entities']} == set(map(str, fixture['faces']))
        report['lifecycle'] = lifecycle(client, folder, target)
        report['executor_validation_scope'] = 'document mechanics on imported source; original dimensional operation acceptance is reported separately'
        report['parameter_regeneration'] = rejected(client, dict(command='precise_apply', request_id='probe-precise-program',
            expected_revision=inspect(client)['revision'], commands=[dict(command='define_program', program=program)]))
        operation = dict(command='apply_to_target', target=target, operation=copy.deepcopy(action['operation']), output_prefix='precise_junction')
        rev = inspect(client)['revision']
        before = mesh(client)
        request = dict(command='precise_prepare', request_id='original-precise-junction', expected_revision=rev, commands=[operation])
        try:
            preview = client.call(request)
        except AssertionError:
            response = client.records[-1]['response']
            if response.get('ok') is not False:
                raise
            assert_precise_import(mesh(client), before)
            assert inspect(client)['revision'] == rev
            report.update(status='construction_rejected', construction_response=response, rejection_atomic=True,
                quality='unexecuted: original construction rejected; unchanged 2890-sample subdivided gate remains required')
            return report, before
        assert_precise_import(mesh(client), before)
        assert inspect(client)['revision'] == rev
        report['construction_receipt'] = client.call(dict(command='precise_commit', token=preview['token']))
        candidate = mesh(client)
        save(folder / 'candidate.mesh.json', candidate)
        report['candidate_preservation'] = candidate_preservation(precise_source, source, candidate, fixture)
        try:
            precise_capabilities = client.call(dict(command='capabilities'))
        except AssertionError:
            response = client.records[-1]['response']
            if response.get('ok') is not False:
                raise
            precise_capabilities = {}
            report['precise_capabilities_unavailable'] = response
        report['precise_subdivision_available'] = supports_precise_subdivision(precise_capabilities)
        if report['precise_subdivision_available']:
            report.update(status='construction_passed_quality_pending',
                quality='unexecuted: run verify_precise_panel_quality.py on this candidate.native.json for two precise CC passes and the unchanged 2890-sample gate')
        else:
            report.update(status='construction_passed_quality_blocked',
                quality='unexecuted: precise subdivision unavailable; the unchanged 2890-sample gate requires subdivision first')
            report['subdivision_probe'] = rejected(client, dict(command='precise_apply', request_id='probe-precise-subdivision',
                expected_revision=inspect(client)['revision'], commands=[dict(command='operation', operation=dict(kind='subdivide', parameters=dict(faces=list(map(int, candidate['faces'])))))]))
        report['construction_preview_private'] = True
        checkpoint = folder / 'candidate.native.json'
        client.call(dict(command='precise_save', path=str(checkpoint)))
        client.call(dict(command='precise_load', path=str(checkpoint), expected_revision=inspect(client)['revision']))
        assert_precise_import(mesh(client), candidate)
        report['candidate_native_exact'] = True
        report['candidate_native_audits'] = native_audits(checkpoint)
        report['original_coarse_target_proof'] = original_coarse_proof(checkpoint)
        return report, candidate
    finally:
        save(folder / 'report.json', report)
        client.close()


def supports_precise_subdivision(capabilities):
    precise = capabilities.get('precise_geometry', {})
    return precise.get('subdivision') is True and 'subdivide' in precise.get('operations', [])


def compare_snapshots(reference, metal):
    try:
        assert_precise_import(reference, metal)
    except AssertionError as error:
        raise AssertionError('reference/Metal precise snapshot differs: ' + str(error)) from error
    return dict(exact=True, sha256=digest(reference), vertices=len(reference['vertices']), faces=len(reference['faces']))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--executor', choices=['reference', 'metal', 'both'], default='both')
    args = parser.parse_args()
    requested = args.out.resolve()
    assert requested.is_relative_to((ROOT / 'artifacts/local').resolve()), 'output must be fresh artifacts/local directory'
    folder = fresh_output(requested)
    fixture, program, hashes = frozen_inputs()
    binary = folder / 'mesh-cli'
    shutil.copy2(args.binary.resolve(), binary)
    report = dict(status='unexecuted', input_sha256=hashes, binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                  selected_source_faces=242, frozen_mouth_positions=45, physical_bands_per_mouth=9,
                  required_quality_samples=2890, optimization='paused', frozen_quality=quality_domains())
    try:
        snapshots = {}
        for name, is_reference in [('reference', True), ('metal', False)]:
            if args.executor in (name, 'both'):
                outcome, snapshot = run_backend(binary, folder / name, is_reference, fixture, program)
                report[name], snapshots[name] = outcome, snapshot
                report['status'] = outcome['status']
        if len(snapshots) == 2:
            report['snapshot_comparison'] = compare_snapshots(snapshots['reference'], snapshots['metal'])
            assert report['reference']['status'] == report['metal']['status']
        else:
            report['snapshot_comparison'] = dict(status='unexecuted', reason='one executor selected')
    finally:
        save(folder / 'report.json', report)
    if report['status'] != 'passed':
        raise SystemExit('Precise original-panel workflow remains incomplete: ' + report['status'] + '; see ' + str(folder / 'report.json'))


if __name__ == '__main__':
    main()
