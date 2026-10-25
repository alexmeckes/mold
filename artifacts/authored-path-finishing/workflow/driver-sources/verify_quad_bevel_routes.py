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
    observed = tuple(len(mesh[kind]) for kind in ('vertices', 'edges', 'faces'))
    report = grade(mesh, observed, closed)
    assert all(
        len(face['vertices']) == 4 and not face.get('hole_starts')
        for face in mesh['faces'].values()
    )
    report['all_faces_are_quads'] = True
    return report


def loop_grade(client, mesh, role):
    selected_edges = refs(client, role)
    assert selected_edges
    neighbors = {}
    for edge_id in selected_edges:
        first, second = map(str, mesh['edges'][edge_id]['vertices'])
        neighbors.setdefault(first, set()).add(second)
        neighbors.setdefault(second, set()).add(first)
    assert all(len(adjacent) == 2 for adjacent in neighbors.values())

    visited = set()
    pending = [next(iter(neighbors))]
    while pending:
        vertex = pending.pop()
        if vertex not in visited:
            visited.add(vertex)
            pending.extend(neighbors[vertex] - visited)
    assert len(visited) == len(neighbors)
    return dict(edges=len(selected_edges), vertices=len(neighbors), cycles=1)


def inspect_flat_cage(client, mesh, report):
    assert len(refs(client, 'rim.junction')) == 4
    assert len(refs(client, 'channel.vertices.corner_centers')) == 1
    degrees = {vertex: 0 for vertex in mesh['vertices']}
    for edge in mesh['edges'].values():
        for vertex in edge['vertices']:
            degrees[str(vertex)] += 1
    for role, expected_degree in [('poles_five', 5), ('poles_three', 3)]:
        vertices = refs(client, f'channel.vertices.{role}')
        assert len(vertices) == 2
        assert all(degrees[vertex] == expected_degree for vertex in vertices)
    report['independent_ending_valences'] = [5, 5, 3, 3]
    report['closed_rim_rails'] = {
        role: loop_grade(client, mesh, f'rim.edges.{role}')
        for role in ('rail_left', 'rail_right')
    }

    # Unselected perimeter of the original grid remains fixed.
    boundary_vertices = {
        str(vertex)
        for edge in mesh['edges'].values()
        if sum(
            set(edge['vertices']).issubset(face['vertices'])
            for face in mesh['faces'].values()
        ) == 1
        for vertex in edge['vertices']
    }
    expected_positions = [
        [x * .5 - 4, y * .5 - 4, 0.]
        for y in range(17)
        for x in range(17)
        if x in (0, 16) or y in (0, 16)
    ]
    assert sorted(mesh['vertices'][vertex] for vertex in boundary_vertices) == sorted(expected_positions)
    report['fixed_perimeter_vertices'] = len(expected_positions)


def inspect_shell(cage, shell, cage_report, thickness):
    assert len(shell['vertices']) == 2 * len(cage['vertices'])
    assert len(shell['faces']) == 2 * len(cage['faces']) + cage_report['boundary_edges']
    return shell_offset(cage, shell, thickness)


def inspect_subdivision(shell, subdivision):
    assert len(subdivision['faces']) == 4 * len(shell['faces'])
    assert len(subdivision['vertices']) == sum(
        len(shell[kind]) for kind in ('vertices', 'edges', 'faces')
    )
    assert all(face['shading'] == 'smooth' for face in subdivision['faces'].values())


def stages(binary, output, reference, program):
    output.mkdir()
    reports = {}
    meshes = {}
    # Each prefix uses a separate document; no retained repeated prefix history.
    for name, count in STAGES:
        stage_out = output / name
        stage_out.mkdir()
        client = Client(binary, stage_out, reference, response_timeout=600)
        try:
            stage_program = copy.deepcopy(program)
            stage_program['steps'] = stage_program['steps'][:count]
            client.call(dict(command='apply', request_id=name, expected_revision=0,
                        commands=[dict(command='define_program', program=stage_program)]))
            mesh = client.call(dict(command='get_mesh'))['mesh']
            reports[name] = inspect_mesh(mesh, name in ('shell', 'subdivision'))
            meshes[name] = mesh
            if name == 'flat_cage':
                inspect_flat_cage(client, mesh, reports[name])
            if name == 'cage':
                assert connectivity(mesh) == connectivity(meshes['flat_cage'])
            if name == 'shell':
                reports[name].update(inspect_shell(
                    meshes['cage'], mesh, reports['cage'],
                    program['parameters']['thickness']['value'],
                ))
            if name == 'subdivision':
                inspect_subdivision(meshes['shell'], mesh)
            save(stage_out / f'{name}.mesh.json', mesh)
            client.call(dict(command='view', path=str(stage_out / f'{name}.html')))
            client.call(dict(command='export_glb', path=str(stage_out / f'{name}.glb')))
        finally:
            client.close()
    return reports


