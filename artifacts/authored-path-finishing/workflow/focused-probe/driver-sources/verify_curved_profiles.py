#!/usr/bin/env python3
"""Check curved receiver profiles, recovery, dimensional controls and GPU parity."""
import argparse
import copy
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path

from check import ROOT, Client, fresh_output, save
from curved_profile_metrics import compare, hermite
from verify_connected_bevels import canonical_mesh, refs
from verify_curved_modeling import connectivity
from verify_quad_bevel_routes import inspect_mesh, inspect_subdivision
from verify_quad_profile_graph import prefix
from verify_quad_profile_network import flat_checks, shell_geometry, bend_geometry


def load_program(path):
    requests = [json.loads(line) for line in path.read_text().splitlines() if line.strip()]
    return next(r['commands'][0]['program'] for r in requests if r.get('command') == 'apply')


def flat_subdivision(program, last, count=None):
    result = prefix(program, last)
    if count is None:
        count = next(s['action']['target']['min_count'] for s in program['steps'] if s['name'] == 'armor')
    result['steps'].append(dict(name='flat_smooth', action=dict(kind='edit', target=dict(
        source=dict(kind='query', query=dict(kind='face_bounds', min=[-100]*3, max=[100]*3, mode='contained')),
        entity_kind='face', min_count=count, max_count=count), operation=dict(kind='subdivide'))))
    return result


def diagnostic_surface(program):
    """Evaluate the same authored profile on the original open XY sheet."""
    result = prefix(program, 'rib')
    result['steps'] = [s for s in result['steps'] if s['name'] not in ('armor', 'rib_patch_planar')]
    rib = next(s['action'] for s in result['steps'] if s['name'] == 'rib')
    for target in [rib['target'], rib['operation']['graph']]:
        target['source']['query']['min'][2] = -.001
        target['source']['query']['max'][2] = .001
    return result


def curved_checks(client, mesh):
    roles = {name:refs(client, 'rib.'+name) for name in (
        'tapers', 'end_blend_rows', 'end_blend_core', 'end_row_0', 'vertices.cap_poles', 'vertices.profile_1')}
    assert len(roles['end_row_0']) == 20
    assert set(roles['end_row_0']) == set(roles['end_blend_rows'])
    assert len(roles['end_blend_core']) == 12
    assert set(roles['end_blend_rows']).isdisjoint(roles['end_blend_core'])
    assert set(roles['tapers']) == set(roles['end_blend_rows']) | set(roles['end_blend_core'])
    assert len(roles['vertices.cap_poles']) == 4
    for v in roles['vertices.cap_poles']:
        assert sum(int(v) in e['vertices'] for e in mesh['edges'].values()) == 3
    taper_vertices = {v for f in roles['tapers'] for v in mesh['faces'][f]['vertices']}
    max_error = 0.
    for v in taper_vertices:
        x, y, z = mesh['vertices'][str(v)]
        assert abs(x) <= .25
        distance = max(y+1.875, -2.875-y, 0.)
        expected = .25*hermite(distance/.25, 0., 0.)
        max_error = max(max_error, abs(z-expected))
    assert max_error < 2e-7
    wall_samples = [mesh['vertices'][v] for v in roles['vertices.profile_1']
                    if -2.875 <= mesh['vertices'][v][1] <= -1.875]
    assert wall_samples
    assert all(abs(abs(x)-.28125) < 1e-7 and abs(z-.1875) < 1e-7 for x, _, z in wall_samples)
    return dict(taper_vertex_count=len(taper_vertices), independent_hermite_max_error=max_error,
                independent_physical_wall_samples=wall_samples, cap_floor_row_faces=20,
                inner_core_faces=12, controlled_valence_three_poles=4)


