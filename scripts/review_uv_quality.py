"""Assess and repair an equal-area stretched UV panel under one frozen policy.

Rust owns measurements and acceptance. Python orchestrates named edits, compares
unchanged geometry, and retains a fresh CPU reference record. No visual claim.
"""
import argparse
import copy
from pathlib import Path
import tempfile

from review_attribute_quality import ROOT, digest, write_json, assert_polymesh_f32_exact
from mesh import assess_uv_quality
from mesh_kernel import Client

OPTIONS = {'channel': 0, 'texture_size': [1024, 1024], 'hotspot_limit': 16,
           'limits': {'maximum_anisotropy': 1.05, 'minimum_texels_per_unit': 500,
                      'maximum_texels_per_unit': 520, 'maximum_density_ratio': 1.01,
                      'maximum_overlap_pairs': 0, 'maximum_degenerate_triangles': 0,
                      'maximum_mirrored_triangles': 0, 'maximum_out_of_tile_charts': 0}}


def project(u, v):
    return {'command': 'apply_to_selection', 'name': 'panel',
            'operation': {'kind': 'game', 'edit': {'kind': 'project_uv', 'channel': 0,
                'projection': {'kind': 'planar', 'origin': [-1, -1, 0], 'u': u, 'v': v}}}}


def assess_unchanged(client, out, label):
    before = client.inspect()
    mesh = client.call({'command': 'get_mesh'})['mesh']
    history = client.call({'command': 'history'})
    request = {'command': 'assess_uv_quality', 'expected_revision': client.revision,
               'selection': 'panel', 'options': OPTIONS}
    write_json(out / f'{label}-request.json', request)
    response = assess_uv_quality(client, 'panel', OPTIONS, expected_revision=client.revision)
    write_json(out / f'{label}-result.json', response)
    if client.inspect() != before or client.call({'command': 'history'}) != history:
        raise RuntimeError('UV assessment changed document state/history')
    assert_polymesh_f32_exact(mesh, client.call({'command': 'get_mesh'})['mesh'])
    return response


def geometry_without_uv0(mesh):
    result = copy.deepcopy(mesh)
    for face in result['faces'].values():
        face.pop('corner_uvs')
    return result


def review(out, binary):
    commands = [
        {'command': 'operation', 'operation': {'kind': 'primitive',
            'parameters': {'kind': 'plane', 'size': [2, 2]}}, 'output_prefix': 'base'},
        {'command': 'select_output', 'name': 'panel', 'role': 'base.faces'},
        project([1, 0, 0], [0, 0.25, 0]),
    ]
    record = {'executor': 'mesh-cli --reference; cpu-uv-quality',
              'binary_sha256': digest(binary), 'options': OPTIONS,
              'build_commands': commands, 'visual': 'not reviewed',
              'performance': 'not measured'}
    with Client(binary, reference=True, timeout=300) as client:
        client.inspect()
        built = client.apply(commands, request_id='stretched-uv-panel')
        write_json(out / 'build-result.json', built)
        region = client.call({'command': 'extract_region', 'selection': 'panel', 'cap': 'open'})
        if len(region['mesh']['faces']) != 1:
            raise RuntimeError('Named panel selection must contain exactly one face')
        initial_mesh = client.call({'command': 'get_mesh'})['mesh']
        write_json(out / 'before.json', initial_mesh)
        before = assess_unchanged(client, out, 'before')
        checks = {c['metric']: c for c in before['report']['checks']}
        failures = {name for name, check in checks.items() if not check['passed']}
        if (before['report']['passed'] or failures != {
                'maximum_anisotropy', 'maximum_out_of_tile_charts'}
                or before['report']['anisotropy_max'] != 4
                or before['report']['density_min'] != 512
                or before['report']['density_max'] != 512):
            raise RuntimeError('Authored stretched fixture did not show the expected UV defects')
        repair = project([0.5, 0, 0], [0, 0.5, 0])
        record['repair_command'] = repair
        write_json(out / 'repair-result.json', client.apply([repair], request_id='repair-panel-uv'))
        final_mesh = client.call({'command': 'get_mesh'})['mesh']
        write_json(out / 'after.json', final_mesh)
        if geometry_without_uv0(initial_mesh) != geometry_without_uv0(final_mesh):
            raise RuntimeError('UV projection changed geometry or other attributes')
        after = assess_unchanged(client, out, 'after')
        if (not after['report']['passed'] or after['report']['anisotropy_max'] != 1
                or after['report']['density_min'] != 512 or after['report']['density_max'] != 512
                or after['report']['witnesses']):
            raise RuntimeError('Repaired panel failed the unchanged UV policy')
        checkpoint = out / 'panel.mesh.json'
        client.save_current(checkpoint)
        client.call({'command': 'load', 'expected_revision': client.revision, 'path': str(checkpoint)})
        record['native_roundtrip_exact'] = assert_polymesh_f32_exact(
            final_mesh, client.call({'command': 'get_mesh'})['mesh'])
        reopened = assess_unchanged(client, out, 'reopened')
        if reopened['report'] != after['report']:
            raise RuntimeError('UV policy report changed after native reopening')
        record.update(before=before, after=after, reopened_report_exact=True,
                      assessments_read_only=True, geometry_and_other_attributes_unchanged=True,
                      policy_unchanged=True)
    write_json(out / 'summary.json', record)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    args = parser.parse_args()
    local = ROOT / 'artifacts/local'
    local.mkdir(exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix='uv-quality-policy-', dir=local))
    print(out, flush=True)
    review(out, args.binary.resolve(strict=True))


if __name__ == '__main__':
    main()
