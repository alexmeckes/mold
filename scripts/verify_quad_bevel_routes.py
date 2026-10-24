#!/usr/bin/env python3
"""Verify editable all-quad forearm armor on explicit reference and actual GPU.

No optimization or limit-surface claims. Use a fresh output directory.
"""
import argparse
import copy
import hashlib
import json
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from verify_connected_bevels import canonical_mesh, grade, refs, shell_offset
from verify_curved_modeling import connectivity


STAGES = [('flat_cage', 6), ('cage', 8), ('shell', 9), ('subdivision', 11)]
EXPORTS = ['model.glb'] + [f'stages/{name}/{name}.glb' for name, _ in STAGES]


def inspect_mesh(mesh, closed):
    """Independent incidence/orientation/Euler checks; counts are observations."""
    observed = tuple(len(mesh[k]) for k in ('vertices', 'edges', 'faces'))
    report = grade(mesh, observed, closed)
    assert all(len(f['vertices']) == 4 and not f.get('hole_starts')
               for f in mesh['faces'].values())
    report['all_faces_are_quads'] = True
    return report


def loop_grade(client, mesh, role):
    selected = refs(client, role)
    assert selected
    graph = {}
    for key in selected:
        a, b = map(str, mesh['edges'][key]['vertices'])
        graph.setdefault(a, set()).add(b)
        graph.setdefault(b, set()).add(a)
    assert all(len(n) == 2 for n in graph.values())
    seen, todo = set(), [next(iter(graph))]
    while todo:
        v = todo.pop()
        if v not in seen:
            seen.add(v)
            todo.extend(graph[v] - seen)
    assert len(seen) == len(graph)
    return dict(edges=len(selected), vertices=len(graph), cycles=1)


def stages(binary, output, reference, program):
    output.mkdir()
    reports, meshes = {}, {}
    # Each prefix uses a separate document; no retained repeated prefix history.
    for name, count in STAGES:
        stage_out = output / name
        stage_out.mkdir()
        c = Client(binary, stage_out, reference, response_timeout=600)
        try:
            p = copy.deepcopy(program)
            p['steps'] = p['steps'][:count]
            c.call(dict(command='apply', request_id=name, expected_revision=0,
                        commands=[dict(command='define_program', program=p)]))
            mesh = c.call(dict(command='get_mesh'))['mesh']
            reports[name] = inspect_mesh(mesh, name in ('shell', 'subdivision'))
            meshes[name] = mesh
            if name == 'flat_cage':
                assert len(refs(c, 'rim.junction')) == 4
                assert len(refs(c, 'channel.vertices.corner_centers')) == 1
                degrees = {v: 0 for v in mesh['vertices']}
                for edge in mesh['edges'].values():
                    for vertex in edge['vertices']:
                        degrees[str(vertex)] += 1
                for role, degree in [('poles_five', 5), ('poles_three', 3)]:
                    ids = refs(c, f'channel.vertices.{role}')
                    assert len(ids) == 2 and all(degrees[v] == degree for v in ids)
                reports[name]['independent_ending_valences'] = [5, 5, 3, 3]
                reports[name]['closed_rim_rails'] = {
                    role: loop_grade(c, mesh, f'rim.edges.{role}')
                    for role in ('rail_left', 'rail_right')}
                # Unselected perimeter of the original grid remains fixed.
                boundary = {str(v) for edge in mesh['edges'].values()
                            if sum(set(edge['vertices']).issubset(f['vertices'])
                                   for f in mesh['faces'].values()) == 1
                            for v in edge['vertices']}
                expected = [[x*.5-4, y*.5-4, 0.] for y in range(17) for x in range(17)
                            if x in (0, 16) or y in (0, 16)]
                assert sorted(mesh['vertices'][v] for v in boundary) == sorted(expected)
                reports[name]['fixed_perimeter_vertices'] = len(expected)
            if name == 'cage':
                assert connectivity(mesh) == connectivity(meshes['flat_cage'])
            if name == 'shell':
                cage = meshes['cage']
                assert len(mesh['vertices']) == 2*len(cage['vertices'])
                assert len(mesh['faces']) == 2*len(cage['faces']) + reports['cage']['boundary_edges']
                reports[name].update(shell_offset(cage, mesh, program['parameters']['thickness']['value']))
            if name == 'subdivision':
                shell = meshes['shell']
                assert len(mesh['faces']) == 4*len(shell['faces'])
                assert len(mesh['vertices']) == sum(len(shell[k]) for k in ('vertices', 'edges', 'faces'))
                assert all(f['shading'] == 'smooth' for f in mesh['faces'].values())
            save(stage_out / f'{name}.mesh.json', mesh)
            c.call(dict(command='view', path=str(stage_out / f'{name}.html')))
            c.call(dict(command='export_glb', path=str(stage_out / f'{name}.glb')))
        finally:
            c.close()
    return reports