def recovery(client, out, program, baseline):
    # Checkpoint before repeated final-resolution edits to respect native size bounds.
    path = out/'editable.native.json'
    client.call(dict(command='save', path=str(path)))
    request = dict(command='apply', request_id='regenerate', expected_revision=1,
                   commands=[dict(command='set_parameters', values={'end_pole':.5})])
    preview = client.call(dict(request, command='prepare'))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='discard', token=preview['token']))
    client.call(request)
    changed = client.call(dict(command='get_mesh'))['mesh']
    assert connectivity(changed) == connectivity(baseline)
    assert sorted(changed['vertices'].values()) != sorted(baseline['vertices'].values())
    failed = client.call(dict(command='apply', request_id='reject', expected_revision=2,
        commands=[dict(command='set_parameters', values={'end_pole':.9})]), ok=False)
    assert failed['revision'] == 2
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    invalid = copy.deepcopy(program)
    step = next(s for s in invalid['steps'] if s['name'] == 'rib')
    step['action']['operation']['params']['end_blend']['row_spacing'] = [.5, .25]
    failed = client.call(dict(command='prepare', request_id='invalid-rows', expected_revision=2,
        commands=[dict(command='replace_program', program=invalid)]), ok=False)
    assert failed['revision'] == 2 and failed['diagnostic']['step'] == 'rib'
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    client.call(dict(command='undo', expected_revision=2))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='redo', expected_revision=3))
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    client.call(dict(command='load', expected_revision=4, path=str(path)))
    client.call(request)
    assert canonical_mesh(client.call(dict(command='get_mesh'))['mesh']) == canonical_mesh(changed)
    return dict(private_preview_discard=True, actual_geometry_regeneration=True,
                parameter_rejection_atomic=True, invalid_rows_prepare_atomic=True,
                undo_redo=True, native_continuation=True, native_checkpoint_history='baseline only'), changed


