#!/usr/bin/env python3
"""Verify one connected shoulder guard on explicit reference and/or actual GPU.

Uses fresh ignored output; no benchmark or analytic-surface claims. The mixed cage
is triangulated by variable_shell before Catmull-Clark subdivision.
"""
import argparse
import copy
import hashlib
import json
import math
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from verify_curved_modeling import connectivity


def grade(mesh, expected, closed):
    vertices, edges, faces = (mesh[k] for k in ('vertices', 'edges', 'faces'))
    assert tuple(map(len, (vertices, edges, faces))) == expected
    incidence, graph, volume = {}, {v: set() for v in vertices}, 0.
    for face in faces.values():
        ids = [str(v) for v in face['vertices']]
        assert len(set(ids)) == len(ids) and len(ids) in (3, 4)
        assert face['material'] == 3 and len(face['corner_uvs']) == len(ids)
        for a, b in zip(ids, ids[1:] + ids[:1]):
            incidence.setdefault(tuple(sorted((a, b))), []).append((a, b))
            graph[a].add(b)
            graph[b].add(a)
        triangles = [(0, 1, 2)] if len(ids) == 3 else (
            [(0, 1, 3), (1, 2, 3)] if face.get('quad_diagonal') == 'one_three'
            else [(0, 1, 2), (0, 2, 3)])
        for t in triangles:
            a, b, c = [vertices[ids[i]] for i in t]
            u, v = ([p[k] - a[k] for k in range(3)] for p in (b, c))
            n = [u[1]*v[2]-u[2]*v[1], u[2]*v[0]-u[0]*v[2], u[0]*v[1]-u[1]*v[0]]
            assert math.sqrt(sum(x*x for x in n)) > 1e-10
            volume += sum(a[k]*n[k] for k in range(3))/6
    assert len(incidence) == len(edges)
    assert {tuple(sorted(str(v) for v in e['vertices'])) for e in edges.values()} == set(incidence)
    assert all(len(uses) in (1, 2) for uses in incidence.values())
    assert all(uses[0] == uses[1][::-1] for uses in incidence.values() if len(uses) == 2)
    boundary = sum(len(uses) == 1 for uses in incidence.values())
    assert (boundary == 0) == closed
    seen, todo = set(), [next(iter(vertices))]
    while todo:
        v = todo.pop()
        if v not in seen:
            seen.add(v)
            todo.extend(graph[v] - seen)
    assert len(seen) == len(vertices)
    assert len(vertices)-len(edges)+len(faces) == (2 if closed else 1)
    assert all(math.isfinite(x) for p in vertices.values() for x in p)
    if closed:
        assert 1. < volume < 20., volume
    return dict(vertices=len(vertices), edges=len(edges), faces=len(faces),
                components=1, boundary_edges=boundary, signed_volume=volume if closed else None)


def shell_offset(cage, shell, thickness):
    """Independently recover area-weighted normal offsets and match both skins."""
    normals = {v: [0., 0., 0.] for v in cage['vertices']}
    for face in cage['faces'].values():
        ids = [str(v) for v in face['vertices']]
        triangles = [(0, 1, 2)] if len(ids) == 3 else (
            [(0, 1, 3), (1, 2, 3)] if face.get('quad_diagonal') == 'one_three'
            else [(0, 1, 2), (0, 2, 3)])
        for tri in triangles:
            keys = [ids[i] for i in tri]
            a, b, c = [cage['vertices'][v] for v in keys]
            u, v = ([p[k] - a[k] for k in range(3)] for p in (b, c))
            n = [u[1]*v[2]-u[2]*v[1], u[2]*v[0]-u[0]*v[2], u[0]*v[1]-u[1]*v[0]]
            for key in keys:
                normals[key] = [a + b for a, b in zip(normals[key], n)]
    expected = []
    for key, position in cage['vertices'].items():
        n = normals[key]
        length = math.sqrt(sum(x*x for x in n))
        expected.extend([position, [a-thickness*b/length for a, b in zip(position, n)]])
    unused, worst = set(shell['vertices']), 0.
    for position in expected:
        error, key = min((max(abs(a-b) for a, b in zip(position, shell['vertices'][v])), v)
                         for v in unused)
        assert error <= thickness * 2e-6, (position, error)
        worst = max(worst, error)
        unused.remove(key)
    assert not unused
    return dict(normal_offset_pairs=len(cage['vertices']), thickness=thickness,
                maximum_position_error=worst, tolerance=thickness * 2e-6)