def verify_rollback_and_history(client, output, program, baseline, changed):
    before = output / 'before.native.json'
    after = output / 'after.native.json'
    client.call(dict(command='save', path=str(before)))
    invalid_program = copy.deepcopy(program)
    invalid_program['steps'][8]['action']['operation']['thickness'] = 1.
    failure = client.call(dict(
        command='apply', request_id='invalid-shell', expected_revision=2,
        commands=[dict(command='replace_program', program=invalid_program)],
    ), ok=False)
    assert failure['revision'] == 2 and failure['diagnostic']['step'] == 'armor'
    client.call(dict(command='save', path=str(after)))
    before_payload = json.loads(before.read_text())['payload']
    after_payload = json.loads(after.read_text())['payload']
    assert after_payload.pop('next_id') >= before_payload.pop('next_id')
    assert before_payload == after_payload
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    client.call(dict(command='undo', expected_revision=2))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='redo', expected_revision=3))
    assert client.call(dict(command='get_mesh'))['mesh'] == changed


def run(binary, output, reference, requests):
    output.mkdir()
    client = Client(binary, output, reference, response_timeout=600)
    try:
        caps = client.call(dict(command='capabilities'))
        assert (caps['backend'] == 'explicit-reference') == reference
        if not reference:
            assert caps['adapter']
        client.call(requests[0])
        create = requests[1]
        preview = client.call(dict(create, command='prepare'))
        assert not client.call(dict(command='get_mesh'))['mesh']['faces']
        client.call(dict(command='commit', token=preview['token']))
        baseline = client.call(dict(command='get_mesh'))['mesh']
        baseline_report = inspect_mesh(baseline, True)
        assert client.call(create)['receipt']['replayed']
        for request in requests[2:]:
            client.call(request)
        changed = client.call(dict(command='get_mesh'))['mesh']
        changed_report = inspect_mesh(changed, True)
        assert connectivity(changed) == connectivity(baseline)
        assert changed['vertices'] != baseline['vertices']
        program = create['commands'][0]['program']
        verify_rollback_and_history(client, output, program, baseline, changed)
        checkpoint = output / 'document.native.json'
        client.call(dict(command='save', path=str(checkpoint)))
        client.call(dict(command='load', expected_revision=4, path=str(checkpoint)))
        parameter_values = {
            name: parameter['value']
            for name, parameter in program['parameters'].items()
        }
        client.call(dict(
            command='apply', request_id='continued-baseline', expected_revision=4,
            commands=[dict(command='set_parameters', values=parameter_values)],
        ))
        final = client.call(dict(command='get_mesh'))['mesh']
        assert canonical_mesh(final) == canonical_mesh(baseline)
        assert all(f['shading'] == 'smooth' for f in final['faces'].values())
        save(output / 'mesh.json', final)
        client.call(dict(command='view', path=str(output / 'viewer.html')))
        client.call(dict(command='export_glb', path=str(output / 'model.glb')))
        report = dict(
            status='passed', backend=caps['backend'], adapter=caps['adapter'],
            baseline=baseline_report, regenerated=changed_report,
            private_preview_replay_rollback_history_native=True,
            stages=stages(binary, output / 'stages', reference, program),
            limitations=(
                'bounded nonbranching quad collars; sampled surface, not analytic '
                'fillet or certified subdivision limit; visual quality reviewed '
                'separately; optimization paused'
            ),
        )
        save(output / 'report.json', report)
        return final, report
    finally:
        client.close()


def compare_executors(output, results):
    assert results['reference'] == results['gpu']
    for name, _ in STAGES:
        reference_path = output / 'reference' / 'stages' / name / f'{name}.mesh.json'
        gpu_path = output / 'gpu' / 'stages' / name / f'{name}.mesh.json'
        assert json.loads(reference_path.read_text()) == json.loads(gpu_path.read_text()), name
    for relative in EXPORTS:
        reference_bytes = (output / 'reference' / relative).read_bytes()
        gpu_bytes = (output / 'gpu' / relative).read_bytes()
        assert reference_bytes == gpu_bytes, relative


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--mode', choices=['reference', 'gpu', 'both'], default='both')
    args = parser.parse_args()
    output = fresh_output(args.out)
    example_path = ROOT / 'docs/examples/quad-route-forearm.jsonl'
    requests = [
        json.loads(line)
        for line in example_path.read_text().splitlines()
        if line.strip()
    ]
    results = {}
    reports = {}
    modes = ['reference', 'gpu'] if args.mode == 'both' else [args.mode]
    for mode in modes:
        results[mode], reports[mode] = run(
            args.binary.resolve(), output / mode, mode == 'reference', requests,
        )
    if args.mode == 'both':
        compare_executors(output, results)
    summary = dict(
        status='passed',
        binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        reports=reports,
        exact_executor_mesh_equality=args.mode == 'both',
        exact_stage_mesh_and_glb_equality=args.mode == 'both',
    )
    save(output / 'summary.json', summary)
    print(json.dumps(dict(status='passed', output=str(output), modes=list(reports))))


if __name__ == '__main__':
    main()