def run(binary, out, reference, program, baseline):
    out.mkdir()
    meshes, exports, reports = {}, {}, {}
    diagnostic = diagnostic_surface(program)
    stages = [('source', 'colors'), ('flat_cage', 'rib'), ('flat_subdivision', 'rib'),
              ('baseline_flat_subdivision', 'fair_lower'), ('shell_source', 'crisp_rails'),
              ('shell', 'armor'), ('raised_body', 'rib'), ('centered', 'center'),
              ('cage', 'curvature'), ('subdivision', 'finish')]
    rib_positions = None
    for stage, last in stages:
        folder = out/stage
        folder.mkdir()
        client = Client(binary, folder, reference, response_timeout=600)
        try:
            capabilities = client.call(dict(command='capabilities'))
            assert (capabilities['backend'] == 'explicit-reference') == reference
            if not reference:
                assert capabilities['adapter']
            if stage == 'baseline_flat_subdivision':
                control = flat_subdivision(baseline, last)
            elif stage == 'flat_subdivision':
                control = flat_subdivision(diagnostic, last, 498)
            elif stage == 'flat_cage':
                control = diagnostic
            else:
                control = prefix(program, last)
            request = dict(command='apply', request_id='build', expected_revision=0,
                           commands=[dict(command='define_program', program=control)])
            preview = client.call(dict(request, command='prepare'))
            assert not client.call(dict(command='get_mesh'))['mesh']['faces']
            client.call(dict(command='commit', token=preview['token']))
            assert client.call(request)['receipt']['replayed']
            mesh = client.call(dict(command='get_mesh'))['mesh']
            meshes[stage] = mesh
            reports[stage] = inspect_mesh(mesh, stage in ('shell', 'raised_body', 'centered', 'cage', 'subdivision'))
            if stage == 'flat_cage':
                reports[stage].update(flat_checks(client, meshes['source'], mesh))
                reports[stage]['curved_profile'] = curved_checks(client, mesh)
                rib_vertices = {v for f in refs(client, 'rib.faces') for v in mesh['faces'][f]['vertices']}
                rib_positions = sorted(mesh['vertices'][str(v)] for v in rib_vertices)
            if stage == 'raised_body':
                rib_vertices = {v for f in refs(client, 'rib.faces') for v in mesh['faces'][f]['vertices']}
                actual = sorted(mesh['vertices'][str(v)] for v in rib_vertices)
                expected = [[x, y, z+.03125] for x, y, z in rib_positions]
                assert len(actual) == len(expected)
                maximum = max(abs(a-b) for p, q in zip(actual, expected) for a, b in zip(p, q))
                assert maximum < 2e-7
                retained = 0
                for f, face in meshes['shell']['faces'].items():
                    if f in mesh['faces']:
                        assert mesh['faces'][f] == face
                        for v in face['vertices']:
                            assert mesh['vertices'][str(v)] == meshes['shell']['vertices'][str(v)]
                        retained += 1
                assert retained == len(meshes['shell']['faces'])-16
                reports[stage]['raised_rib'] = dict(outer_source_plane=.03125,
                    independent_profile_translation_max_error=maximum, exact_retained_shell_faces=retained,
                    construction='solid raised rib on pre-shelled body; not uniform-thickness formed rib')
            if stage == 'shell':
                reports[stage].update(shell_geometry(meshes['shell_source'], mesh,
                    reports['shell_source'], .0625, 'centered'))
            if stage == 'cage':
                assert connectivity(mesh) == connectivity(meshes['centered'])
                reports[stage]['independent_bend'] = bend_geometry(meshes['centered'], mesh, program)
            if stage == 'subdivision':
                inspect_subdivision(meshes['cage'], mesh)
            save(folder/'mesh.json', mesh)
            client.call(dict(command='view', path=str(folder/'viewer.html')))
            client.call(dict(command='export_glb', path=str(folder/'model.glb')))
            exports[stage] = (folder/'model.glb').read_bytes()
            if stage in ('flat_cage', 'subdivision'):
                reports[stage]['recovery'], changed = recovery(client, folder, control, mesh)
                meshes[stage+'_regenerated'] = changed
                save(folder/'regenerated.mesh.json', changed)
            print(f'{out.name}: {stage} verified', flush=True)
        finally:
            client.close()
    quality = compare(meshes['baseline_flat_subdivision'], meshes['flat_subdivision'])
    save(out/'surface-comparison.json', quality)
    report = dict(backend=capabilities['backend'], adapter=capabilities['adapter'], stages=reports,
                  surface_comparison=quality,
                  construction_order='legacy channel, channel creases, normal base shell, solid curved rib on outer patch, center, rigid orientation, bend, finite subdivision',
                  limitations='single straight tapered curved rib; finite polygon samples and subdivision; no performance claim')
    save(out/'report.json', report)
    return meshes, exports, report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode', choices=['reference', 'gpu', 'both'], default='both')
    args = parser.parse_args()
    output = fresh_output(args.out)
    digest = hashlib.sha256(args.binary.read_bytes()).hexdigest()
    path = ROOT/'docs/examples/curved-profile-receiver.jsonl'
    original = path.read_text()
    (output/'program.jsonl').write_text(original)
    program = load_program(path)
    baseline_path = ROOT/'docs/examples/transition-receiver.jsonl'
    baseline = load_program(baseline_path)
    modes = ['reference', 'gpu'] if args.mode == 'both' else [args.mode]
    with ThreadPoolExecutor(max_workers=len(modes)) as pool:
        pending = {mode:pool.submit(run, args.binary.resolve(), output/mode, mode == 'reference', program, baseline)
                   for mode in modes}
        results = {mode:future.result() for mode, future in pending.items()}
    if args.mode == 'both':
        assert results['reference'][0] == results['gpu'][0]
        assert results['reference'][1] == results['gpu'][1]
    assert hashlib.sha256(args.binary.read_bytes()).hexdigest() == digest
    assert path.read_text() == original
    save(output/'summary.json', dict(status='passed', binary_sha256=digest,
        program_sha256=hashlib.sha256(original.encode()).hexdigest(),
        baseline_program_sha256=hashlib.sha256(baseline_path.read_bytes()).hexdigest(),
        mesh_snapshots_per_executor=len(next(iter(results.values()))[0]),
        glb_snapshots_per_executor=len(next(iter(results.values()))[1]),
        exact_stage_mesh_and_glb_equality=args.mode == 'both', reports={k:v[2] for k, v in results.items()}))
    print(json.dumps(dict(status='passed', output=str(output))))


if __name__ == '__main__':
    main()