def canonical_mesh(mesh):
    """Compare native regeneration without treating allocation IDs as content."""
    positions = mesh['vertices']
    face_records = []
    attributes = mesh.get('game_attributes', {})
    for owner, face in mesh['faces'].items():
        record = copy.deepcopy(face)
        record['vertices'] = [positions[str(v)] for v in face['vertices']]
        record['attributes'] = {
            channel: values[owner]
            for channel, values in attributes.items()
            if isinstance(values, dict) and owner in values
        }
        face_records.append(record)
    edge_records = []
    for edge in mesh['edges'].values():
        record = copy.deepcopy(edge)
        record['vertices'] = sorted(positions[str(v)] for v in edge['vertices'])
        edge_records.append(record)
    # This fixture has no skin/morph or non-face-owned game channels. Reject
    # an unexpected channel rather than accidentally claiming it was compared.
    assert set(attributes) <= {'uv1', 'colors'}, set(attributes)
    assert set(mesh) <= {'vertices', 'edges', 'faces', 'next_id', 'game_attributes'}
    key = lambda value: json.dumps(value, sort_keys=True, separators=(',', ':'))
    return dict(vertices=sorted(positions.values()),
                faces=sorted(face_records, key=key), edges=sorted(edge_records, key=key))


def final_shading(mesh):
    assert all(len(face['vertices']) == 4 and face.get('shading') == 'smooth'
               for face in mesh['faces'].values())


def refs(client, name):
    return [str(r['entity']['id']) for r in client.call(dict(command='resolve', name=name))['references']]


def stages(binary, output, reference, program):
    output.mkdir()
    c = Client(binary, output, reference, response_timeout=300)
    reports, meshes = {}, {}
    try:
        for revision, (count, name, expected, closed) in enumerate([
            (2, 'stations', (143, 262, 120), False),
            (7, 'flat_cage', (194, 369, 176), False),
            (9, 'cage', (194, 369, 176), False),
            (10, 'shell', (388, 1158, 772), True),
            (12, 'subdivision', (2318, 4632, 2316), True),
        ]):
            p = copy.deepcopy(program)
            p['steps'] = p['steps'][:count]
            c.call(dict(command='apply', request_id=name, expected_revision=revision,
                        commands=[dict(command='define_program' if revision == 0 else 'replace_program', program=p)]))
            mesh = c.call(dict(command='get_mesh'))['mesh']
            reports[name] = grade(mesh, expected, closed)
            meshes[name] = mesh
            if name == 'shell':
                reports[name].update(shell_offset(meshes['cage'], mesh,
                                                 program['parameters']['thickness']['value']))
            save(output / f'{name}.mesh.json', mesh)
            if name == 'subdivision':
                final_shading(mesh)
            if name == 'stations':
                for j, y in enumerate([-1.5, -.5, .5, 1.5]):
                    ids = refs(c, f'stations.vertices.station_{j}')
                    assert len(ids) == 1 and mesh['vertices'][ids[0]] == [-3., y, 0.]
                reports[name]['independent_inserted_positions'] = 4
            if name == 'flat_cage':
                degrees = {v: 0 for v in mesh['vertices']}
                for edge in mesh['edges'].values():
                    for v in edge['vertices']:
                        degrees[str(v)] += 1
                for role, degree in [('poles_five', 5), ('poles_three', 3)]:
                    ids = refs(c, f'channel.vertices.{role}')
                    assert len(ids) == 2 and all(degrees[v] == degree for v in ids)
                assert len(refs(c, 'rim.junction')) == 4
                reports[name]['independent_pole_valences'] = [5, 5, 3, 3]
            if name in ('cage', 'shell', 'subdivision'):
                c.call(dict(command='view', path=str(output / f'{name}.html')))
                c.call(dict(command='export_glb', path=str(output / f'{name}.glb')))
        return reports
    finally:
        c.close()


