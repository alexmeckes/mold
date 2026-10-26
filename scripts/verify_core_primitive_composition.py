#!/usr/bin/env python3
"""Retain bounded primitive-composition checks using an immutable supplied CLI.

CPU and GPU execution are explicit. Frozen fixtures and independent topology,
volume, attribute, recovery and parameter checks do not establish performance or
universal support for every operation on every topology.
"""
import argparse
import copy
import hashlib
import json
import math
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from verify_connected_bevels import canonical_mesh

FIXTURES = ROOT / 'docs/examples/core-primitive-composition'


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def audit(mesh, closed=None):
    """Derive incidence, winding, connectedness and signed volume from polygons."""
    vertices, edges, faces = (mesh[k] for k in ('vertices', 'edges', 'faces'))
    assert vertices and faces
    assert all(math.isfinite(x) for p in vertices.values() for x in p)
    incidence, graph, volume = {}, {v: set() for v in vertices}, 0.
    sizes = {}
    for face in faces.values():
        assert not face.get('hole_starts'), 'signed fan grader covers nonholed fixture polygons only'
        ids = [str(v) for v in face['vertices']]
        assert len(set(ids)) == len(ids) and len(ids) >= 3
        sizes[str(len(ids))] = sizes.get(str(len(ids)), 0) + 1
        assert len(face['corner_uvs']) == len(ids)
        for a, b in zip(ids, ids[1:] + ids[:1]):
            incidence.setdefault(tuple(sorted((a, b))), []).append((a, b))
            graph[a].add(b)
            graph[b].add(a)
        triangles = ([(0, 1, 3), (1, 2, 3)] if len(ids) == 4
                     and face.get('quad_diagonal') == 'one_three'
                     else [(0, i, i+1) for i in range(1, len(ids)-1)])
        # Signed polygon volume remains valid for planar concave polygons: a
        # signed fan integrates the oriented polygon without requiring a fill.
        for tri in triangles:
            a, b, c = [vertices[ids[i]] for i in tri]
            n = [b[1]*c[2]-b[2]*c[1], b[2]*c[0]-b[0]*c[2], b[0]*c[1]-b[1]*c[0]]
            volume += sum(x*y for x, y in zip(a, n))/6.
    assert len(incidence) == len(edges)
    assert set(incidence) == {tuple(sorted(str(v) for v in e['vertices'])) for e in edges.values()}
    assert all(len(uses) in (1, 2) for uses in incidence.values())
    assert all(uses[0] == uses[1][::-1] for uses in incidence.values() if len(uses) == 2)
    boundary = sum(len(uses) == 1 for uses in incidence.values())
    if closed is not None:
        assert (boundary == 0) == closed
    seen, todo = set(), [next(iter(vertices))]
    while todo:
        v = todo.pop()
        if v not in seen:
            seen.add(v)
            todo.extend(graph[v] - seen)
    assert len(seen) == len(vertices)
    if boundary == 0:
        assert volume > 0
    attributes = mesh.get('game_attributes', {})
    for channel in ('uv1', 'colors'):
        for owner, samples in attributes.get(channel, {}).items():
            assert owner in faces and len(samples) == len(faces[owner]['vertices'])
            assert all(math.isfinite(x) for sample in samples for x in sample)
    return dict(counts=[len(vertices), len(edges), len(faces)], boundary_edges=boundary,
                euler_characteristic=len(vertices)-len(edges)+len(faces), components=1,
                signed_volume=volume, face_sizes=sizes,
                channels={k: len(v) for k, v in attributes.items()})


def build(program, request_id='build', revision=0, replace=False):
    return dict(command='apply', request_id=request_id, expected_revision=revision,
                commands=[dict(command='replace_program' if replace else 'define_program', program=program)])


def check_final(mesh, expected):
    report = audit(mesh, expected['closed'])
    assert report['counts'] == expected['counts'], (report, expected)
    assert report['euler_characteristic'] == (2 if expected['closed'] else 0)
    if 'volume' in expected:
        assert abs(report['signed_volume']-expected['volume']) < 1e-6
    if 'volume_bounds' in expected:
        lo, hi = expected['volume_bounds']
        assert lo < report['signed_volume'] < hi
    if 'boundary_edges' in expected:
        assert report['boundary_edges'] == expected['boundary_edges']
    for channel in expected['channels']:
        assert set(mesh['game_attributes'][channel]) == set(mesh['faces'])
    if 'colors' in expected['channels']:
        assert all(sample == [.25, .5, .75, 1.] for values in mesh['game_attributes']['colors'].values() for sample in values)
    return report


