#!/usr/bin/env python3
"""Verify closed shoulder armor and bounded corner junctions on reference and GPU.

Use a fresh --out directory. Modeling acceptance, not a performance benchmark.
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
    assert (len(vertices), len(edges), len(faces)) == expected
    assert all(math.isfinite(x) for p in vertices.values() for x in p)
    incidence, graph, area, volume = {}, {v: set() for v in vertices}, 0.0, 0.0
    triangles = 0
    for face in faces.values():
        ids = [str(v) for v in face['vertices']]
        assert len(set(ids)) == len(ids) and len(ids) in (3, 4)
        assert not face.get('hole_starts') and face['material'] == 3
        assert len(face['corner_uvs']) == len(ids)
        for a, b in zip(ids, ids[1:] + ids[:1]):
            incidence.setdefault(tuple(sorted((a, b))), []).append((a, b))
            graph[a].add(b)
            graph[b].add(a)
        tris = (
            [(0, 1, 2)] if len(ids) == 3 else (
                [(0, 1, 3), (1, 2, 3)]
                if face.get('quad_diagonal') == 'one_three'
                else [(0, 1, 2), (0, 2, 3)]
            )
        )
        triangles += len(tris)
        for tri in tris:
            a, b, c = [vertices[ids[i]] for i in tri]
            u, v = ([q[i] - a[i] for i in range(3)] for q in (b, c))
            cross = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ]
            size = math.sqrt(sum(x * x for x in cross))
            assert size > 1e-10
            area += size / 2
            volume += sum(a[i] * cross[i] for i in range(3)) / 6
    assert len(incidence) == len(edges)
    assert {
        tuple(sorted(str(v) for v in edge['vertices']))
        for edge in edges.values()
    } == set(incidence)
    assert all(len(uses) in (1, 2) for uses in incidence.values())
    assert all(
        uses[0] == uses[1][::-1]
        for uses in incidence.values() if len(uses) == 2
    )
    boundary = [pair for pair, uses in incidence.items() if len(uses) == 1]
    assert (not boundary) == closed
    seen, todo = set(), [next(iter(vertices))]
    while todo:
        v = todo.pop()
        if v not in seen:
            seen.add(v)
            todo.extend(graph[v] - seen)
    assert len(seen) == len(vertices)
    assert len(vertices) - len(edges) + len(faces) == (2 if closed else 1)
    if closed:
        assert 0.02 < volume < 1.0, volume
        assert all(len(f['vertices']) == 4 for f in faces.values())
    return dict(
        vertices=len(vertices), edges=len(edges), faces=len(faces),
        triangles=triangles, boundary_edges=len(boundary), components=1,
        euler=2 if closed else 1, area=area,
        signed_volume=volume if closed else None,
    )


def refs(c, name):
    return [
        str(r['entity']['id'])
        for r in c.call(dict(command='resolve', name=name))['references']
    ]


def triangles(face):
    if len(face['vertices']) == 3:
        return [(0, 1, 2)]
    return (
        [(0, 1, 3), (1, 2, 3)] if face.get('quad_diagonal') == 'one_three'
        else [(0, 1, 2), (0, 2, 3)]
    )


def shell_distance(cage, shell, thickness):
    """Independently compute vertex-normal displacement, with one-to-one matches."""
    normals = {v: [0.0, 0.0, 0.0] for v in cage['vertices']}
    for f in cage['faces'].values():
        for tri in triangles(f):
            ids = [str(f['vertices'][i]) for i in tri]
            a, b, c = [cage['vertices'][v] for v in ids]
            u, v = ([q[i] - a[i] for i in range(3)] for q in (b, c))
            cross = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ]
            for key in ids:
                normals[key] = [a + b for a, b in zip(normals[key], cross)]
    expected = []
    for v, p in cage['vertices'].items():
        n = normals[v]
        length = math.sqrt(sum(x * x for x in n))
        expected.extend([
            p, [a - thickness * b / length for a, b in zip(p, n)],
        ])
    unused = set(shell['vertices'])
    worst = 0.0
    for p in expected:
        matches = [
            (max(abs(a - b) for a, b in zip(p, shell['vertices'][v])), v)
            for v in unused
        ]
        error, match = min(matches)
        assert error < 2e-7, (p, error)
        worst = max(worst, error)
        unused.remove(match)
    assert not unused
    return dict(
        independent_normal_offset_pairs=len(cage['vertices']),
        maximum_position_error=worst,
    )


def stages(binary, output, reference, program):
    output.mkdir()
    c = Client(binary, output, reference)
    reports, meshes = {}, {}
    try:
        for revision, (count, name, expected, closed) in enumerate([
            (3, 'source', (8, 10, 3), False),
            (4, 'inset', (16, 26, 11), False),
            (5, 'cage', (20, 34, 15), False),
            (6, 'shell', (40, 76, 38), True),
            (7, 'subdivision', (154, 304, 152), True),
        ]):
            p = copy.deepcopy(program)
            p['steps'] = p['steps'][:count]
            c.call(dict(
                command='apply', request_id=name, expected_revision=revision,
                commands=[dict(
                    command='define_program' if revision == 0 else 'replace_program',
                    program=p,
                )],
            ))
            mesh = c.call(dict(command='get_mesh'))['mesh']
            reports[name] = grade(mesh, expected, closed)
            meshes[name] = mesh
            if name in ('inset', 'cage'):
                assert all(
                    pos in mesh['vertices'].values()
                    for pos in meshes['source']['vertices'].values()
                )
            if name == 'inset':
                radius = 4 / math.radians(160)
                for i in (1, 2):
                    theta = math.radians(160) * (0.5 - i / 3)
                    point = [
                        (radius - 0.24) * math.cos(theta) - radius, -0.76,
                        (radius - 0.24) * math.sin(theta),
                    ]
                    assert any(
                        max(abs(a - b) for a, b in zip(point, pos)) < 2e-6
                        for pos in mesh['vertices'].values()
                    )
                reports[name]['independent_cylindrical_samples'] = 2
            if name == 'cage':
                assert all(len(f['vertices']) == 4 for f in mesh['faces'].values())
                assert len(refs(c, 'rim.transitions')) == 2
                # Pin references are semantic and survive upstream regeneration.
                assert len(refs(c, 'rim.vertices.width_stations')) == 2
                center = sorted([
                    p for p in meshes['inset']['vertices'].values()
                    if abs(p[1] + 0.76) < 1e-6
                ], key=lambda p: -p[2])
                left = [
                    mesh['vertices'][v]
                    for v in refs(c, 'rim.vertices.rail_left')
                ]
                # Resolve stores references in ID order; match each section to its
                # nearest center rather than relying on generated numeric IDs.
                distances = [0.0]
                for a, b in zip(center, center[1:]):
                    distances.append(distances[-1] + math.dist(a, b))
                total = distances[-1]
                errors = []
                for i in (1, 2):
                    t = distances[i] / total
                    w = 0.105 * (0.9 + 0.2 * t * t * (3 - 2 * t)) * min(
                        distances[i] / 0.8, (total - distances[i]) / 0.8, 1.0,
                    )
                    actual = min(math.dist(center[i], p) for p in left)
                    errors.append(abs(actual - w))
                assert max(errors) < 2e-7, errors
                reports[name]['independent_variable_setback_error'] = max(errors)
            if name == 'shell':
                reports[name].update(shell_distance(
                    meshes['cage'], mesh,
                    program['parameters']['thickness']['value'],
                ))
            if name in ('cage', 'shell', 'subdivision'):
                save(output / f'{name}.mesh.json', mesh)
                c.call(dict(command='view', path=str(output / f'{name}.html')))
                c.call(dict(command='export_glb', path=str(output / f'{name}.glb')))
        return reports
    finally:
        c.close()


def shoulder(binary, output, reference, requests):
    output.mkdir()
    c = Client(binary, output, reference)
    try:
        caps = c.call(dict(command='capabilities'))
        assert (caps['backend'] == 'explicit-reference') == reference
        if not reference:
            assert caps['adapter']
        for request in requests[:2]:
            result = c.call(request)
            assert (
                result['contract']['native_capability']
                == 'controlled_curved_bevels_v1'
            )
        create = requests[2]
        preview = c.call(dict(create, command='prepare'))
        assert not c.call(dict(command='get_mesh'))['mesh']['faces']
        c.call(dict(command='commit', token=preview['token']))
        baseline = c.call(dict(command='get_mesh'))['mesh']
        baseline_grade = grade(baseline, (154, 304, 152), True)
        assert c.call(create)['receipt']['replayed']
        for request in requests[3:]:
            c.call(request)
        changed = c.call(dict(command='get_mesh'))['mesh']
        changed_grade = grade(changed, (154, 304, 152), True)
        assert connectivity(baseline) == connectivity(changed)
        assert baseline['vertices'] != changed['vertices']
        before = output / 'before.native.json'
        after = output / 'after.native.json'
        c.call(dict(command='save', path=str(before)))
        invalid = copy.deepcopy(create['commands'][0]['program'])
        invalid['steps'][4]['action']['operation']['params']['width'] = {
            'kind': 'constant', 'width': 1.0,
        }
        failed = c.call(dict(
            command='apply', request_id='bad-width', expected_revision=2,
            commands=[dict(command='replace_program', program=invalid)],
        ), ok=False)
        assert failed['revision'] == 2 and failed['diagnostic']['step'] == 'rim'
        c.call(dict(command='save', path=str(after)))
        a, b = [json.loads(p.read_text())['payload'] for p in (before, after)]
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
        values = {
            key: p['value']
            for key, p in create['commands'][0]['program']['parameters'].items()
        }
        c.call(dict(
            command='apply', request_id='continued-dimensions', expected_revision=4,
            commands=[dict(command='set_parameters', values=values)],
        ))
        final = c.call(dict(command='get_mesh'))['mesh']
        final_grade = grade(final, (154, 304, 152), True)
        assert (
            abs(final_grade['signed_volume'] - baseline_grade['signed_volume'])
            < 1e-10
        )
        assert (
            sorted(final['vertices'].values())
            == sorted(baseline['vertices'].values())
        )
        assert connectivity(final) == connectivity(baseline)
        save(output / 'mesh.json', final)
        c.call(dict(command='save', path=str(output / 'continued.native.json')))
        c.call(dict(command='view', path=str(output / 'viewer.html')))
        c.call(dict(command='export_glb', path=str(output / 'model.glb')))
        report = dict(
            status='passed', backend=caps['backend'], adapter=caps['adapter'],
            baseline=baseline_grade, regenerated=changed_grade, continued=final_grade,
            stages=stages(
                binary, output / 'stages', reference,
                create['commands'][0]['program'],
            ),
            private_preview_replay_history_native_continuation=True,
            late_failure_published_state_rollback_exact=True,
            asset_scope='closed all-quad shoulder shell; thickness before subdivision',
        )
        save(output / 'report.json', report)
        return final, report
    finally:
        c.close()


def corner(binary, output, reference):
    output.mkdir()
    c = Client(binary, output, reference)
    reports = {}
    try:
        requests = [
            json.loads(line)
            for line in (
                ROOT / 'docs/examples/curved-bevel-corner.jsonl'
            ).read_text().splitlines()
        ]
        for index, request in enumerate(requests):
            c.call(request)
            if index in (1, 4, 6):
                name = {1: 'patch', 4: 'patch-regenerated', 6: 'miter'}[index]
                mesh = c.call(dict(command='get_mesh'))['mesh']
                reports[name] = grade(
                    mesh, (16, 31, 16) if index != 6 else (13, 24, 12), False,
                )
                if index == 6:
                    rejected = c.call(dict(
                        command='resolve', name='corner.junction',
                    ), ok=False)
                    assert 'selection is empty' in rejected['error']
                else:
                    assert len(refs(c, 'corner.junction')) == 4
                save(output / f'{name}.mesh.json', mesh)
                c.call(dict(command='export_glb', path=str(output / f'{name}.glb')))
                c.call(dict(command='view', path=str(output / f'{name}.html')))
        save(output / 'report.json', reports)
        return reports
    finally:
        c.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    output = fresh_output(args.out)
    binary = ROOT / 'target/release/mesh-cli'
    requests = [
        json.loads(line)
        for line in (
            ROOT / 'docs/examples/closed-shoulder-armor.jsonl'
        ).read_text().splitlines()
    ]
    results = {}
    for name, reference in [('reference', True), ('gpu', False)]:
        _, report = shoulder(binary, output / name, reference, requests)
        report['corner'] = corner(binary, output / name / 'corner', reference)
        results[name] = report
    pairs = (
        ['mesh.json']
        + [f'stages/{name}.mesh.json' for name in ('cage', 'shell', 'subdivision')]
        + [
            f'corner/{name}.mesh.json'
            for name in ('patch', 'patch-regenerated', 'miter')
        ]
    )
    for path in pairs:
        assert (
            json.loads((output / 'reference' / path).read_text())
            == json.loads((output / 'gpu' / path).read_text())
        ), path
    for path in (
        ['model.glb']
        + [f'stages/{name}.glb' for name in ('cage', 'shell', 'subdivision')]
        + [f'corner/{name}.glb' for name in ('patch', 'patch-regenerated', 'miter')]
    ):
        assert (
            (output / 'reference' / path).read_bytes()
            == (output / 'gpu' / path).read_bytes()
        ), path
    summary = dict(
        status='passed', binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
        exact_mesh_pairs=len(pairs), byte_identical_glb_pairs=7, results=results,
    )
    save(output / 'summary.json', summary)
    print(json.dumps(summary, indent=2))


if __name__ == '__main__':
    main()