def run(binary, output, reference, requests):
    output.mkdir()
    c = Client(binary, output, reference, response_timeout=600)
    try:
        caps = c.call(dict(command='capabilities'))
        assert (caps['backend'] == 'explicit-reference') == reference
        if not reference:
            assert caps['adapter']
        c.call(requests[0])
        create = requests[1]
        preview = c.call(dict(create, command='prepare'))
        assert not c.call(dict(command='get_mesh'))['mesh']['faces']
        c.call(dict(command='commit', token=preview['token']))
        baseline = c.call(dict(command='get_mesh'))['mesh']
        baseline_report = inspect_mesh(baseline, True)
        assert c.call(create)['receipt']['replayed']
        for request in requests[2:]:
            c.call(request)
        changed = c.call(dict(command='get_mesh'))['mesh']
        changed_report = inspect_mesh(changed, True)
        assert connectivity(changed) == connectivity(baseline)
        assert changed['vertices'] != baseline['vertices']
        program = create['commands'][0]['program']
        before, after = output / 'before.native.json', output / 'after.native.json'
        c.call(dict(command='save', path=str(before)))
        invalid = copy.deepcopy(program)
        invalid['steps'][8]['action']['operation']['thickness'] = 1.
        failed = c.call(dict(command='apply', request_id='invalid-shell', expected_revision=2,
                            commands=[dict(command='replace_program', program=invalid)]), ok=False)
        assert failed['revision'] == 2 and failed['diagnostic']['step'] == 'armor'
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
        c.call(dict(command='apply', request_id='continued-baseline', expected_revision=4,
                    commands=[dict(command='set_parameters', values={k:v['value'] for k,v in program['parameters'].items()})]))
        final = c.call(dict(command='get_mesh'))['mesh']
        assert canonical_mesh(final) == canonical_mesh(baseline)
        assert all(f['shading'] == 'smooth' for f in final['faces'].values())
        save(output / 'mesh.json', final)
        c.call(dict(command='view', path=str(output / 'viewer.html')))
        c.call(dict(command='export_glb', path=str(output / 'model.glb')))
        report = dict(status='passed', backend=caps['backend'], adapter=caps['adapter'],
                      baseline=baseline_report, regenerated=changed_report,
                      private_preview_replay_rollback_history_native=True,
                      stages=stages(binary, output / 'stages', reference, program),
                      limitations='bounded nonbranching quad collars; sampled surface, not analytic fillet or certified subdivision limit; visual quality reviewed separately; optimization paused')
        save(output / 'report.json', report)
        return final, report
    finally:
        c.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode', choices=['reference','gpu','both'], default='both')
    args = parser.parse_args()
    output = fresh_output(args.out)
    requests = [json.loads(line) for line in (ROOT/'docs/examples/quad-route-forearm.jsonl').read_text().splitlines() if line.strip()]
    results, reports = {}, {}
    for mode in (['reference','gpu'] if args.mode == 'both' else [args.mode]):
        results[mode], reports[mode] = run(args.binary.resolve(), output/mode, mode=='reference', requests)
    if args.mode == 'both':
        assert results['reference'] == results['gpu']
        for name, _ in STAGES:
            paths = [output/mode/'stages'/name/f'{name}.mesh.json' for mode in ['reference','gpu']]
            assert json.loads(paths[0].read_text()) == json.loads(paths[1].read_text()), name
        for relative in EXPORTS:
            assert (output/'reference'/relative).read_bytes() == (output/'gpu'/relative).read_bytes(), relative
    save(output/'summary.json',dict(status='passed',binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),reports=reports,
         exact_executor_mesh_equality=args.mode=='both',exact_stage_mesh_and_glb_equality=args.mode=='both'))
    print(json.dumps(dict(status='passed',output=str(output),modes=list(reports))))


if __name__ == '__main__':
    main()