def recover(client, folder, fixture, baseline):
    checkpoint = folder/'editable.native.json'
    client.call(dict(command='save', path=str(checkpoint)))
    request = dict(command='apply', request_id='regenerate', expected_revision=1,
                   commands=[dict(command='set_parameters', values=fixture['changed_parameters'])])
    preview = client.call(dict(request, command='prepare'))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='discard', token=preview['token']))
    client.call(request)
    changed = client.call(dict(command='get_mesh'))['mesh']
    assert audit(changed)['counts'] == audit(baseline)['counts']
    assert changed['vertices'] != baseline['vertices']
    assert client.call(request)['receipt']['replayed']
    bad = dict(command='apply', request_id='invalid-parameter', expected_revision=2,
               commands=[dict(command='set_parameters', values={next(iter(fixture['changed_parameters'])): 999.})])
    rejected = client.call(bad, ok=False)
    assert rejected['revision'] == 2 and client.call(dict(command='get_mesh'))['mesh'] == changed
    client.call(dict(command='undo', expected_revision=2))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='redo', expected_revision=3))
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    client.call(dict(command='load', expected_revision=4, path=str(checkpoint)))
    client.call(request)
    assert canonical_mesh(client.call(dict(command='get_mesh'))['mesh']) == canonical_mesh(changed)
    save(folder/'regenerated.mesh.json', changed)
    return dict(private_preview_discard=True, parameter_regeneration=True, replay=True,
                rejection_atomic=True, undo_redo=True, native_continuation=True), changed


def negative(client, fixture, baseline):
    program = copy.deepcopy(fixture['program'])
    if fixture['name'] == 'bridge-shell':
        program['steps'] = program['steps'][:-1] + fixture['negative_extension']
        needle, step = 'dimension-relative f32 placement bound', 'shell'
    elif fixture['name'] == 'concave-profile':
        program['steps'].append(dict(name='unsupported_concave_inset', action=dict(kind='edit',
            target=dict(source=dict(kind='output', step='solid', role='cap'), entity_kind='face', min_count=1, max_count=1),
            operation=dict(kind='inset', distance=.125))))
        needle, step = 'convex', 'unsupported_concave_inset'
    else:
        return None
    response = client.call(build(program, 'known-rejection', 1, True), ok=False)
    assert response['revision'] == 1
    assert response['diagnostic']['step'] == step
    assert needle in json.dumps(response)
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    return dict(atomic=True, expected_step=step, diagnostic=response['diagnostic'])


def rejected_original(response, mesh):
    """Keep the original acceptance gate unfulfilled and verify atomic rejection."""
    diagnostic = response['diagnostic']
    assert response['revision'] == 0 and not mesh['vertices'] and not mesh['faces'] and not mesh['edges']
    assert diagnostic['step'] == 'bevel' and diagnostic['code'] == 'program_failed'
    assert diagnostic['cause']['code'] == 'unsupported_operation'
    assert 'protected seam/crease' in diagnostic['cause']['condition']
    return dict(status='rejected', acceptance_complete=False, revision=0,
                error=response['error'], diagnostic=diagnostic, atomic=True,
                rejection_signature=dict(step=diagnostic['step'], code=diagnostic['code'],
                                         cause_code=diagnostic['cause']['code']))


