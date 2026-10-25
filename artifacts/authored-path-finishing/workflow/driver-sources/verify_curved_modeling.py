#!/usr/bin/env python3
"""Verify editable curved shoulder armor on reference and actual GPU executors.

Use a fresh --out directory. Independent polygon checks accompany executor equality;
this is a modeling acceptance workflow, not a performance benchmark.
"""
import argparse
import copy
import hashlib
import json
import math
from pathlib import Path

from check import Client, ROOT, fresh_output, save


def grade(mesh, expected, closed):
    vertices, edges, faces = (mesh[k] for k in ('vertices', 'edges', 'faces'))
    assert (len(vertices), len(edges), len(faces)) == expected
    assert all(math.isfinite(x) for p in vertices.values() for x in p)
    incidence, graph, area, volume = {}, {v: set() for v in vertices}, 0., 0.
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
        tris = [(0, 1, 2)] if len(ids) == 3 else (
            [(0, 1, 3), (1, 2, 3)] if face.get('quad_diagonal') == 'one_three'
            else [(0, 1, 2), (0, 2, 3)])
        triangles += len(tris)
        for tri in tris:
            a, b, c = [vertices[ids[i]] for i in tri]
            u, v = ([q[i]-a[i] for i in range(3)] for q in (b, c))
            cross = [u[1]*v[2]-u[2]*v[1], u[2]*v[0]-u[0]*v[2], u[0]*v[1]-u[1]*v[0]]
            size = math.sqrt(sum(x*x for x in cross))
            assert size > 1e-10
            area += size / 2
            volume += sum(a[i]*cross[i] for i in range(3))/6
    assert len(incidence) == len(edges)
    assert all(len(uses) in (1, 2) for uses in incidence.values())
    assert all(uses[0] == uses[1][::-1] for uses in incidence.values() if len(uses) == 2)
    boundary = [pair for pair, uses in incidence.items() if len(uses) == 1]
    assert (not boundary) == closed
    seen, todo = set(), [next(iter(vertices))]
    while todo:
        v = todo.pop()
        if v not in seen:
            seen.add(v)
            todo.extend(graph[v] - seen)
    assert len(seen) == len(vertices)
    assert len(vertices)-len(edges)+len(faces) == (2 if closed else 1)
    if closed:
        assert .02 < volume < .4, volume
        assert all(len(f['vertices']) == 4 for f in faces.values())
    return dict(vertices=len(vertices), edges=len(edges), faces=len(faces),
                triangles=triangles, boundary_edges=len(boundary), components=1,
                euler=2 if closed else 1, area=area,
                signed_volume=volume if closed else None)


def connectivity(mesh):
    order = {int(v): i for i, v in enumerate(sorted(mesh['vertices'], key=int))}
    return [[order[v] for v in mesh['faces'][f]['vertices']]
            for f in sorted(mesh['faces'], key=int)]


def intermediate(binary, output, reference, program):
    output.mkdir()
    c = Client(binary, output, reference)
    reports = {}
    try:
        boundary_positions = None
        for revision, (count, name, expected) in enumerate([
                (3, 'source', (14, 19, 6)), (4, 'inset', (28, 47, 20)),
                (5, 'cage', (38, 69, 32)), (6, 'subdivision', (139, 262, 124))]):
            p = copy.deepcopy(program)
            p['steps'] = p['steps'][:count]
            c.call(dict(command='apply', request_id=name, expected_revision=revision,
                        commands=[dict(command='define_program' if revision == 0 else 'replace_program', program=p)]))
            mesh = c.call(dict(command='get_mesh'))['mesh']
            reports[name] = grade(mesh, expected, False)
            if name == 'source':
                boundary_positions = list(mesh['vertices'].values())
            if name in ('inset', 'cage'):
                assert all(p in mesh['vertices'].values() for p in boundary_positions)
            if name == 'inset':
                radius = 4 / math.radians(160)
                for i in range(1, 6):
                    theta = math.radians(160) * (.5-i/6)
                    point = [(radius-.045)*math.cos(theta)-radius, -.9,
                             (radius-.045)*math.sin(theta)]
                    assert any(max(abs(a-b) for a,b in zip(point,p)) < 2e-6
                               for p in mesh['vertices'].values()), point
                reports[name]['independent_inner_surface_samples'] = 5
            if name in ('cage', 'subdivision'):
                c.call(dict(command='view', path=str(output/f'{name}.html')))
                c.call(dict(command='export_glb', path=str(output/f'{name}.glb')))
                save(output/f'{name}.mesh.json', mesh)
        reports['original_boundary_preserved_before_subdivision'] = True
        return reports
    finally:
        c.close()


