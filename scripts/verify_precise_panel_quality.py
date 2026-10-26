#!/usr/bin/env python3
"""Evaluate the unchanged original 2890-sample gate after one precise CC pass.

The immutable original candidate is loaded through native replay validation.
A second precise CC pass adds evidence and cannot replace the first-pass gate.
This is a surface-quality test, separate from construction/storage acceptance.
"""
import argparse
import copy
import struct
import hashlib
import json
import math
import shutil
from pathlib import Path
from check import Client, ROOT, fresh_output, save
from dimensional_junction_oracles import joint_quality
from full_profile_junction_oracles import frozen_targets, measure_frozen
from verify_full_profile_junctions import read
from verify_modeling_composition import load_program
from verify_authored_path_finishing import capabilities
from verify_precise_dimensional_panel import (
    RETAINED_WORKFLOW, frozen_inputs, original_coarse_proof, widened_legacy_source,
    assert_precise_import, candidate_preservation, inspect, mesh, compare_snapshots, digest, exact_payload)


def canonical_parameter_payload(parameters):
    # Background is a typed legacy PolyMesh: decimal serialization may use short
    # f32 forms. Compare its stored f32 bits; authored f64 controls stay untouched.
    def stored_f32(value):
        if isinstance(value, float):
            return struct.unpack('<f', struct.pack('<f', value))[0]
        if isinstance(value, list):
            return [stored_f32(item) for item in value]
        if isinstance(value, dict):
            return {key: stored_f32(item) for key, item in value.items()}
        return value
    canonical = copy.deepcopy(parameters)
    if canonical.get('background'):
        canonical['background']['mesh'] = stored_f32(canonical['background']['mesh'])
    return canonical


def verify_authored_parameters(native, fixture):
    parameters = [command['operation']['params'] for entry in native['payload']['history']
                  for command in entry['commands']
                  if command.get('operation', {}).get('kind') == 'dimensional_profile_junction']
    assert len(parameters) == 1, 'quality input must retain one original dimensional construction'
    actual, expected = canonical_parameter_payload(parameters[0]), canonical_parameter_payload(fixture['params'])
    assert exact_payload(actual, expected), 'original authored dimensional parameter bits changed'
    return digest(actual)


def subdivision_request(candidate, revision, level):
    count = len(candidate['faces'])
    assert count > 0 and all(len(face['vertices']) == 4 for face in candidate['faces'].values())
    target = dict(source=(dict(kind='named', name='whole_precise_component') if level == 1 else
                         dict(kind='output', step='cc1', role='quads')),
                  entity_kind='face', min_count=count, max_count=count)
    commands = []
    if level == 1:
        commands.append(dict(command='set_selection', name='whole_precise_component',
            selection=dict(entities=[dict(kind='face', id=int(face)) for face in sorted(candidate['faces'], key=int)])))
    commands.append(dict(command='apply_to_target', target=target, operation=dict(kind='subdivide'), output_prefix='cc' + str(level)))
    return dict(command='precise_apply', request_id='precise-quality-cc' + str(level),
                expected_revision=revision, commands=commands)


def quality_inputs():
    targets = frozen_targets(
        load_program(RETAINED_WORKFLOW / 'authored-surface-paths.jsonl'),
        load_program(RETAINED_WORKFLOW / 'authored-path-finishing.jsonl'),
        read(RETAINED_WORKFLOW / 'reference/legacy-cage/model.mesh.json.gz'),
        read(RETAINED_WORKFLOW / 'reference/source/model.mesh.json.gz'))
    domains = [region for region, _ in targets]
    assert len(domains) == 10 and sum(r['nx'] * r['ny'] for r in domains) == 2890
    return targets, domains


def target_catalog(targets):
    catalog = []
    for region, target in targets:
        dx = (region['x_max'] - region['x_min']) / (region['nx'] - 1)
        dy = (region['y_max'] - region['y_min']) / (region['ny'] - 1)
        samples = []
        for j in range(region['ny']):
            y = region['y_min'] + j * dy
            for i in range(region['nx']):
                x = region['x_min'] + i * dx
                height = target(x, y)
                assert math.isfinite(height)
                samples.append([x, y, height])
        catalog.append(dict(region=region, samples=samples))
    return catalog


def summarize_quality(original, additional):
    assert original['status'] in ('passed', 'failed') and additional['status'] in ('passed', 'failed')
    return dict(status='passed' if original['status'] == 'passed' else 'quality_failed',
                original_quality=original, additional_cc2_quality=additional, primary_gate_cc_passes=1)