def run_case(binary, output, reference, fixture, expected, record_original_rejection=False):
    output.mkdir()
    snapshots, stages = {}, {}
    # Prefixes retain exact stage geometry and expose the mixed shell source.
    for index in range(1, len(fixture['program']['steps'])+1):
        stage = fixture['program']['steps'][index-1]['name']
        folder = output/f'{index:02d}-{stage}'
        folder.mkdir()
        client = Client(binary, folder, reference, response_timeout=120)
        try:
            caps = client.call(dict(command='capabilities'))
            assert (caps['backend'] == 'explicit-reference') == reference
            if not reference:
                assert caps['adapter']
            if index == 1:
                client.call(dict(command='schema'))
                for operation in ('inset', 'inset_region', 'extrude', 'extrude_profile', 'bevel_edges', 'curved_bridge', 'inset_curved_region', 'extrude_curved_region', 'variable_shell', 'extrude_normal_region'):
                    client.call(dict(command='describe_operation', operation=operation))
            program = copy.deepcopy(fixture['program'])
            program['steps'] = program['steps'][:index]
            request = build(program)
            if record_original_rejection and fixture['name'] == 'planar-box' and stage == 'bevel':
                # Execute the complete unchanged authored program, not a prefix
                # adjusted to pass; original final invariants remain unfulfilled.
                response = client.call(build(fixture['program']), ok=False)
                mesh = client.call(dict(command='get_mesh'))['mesh']
                rejection = rejected_original(response, mesh)
                save(folder/'rejected.mesh.json', mesh)
                return dict(backend=caps['backend'], adapter=caps['adapter'], stages=stages,
                            **rejection), snapshots, None
            preview = client.call(dict(request, command='prepare'))
            assert not client.call(dict(command='get_mesh'))['mesh']['faces']
            client.call(dict(command='commit', token=preview['token']))
            assert client.call(request)['receipt']['replayed']
            mesh = client.call(dict(command='get_mesh'))['mesh']
            # Bridge construction temporarily has two disconnected sheets.
            if fixture['name'] != 'bridge-shell' or index >= 4:
                stages[stage] = audit(mesh)
            else:
                stages[stage] = dict(counts=[len(mesh[k]) for k in ('vertices','edges','faces')])
            if fixture['name'] == 'curved-sheet' and stage == 'mixed':
                assert stages[stage]['face_sizes'] == {'3': 2, '4': 19}
                assert len({p[2] for p in mesh['vertices'].values()}) > 2
            snapshots[stage] = mesh
            save(folder/'mesh.json', mesh)
            if index == len(fixture['program']['steps']):
                final = check_final(mesh, expected)
                rejection = negative(client, fixture, mesh)
                client.call(dict(command='view', path=str(folder/'viewer.html')))
                client.call(dict(command='export_glb', path=str(folder/'model.glb')))
                recovery, changed = recover(client, folder, fixture, mesh)
                snapshots['regenerated'] = changed
                glb = (folder/'model.glb').read_bytes()
        finally:
            client.close()
    return dict(backend=caps['backend'], adapter=caps['adapter'], stages=stages,
                final=final, negative=rejection, recovery=recovery), snapshots, glb


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--mode', choices=['reference', 'gpu', 'both'], default='both')
    parser.add_argument('--baseline', action='store_true', help='retain failures without claiming acceptance')
    parser.add_argument('--expect-protected-seam-rejection', action='store_true',
                        help='reproduce the historical pre-seam-bevel partial acceptance check')
    args = parser.parse_args()
    output = fresh_output(args.out)
    binary = args.binary.resolve()
    binary_hash, driver_hash = sha256(binary), sha256(Path(__file__))
    manifest = json.loads((FIXTURES/'manifest.json').read_text())
    fixtures = {}
    for name, expected in manifest['fixtures'].items():
        path = FIXTURES/(name+'.json')
        assert sha256(path) == expected['sha256'], name
        fixtures[name] = json.loads(path.read_text())
    save(output/'frozen-manifest.json', manifest)
    modes = ['reference', 'gpu'] if args.mode == 'both' else [args.mode]
    reports, results = {}, {}
    for mode in modes:
        (output/mode).mkdir()
        reports[mode], results[mode] = {}, {}
        for name, fixture in fixtures.items():
            try:
                report, meshes, glb = run_case(binary, output/mode/name, mode == 'reference', fixture, manifest['fixtures'][name],
                    args.expect_protected_seam_rejection and not args.baseline)
                reports[mode][name] = dict(status=report.pop('status', 'passed'), **report)
                results[mode][name] = (meshes, glb)
            except (AssertionError, RuntimeError, TimeoutError) as error:
                reports[mode][name] = dict(status='failed', error=str(error))
                if not args.baseline:
                    save(output/'failure.json', dict(mode=mode, fixture=name, error=str(error)))
                    raise
            print(f'{mode}: {name}: {reports[mode][name]["status"]}', flush=True)
    if args.mode == 'both' and not args.baseline:
        assert results['reference'] == results['gpu']
        for name in fixtures:
            a, b = reports['reference'][name], reports['gpu'][name]
            assert a['status'] == b['status']
            if a['status'] == 'rejected':
                assert a['rejection_signature'] == b['rejection_signature']
    assert sha256(binary) == binary_hash and sha256(Path(__file__)) == driver_hash
    for name, expected in manifest['fixtures'].items():
        assert sha256(FIXTURES/(name+'.json')) == expected['sha256']
    rejected = [dict(mode=mode, fixture=name) for mode, cases in reports.items()
                for name, report in cases.items() if report['status'] == 'rejected']
    status = 'baseline-recorded' if args.baseline else ('partial' if rejected else 'passed')
    save(output/'summary.json', dict(status=status, binary_sha256=binary_hash,
         driver_sha256=driver_hash, frozen_fixtures=manifest, acceptance_complete=not args.baseline and not rejected,
         rejected_original_cases=rejected,
         exact_stage_mesh_and_glb_equality=args.mode == 'both' and not args.baseline, reports=reports))
    print(json.dumps(dict(status=status, output=str(output))))


if __name__ == '__main__':
    main()
