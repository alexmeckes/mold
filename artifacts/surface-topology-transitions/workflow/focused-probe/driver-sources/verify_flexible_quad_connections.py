#!/usr/bin/env python3
"""Verify the editable 8-to-12 quad connection on reference and actual GPU.

Run from the workspace root with --out pointing to a fresh artifacts/local path.
No timings or performance comparisons; topology planning is shared between executors.
"""
import argparse
import copy
import hashlib
import json
import math
from pathlib import Path

from check import Client, ROOT, fresh_output, save


def grade(mesh):
    """Independent topology and geometry checks on raw logical polygons."""
    vertices, faces, edges = mesh['vertices'], mesh['faces'], mesh['edges']
    assert len(faces) == 78 and len(vertices) == 80 and len(edges) == 156
    assert all(math.isfinite(x) for p in vertices.values() for x in p)
    incidence, adjacency = {}, {v: set() for v in vertices}
    volume = 0.
    for face in faces.values():
        ids = [str(v) for v in face['vertices']]
        assert len(ids) == len(set(ids)) == 4 and not face.get('hole_starts')
        assert len(face['corner_uvs']) == 4
        for a, b in zip(ids, ids[1:] + ids[:1]):
            incidence.setdefault(tuple(sorted((a, b))), []).append((a, b))
            adjacency[a].add(b)
            adjacency[b].add(a)
        # Planar cap/tube faces and explicit-diagonal bridge cells use their
        # published surface triangles; this independently checks signed volume.
        diag = face.get('quad_diagonal')
        assert diag in (None, 'zero_two', 'one_three'), diag
        triangles = [(0, 1, 2), (0, 2, 3)] if diag in (None, 'zero_two') else [(0, 1, 3), (1, 2, 3)]
        for tri in triangles:
            a, b, c = [vertices[ids[i]] for i in tri]
            volume += (a[0]*(b[1]*c[2]-b[2]*c[1]) + a[1]*(b[2]*c[0]-b[0]*c[2]) + a[2]*(b[0]*c[1]-b[1]*c[0])) / 6
    assert len(incidence) == len(edges)
    assert all(len(uses) == 2 and uses[0] == uses[1][::-1] for uses in incidence.values())
    seen, todo = set(), [next(iter(vertices))]
    while todo:
        v = todo.pop()
        if v not in seen:
            seen.add(v)
            todo.extend(adjacency[v] - seen)
    assert len(seen) == len(vertices)
    assert len(vertices) - len(edges) + len(faces) == 2
    assert 10 < volume < 40, volume
    assert min(p[0] for p in vertices.values()) == -3
    assert max(p[0] for p in vertices.values()) == 3
    return dict(vertices=len(vertices), edges=len(edges), quads=len(faces),
                components=1, boundary_edges=0, euler=2, signed_volume=volume)