def run(binary, folder, candidate_native, fixture, targets, baseline):
    folder.mkdir()
    reference = folder.name == 'reference'
    client = Client(binary, folder, reference, response_timeout=1800, recording_mode='jsonl')
    report = dict(status='unexecuted', stage='native_load', required_original_cc_passes=1, additional_cc_passes=1, required_quality_samples=2890)
    snapshots = {}
    try:
        report['executor'] = capabilities(client, reference)
        if not reference:
            assert 'metal' in json.dumps(report['executor']['adapter']).lower()
        client.call(dict(command='precise_load', path=str(candidate_native), expected_revision=0))
        candidate = mesh(client)
        native_content = read(candidate_native)['payload']['content']['mesh']
        assert_precise_import(candidate, native_content)
        snapshots['cage'] = candidate
        report['candidate_preservation'] = candidate_preservation(
            widened_legacy_source(fixture['source']), fixture['source'], candidate, fixture)
        assert len(candidate['faces']) > 242, 'quality must subdivide the whole candidate, not only the original patch'
        report['whole_cage_faces'] = len(candidate['faces'])
        for level in (1, 2):
            report['stage'] = 'precise_cc_' + str(level)
            before = candidate
            request = subdivision_request(before, inspect(client)['revision'], level)
            try:
                receipt = client.call(request)
            except AssertionError:
                response = client.records[-1]['response']
                if response.get('ok') is not False:
                    raise
                assert_precise_import(mesh(client), before)
                assert inspect(client)['revision'] == request['expected_revision']
                report.update(status='subdivision_rejected', rejection_atomic=True, rejection=response)
                return report, snapshots
            candidate = mesh(client)
            assert len(candidate['faces']) == 4 * len(before['faces'])
            assert all(len(face['vertices']) == 4 for face in candidate['faces'].values())
            snapshots['cc' + str(level)] = candidate
            report['cc' + str(level)] = dict(faces=len(candidate['faces']), vertices=len(candidate['vertices']),
                backend=receipt['receipt']['backend'], whole_component_target_count=len(before['faces']))
            report['stage'] = ('original_quality_gate' if level == 1 else 'additional_cc2_quality')
            measured = measure_frozen(candidate, targets)
            assert measured['coverage'] == dict(required=2890, covered=2890, removed_samples=0)
            save(folder / ('cc' + str(level) + '-quality.json'), measured)
            report['cc' + str(level)]['quality'] = joint_quality(baseline, measured)
        report.update(summarize_quality(report['cc1']['quality'], report['cc2']['quality']))
        report['stage'] = 'complete'
        return report, snapshots
    finally:
        for name, snapshot in snapshots.items():
            save(folder / (name + '.mesh.json'), snapshot)
        save(folder / 'report.json', report)
        client.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--candidate', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    assert args.out.resolve().is_relative_to((ROOT / 'artifacts/local').resolve())
    folder = fresh_output(args.out)
    fixture, _, input_hashes = frozen_inputs()
    candidate_native = args.candidate.resolve()
    original_coarse = original_coarse_proof(candidate_native)
    # Native initial source identity is checked independently before API replay.
    native_input = read(candidate_native)
    assert_precise_import(native_input['payload']['initial']['mesh'], widened_legacy_source(fixture['source']))
    parameters_hash = verify_authored_parameters(native_input, fixture)
    binary = folder / 'mesh-cli'
    shutil.copy2(args.binary.resolve(), binary)
    targets, domains = quality_inputs()
    catalog = target_catalog(targets)
    assert sum(len(row['samples']) for row in catalog) == 2890
    save(folder / 'frozen-quality-targets.json', catalog)
    baseline = measure_frozen(read(RETAINED_WORKFLOW / 'reference/quality_transitioned/model.mesh.json.gz'), targets)
    save(folder / 'baseline-quality.json', baseline)
    report = dict(status='unexecuted', candidate_native_sha256=hashlib.sha256(candidate_native.read_bytes()).hexdigest(),
        binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(), input_sha256=input_hashes,
        original_authored_parameters_sha256=parameters_hash, original_coarse_target_proof=original_coarse, frozen_quality_targets_sha256=digest(catalog), quality_domains=domains, quality_domains_sha256=digest(domains),
        required_samples=2890, required_original_precise_cc_passes=1, additional_precise_cc_passes=1,
        acceptance_pass='cc1', additional_cc2_cannot_replace_original_gate=True, target_definition='unchanged retained original recipes and meshes', optimization='paused')
    try:
        snapshots = {}
        for executor in ('reference', 'metal'):
            outcome, snapshots[executor] = run(binary, folder / executor, candidate_native, fixture, targets, baseline)
            report[executor] = outcome
        assert report['reference']['status'] == report['metal']['status']
        assert snapshots['reference'].keys() == snapshots['metal'].keys()
        report['snapshot_comparisons'] = {name: compare_snapshots(value, snapshots['metal'][name])
            for name, value in snapshots['reference'].items()}
        report['status'] = report['reference']['status']
    finally:
        save(folder / 'report.json', report)
    if report['status'] != 'passed':
        raise SystemExit('Original precise quality remains incomplete: ' + report['status'])


if __name__ == '__main__':
    main()