def run(binary, output, reference, requests):
    output.mkdir()
    c = Client(binary, output, reference, response_timeout=300)
    try:
        caps = c.call(dict(command='capabilities'))
        assert (caps['backend'] == 'explicit-reference') == reference
        if not reference:
            assert caps['adapter']
        for request in requests[:3]:
            c.call(request)
        create = requests[3]
        preview = c.call(dict(create, command='prepare'))
        assert not c.call(dict(command='get_mesh'))['mesh']['faces']
        c.call(dict(command='commit', token=preview['token']))
        baseline = c.call(dict(command='get_mesh'))['mesh']
        initial = grade(baseline, (2318, 4632, 2316), True)
        final_shading(baseline)
        assert c.call(create)['receipt']['replayed']
        for request in requests[4:]:
            c.call(request)
        changed = c.call(dict(command='get_mesh'))['mesh']
        regenerated = grade(changed, (2318, 4632, 2316), True)
        final_shading(changed)
        assert connectivity(changed) == connectivity(baseline)
        assert changed['vertices'] != baseline['vertices']
        before, after = output / 'before.native.json', output / 'after.native.json'
        c.call(dict(command='save', path=str(before)))
        invalid = copy.deepcopy(create['commands'][0]['program'])
        invalid['steps'][5]['action']['operation']['params']['width'] = 1.
        failed = c.call(dict(command='apply', request_id='invalid-rim', expected_revision=2,
                            commands=[dict(command='replace_program', program=invalid)]), ok=False)
        assert failed['revision'] == 2 and failed['diagnostic']['step'] == 'rim'
        c.call(dict(command='save', path=str(after)))
        a, b = [json.loads(path.read_text())['payload'] for path in (before, after)]
        assert b.pop('next_id') >= a.pop('next_id')
        assert a == b
        assert c.call(dict(command='get_mesh'))['mesh'] == changed
        c.call(dict(command='undo', expected_revision=2))
        assert c.call(dict(command='get_mesh'))['mesh'] == baseline
        c.call(dict(command='redo', expected_revision=3))
        assert c.call(dict(command='get_mesh'))['mesh'] == changed
        checkpoint = output / 'document.native.json'
        c.call(dict(command='save', path=str(checkpoint)))
        c.call(dict(command='load', expected_revision=4, path=str(checkpoint)))
        values = {name: value['value'] for name, value in create['commands'][0]['program']['parameters'].items()}
        c.call(dict(command='apply', request_id='continued-baseline', expected_revision=4,
                    commands=[dict(command='set_parameters', values=values)]))
        final = c.call(dict(command='get_mesh'))['mesh']
        assert canonical_mesh(final) == canonical_mesh(baseline)
        final_shading(final)
        save(output / 'mesh.json', final)
        c.call(dict(command='save', path=str(output / 'continued.native.json')))
        c.call(dict(command='view', path=str(output / 'viewer.html')))
        c.call(dict(command='export_glb', path=str(output / 'model.glb')))
        report = dict(status='passed', backend=caps['backend'], adapter=caps['adapter'],
                      baseline=initial, regenerated=regenerated,
                      private_preview_replay_rollback_history_native=True,
                      stages=stages(binary, output / 'stages', reference, create['commands'][0]['program']),
                      limitations='separate rim and channel collars in one connected guard; corner and tip triangles; mixed shell triangulates before subdivision; smooth shading does not remove cage faceting or diagonal ripples; engineering fixture, not production-quality asset or proof of pinching elimination; sampled geometry, not analytic fillet')
        save(output / 'report.json', report)
        return final, report
    finally:
        c.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--mode', choices=['reference', 'gpu', 'both'], default='both')
    args = parser.parse_args()
    output = fresh_output(args.out)
    requests = [json.loads(line) for line in (ROOT / 'docs/examples/connected-shoulder-guard.jsonl').read_text().splitlines() if line.strip()]
    results, reports = {}, {}
    for mode in (['reference', 'gpu'] if args.mode == 'both' else [args.mode]):
        results[mode], reports[mode] = run(args.binary.resolve(), output / mode, mode == 'reference', requests)
    if args.mode == 'both':
        assert results['reference'] == results['gpu']
        for name in ['stations', 'flat_cage', 'cage', 'shell', 'subdivision']:
            paths = [output / mode / 'stages' / f'{name}.mesh.json'
                     for mode in ['reference', 'gpu']]
            assert json.loads(paths[0].read_text()) == json.loads(paths[1].read_text()), name
        for relative in ['model.glb', 'stages/cage.glb', 'stages/shell.glb', 'stages/subdivision.glb']:
            assert (output / 'reference' / relative).read_bytes() == (output / 'gpu' / relative).read_bytes(), relative
    save(output / 'summary.json', dict(status='passed', binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(), reports=reports, exact_executor_mesh_equality=args.mode == 'both', exact_stage_mesh_and_glb_equality=args.mode == 'both'))
    print(json.dumps(dict(status='passed', output=str(output), modes=list(reports))))


if __name__ == '__main__':
    main()