def run(binary, output, reference, requests):
    output.mkdir()
    c = Client(binary, output, reference)
    try:
        caps = c.call(dict(command='capabilities'))
        assert (caps['backend'] == 'explicit-reference') == reference
        if not reference:
            assert caps['adapter']
        for request in requests[:2]:
            result = c.call(request)
            assert result['contract']['native_capability'] == 'curved_modeling_tools_v1'
            assert result['schemas']['selection_operation'] is not None
        create = requests[2]
        prepared = c.call(dict(create, command='prepare'))
        assert not c.call(dict(command='get_mesh'))['mesh']['faces']
        c.call(dict(command='commit', token=prepared['token']))
        baseline = c.call(dict(command='get_mesh'))['mesh']
        baseline_grade = grade(baseline, (139, 262, 124), False)
        assert c.call(create)['receipt']['replayed']
        for request in requests[3:]:
            c.call(request)
        changed = c.call(dict(command='get_mesh'))['mesh']
        changed_grade = grade(changed, (139, 262, 124), False)
        assert connectivity(baseline) == connectivity(changed)
        assert baseline['vertices'] != changed['vertices']
        before = output/'before.native.json'
        after = output/'after.native.json'
        c.call(dict(command='save', path=str(before)))
        bad = copy.deepcopy(create['commands'][0]['program'])
        bad['steps'][4]['action']['operation']['params']['width'] = 1.
        failed = c.call(dict(command='apply', request_id='bad-width', expected_revision=2,
                            commands=[dict(command='replace_program', program=bad)]), ok=False)
        assert failed['revision'] == 2 and failed['diagnostic']['step'] == 'rim'
        shell = c.call(dict(command='prepare', request_id='thin-shell', expected_revision=2,
                            commands=[dict(command='bake_program'),
                                      dict(command='apply_to_selection', name='$smooth.faces',
                                           operation=dict(kind='quad_shell', thickness=.025,
                                                          placement='inward', weights=[]))]), ok=False)
        assert shell['revision'] == 2
        assert 'dimension-relative f32 placement bound' in shell['error']
        c.call(dict(command='save', path=str(after)))
        a, b = [json.loads(path.read_text())['payload'] for path in (before, after)]
        assert b.pop('next_id') >= a.pop('next_id')
        assert a == b
        assert c.call(dict(command='get_mesh'))['mesh'] == changed
        c.call(dict(command='undo', expected_revision=2))
        assert c.call(dict(command='get_mesh'))['mesh'] == baseline
        c.call(dict(command='redo', expected_revision=3))
        assert c.call(dict(command='get_mesh'))['mesh'] == changed
        checkpoint = output/'document.native.json'
        c.call(dict(command='save', path=str(checkpoint)))
        c.call(dict(command='load', expected_revision=4, path=str(checkpoint)))
        c.call(dict(command='apply', request_id='continued-dimensions', expected_revision=4,
                    commands=[dict(command='set_parameters', values={'arc_length':4., 'panel_depth':-.045, 'bevel_width':.025})]))
        final = c.call(dict(command='get_mesh'))['mesh']
        final_grade = grade(final, (139, 262, 124), False)
        assert abs(final_grade['area'] - baseline_grade['area']) < 1e-10
        save(output/'mesh.json', final)
        c.call(dict(command='save', path=str(output/'continued.native.json')))
        c.call(dict(command='view', path=str(output/'viewer.html')))
        c.call(dict(command='export_glb', path=str(output/'model.glb')))
        stages = intermediate(binary, output/'stages', reference, create['commands'][0]['program'])
        report = dict(status='passed', backend=caps['backend'], adapter=caps['adapter'],
                      baseline=baseline_grade, regenerated=changed_grade, continued=final_grade,
                      stages=stages, private_preview_replay_history_native_continuation=True,
                      late_failure_published_state_rollback_exact=True,
                      thin_shell_precision_rejection_verified=True,
                      asset_scope='open modeling surface; no solid thickness')
        save(output/'report.json', report)
        return final, report
    finally:
        c.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    output = fresh_output(args.out)
    binary = ROOT/'target/release/mesh-cli'
    requests = [json.loads(line) for line in (ROOT/'docs/examples/curved-shoulder-armor.jsonl').read_text().splitlines()]
    results = [run(binary, output/name, reference, requests)
               for name, reference in [('reference', True), ('gpu', False)]]
    assert results[0][0] == results[1][0], 'GPU and reference differ'
    # Stage agreement is checked as well; neither executor comparison substitutes
    # for the independent cylinder samples and topology/orientation expectations.
    for stage in ('cage', 'subdivision'):
        paths = [output/name/'stages'/f'{stage}.mesh.json' for name in ('reference', 'gpu')]
        assert json.loads(paths[0].read_text()) == json.loads(paths[1].read_text())
    summary = dict(status='passed', final_and_stage_meshes_exact_match=True,
                   binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                   results={name: r[1] for name,r in zip(['reference','gpu'],results)})
    save(output/'summary.json', summary)
    print(json.dumps(summary, indent=2))


if __name__ == '__main__':
    main()