def run(binary, output, reference, requests):
    output.mkdir()
    client = Client(binary, output, reference)
    try:
        capabilities = client.call(dict(command='capabilities'))
        if reference:
            assert capabilities['backend'] == 'explicit-reference'
        else:
            assert capabilities['backend'] != 'explicit-reference' and capabilities['adapter']
        for request in requests[:2]:
            result = client.call(request)
            assert result['contract']['native_capability'] == 'flexible_quad_connections_v1'
            assert result['schemas']['selection_operation'] is not None
        create = requests[2]
        prepared = client.call(dict(create, command='prepare'))
        assert not client.call(dict(command='get_mesh'))['mesh']['faces']
        client.call(dict(command='commit', token=prepared['token']))
        baseline = client.call(dict(command='get_mesh'))['mesh']
        baseline_grade = grade(baseline)
        replay = client.call(create)
        assert replay['receipt']['replayed']
        for request in requests[3:]:
            client.call(request)
        changed = client.call(dict(command='get_mesh'))['mesh']
        changed_grade = grade(changed)
        assert baseline['vertices'] != changed['vertices']
        # Generated IDs are revision-scoped. Compare construction connectivity
        # after canonicalizing insertion order, not raw IDs across regeneration.
        def connectivity(mesh):
            order = {int(v): i for i,v in enumerate(sorted(mesh['vertices'], key=int))}
            return [[order[v] for v in mesh['faces'][f]['vertices']]
                    for f in sorted(mesh['faces'], key=int)]
        assert connectivity(baseline) == connectivity(changed)
        # Every generated bridge and cap must retain both sweep source surfaces.
        source_program = copy.deepcopy(create['commands'][0]['program'])
        source_program['steps'] = source_program['steps'][:2]
        source_dir = output / 'source'; source_dir.mkdir()
        source = Client(binary, source_dir, reference)
        try:
            source.call(dict(command='apply', request_id='source', expected_revision=0,
                             commands=[dict(command='define_program', program=source_program)]))
            source_mesh = source.call(dict(command='get_mesh'))['mesh']
        finally:
            source.close()
        for collection in ['vertices', 'faces', 'edges']:
            assert all(baseline[collection][key] == value for key,value in source_mesh[collection].items())
        for channel, fields in source_mesh.get('game_attributes', {}).items():
            assert all(baseline['game_attributes'][channel][key] == value for key,value in fields.items())
        before = output / 'before.native.json'
        client.call(dict(command='save', path=str(before)))
        # Geometry-level late failure must restore the full existing program.
        bad_program = copy.deepcopy(create['commands'][0]['program'])
        bad_program['steps'][-1]['action']['operation']['params']['center'] = [3,10,0]
        failure = client.call(dict(command='apply', request_id='bad-fill', expected_revision=2,
                                  commands=[dict(command='replace_program', program=bad_program)]), ok=False)
        assert failure['revision'] == 2
        bad_param = client.call(dict(command='apply', request_id='bad-radius', expected_revision=2,
                                    commands=[dict(command='set_parameters', values=dict(distal_radius=2))]), ok=False)
        assert bad_param['revision'] == 2
        after = output / 'after.native.json'
        client.call(dict(command='save', path=str(after)))
        before_state = json.loads(before.read_text())['payload']
        after_state = json.loads(after.read_text())['payload']
        # Planned IDs are deliberately reserved even on failure. Published
        # content, history, requests and revision must remain exact.
        assert after_state.pop('next_id') >= before_state.pop('next_id')
        assert before_state == after_state
        client.call(dict(command='undo', expected_revision=2))
        assert client.call(dict(command='get_mesh'))['mesh'] == baseline
        client.call(dict(command='redo', expected_revision=3))
        assert client.call(dict(command='get_mesh'))['mesh'] == changed
        checkpoint = output / 'document.native.json'
        client.call(dict(command='save', path=str(checkpoint)))
        client.call(dict(command='load', expected_revision=4, path=str(checkpoint)))
        client.call(dict(command='apply', request_id='continued-radius', expected_revision=4,
                         commands=[dict(command='set_parameters', values=dict(distal_radius=.85))]))
        final = client.call(dict(command='get_mesh'))['mesh']
        final_grade = grade(final)
        save(output / 'mesh.json', final)
        client.call(dict(command='save', path=str(output/'continued.native.json')))
        client.call(dict(command='view', path=str(output/'viewer.html')))
        client.call(dict(command='export_glb', path=str(output/'model.glb')))
        report = dict(status='passed', backend=capabilities['backend'], adapter=capabilities['adapter'],
                      baseline=baseline_grade, regenerated=changed_grade, final=final_grade,
                      source_geometry_and_fields_retained=True, published_state_rollback_exact=True,
                      preview_replay_history_native_continuation=True)
        save(output/'report.json', report)
        return final, report
    finally:
        client.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    output = fresh_output(args.out)
    binary = ROOT/'target/release/mesh-cli'
    requests = [json.loads(line) for line in (ROOT/'docs/examples/flexible-quad-connections.jsonl').read_text().splitlines()]
    results = [run(binary, output/name, reference, requests)
               for name,reference in [('reference',True),('gpu',False)]]
    assert results[0][0] == results[1][0], 'GPU and reference differ'
    summary = dict(status='passed', mesh_exact_match=True,
                   binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                   results={name: result[1] for name,result in zip(['reference','gpu'],results)})
    save(output/'summary.json', summary)
    print(json.dumps(summary,indent=2))


if __name__ == '__main__':
    main()
