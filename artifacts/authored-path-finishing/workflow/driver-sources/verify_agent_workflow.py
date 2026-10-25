#!/usr/bin/env python3
"""Run deterministic scripted contract baselines, never model-success benchmarks.

Retained fixtures are read only. Every output must go to a fresh ignored directory.
The controller uses semantic targets; get_mesh occurs only in the final independent
Python grader. GPU mode is explicit and has no reference fallback.
"""
import argparse
import copy
import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
from mesh_kernel import Client, KernelError


def target(kind='face', count=None):
    query = dict(kind='face_bounds', min=[-1e6]*3, max=[1e6]*3, mode='contained')
    if kind == 'vertex':
        query = dict(kind='vertex_bounds', min=[-1e6]*3, max=[1e6]*3)
    return dict(source=dict(kind='query', query=query), entity_kind=kind,
                min_count=count or 1, max_count=count or 100000)


class Session:
    def __init__(self, client, out):
        self.client, self.out = client, out
        self.requests, self.errors, self.recoveries = [], [], []
        self.get_mesh_count = 0

    def call(self, request):
        self.requests.append(copy.deepcopy(request))
        with (self.out/'requests.jsonl').open('a') as stream:
            stream.write(json.dumps(request, separators=(',', ':'))+'\n')
        if request['command'] == 'get_mesh':
            self.get_mesh_count += 1
        try:
            return self.client.call(request)
        except KernelError as error:
            self.errors.append(error.response)
            (self.out/'errors.json').write_text(json.dumps(self.errors, indent=2)+'\n')
            raise

    @property
    def revision(self):
        return self.client.revision

    def mutation(self, command, label, commands):
        return self.call(dict(command=command, request_id=label,
                              expected_revision=self.revision, commands=commands))

    def reject(self, label, request):
        before = self.revision
        try:
            self.call(request)
        except KernelError:
            assert self.revision == before, (label, 'error changed revision')
            self.recoveries.append(dict(case=label, rejected=True, revision_unchanged=True))
        else:
            raise AssertionError(label + ' unexpectedly accepted')

    def state_bytes(self, label):
        path = self.out / (label + '.native.json')
        self.call(dict(command='save', path=str(path)))
        return path.read_bytes()


def grade(mesh, requirements, baseline):
    """Independent Python checks over final raw logical polygons, not kernel reports."""
    vertices, faces = mesh['vertices'], mesh['faces']
    assert vertices == baseline['vertex_details'], 'material edit moved pinned vertices'
    assert len(faces) == baseline['faces'] and len(mesh['edges']) == baseline['edges']
    original_faces = {str(face['id']): face for face in baseline['face_details']}
    assert set(faces) == set(original_faces)
    assert all(face['corner_uvs'] == original_faces[id]['corner_uvs'] for id, face in faces.items())
    assert mesh.get('game_attributes', {}) == baseline.get('game_attributes', {})
    assert len(faces) >= requirements['min_faces']
    if 'faces' in requirements:
        assert len(faces) == requirements['faces']
    assert all(math.isfinite(v) for p in vertices.values() for v in p)
    incidence = {}
    for face in faces.values():
        ids = face['vertices']
        assert all(str(v) in vertices for v in ids)
        assert len(face['corner_uvs']) == len(ids)
        assert face['material'] == 42
        starts = [0] + face.get('hole_starts', []) + [len(ids)]
        for lo, hi in zip(starts, starts[1:]):
            assert hi-lo >= 3
            ring = ids[lo:hi]
            for a, b in zip(ring, ring[1:] + ring[:1]):
                key = tuple(sorted((a, b)))
                incidence[key] = incidence.get(key, 0) + 1
    boundary = sum(n == 1 for n in incidence.values())
    nonmanifold = sum(n > 2 for n in incidence.values())
    assert nonmanifold == 0
    if requirements.get('closed'):
        assert boundary == 0
    bounds = dict(min=[min(p[k] for p in vertices.values()) for k in range(3)],
                  max=[max(p[k] for p in vertices.values()) for k in range(3)])
    if 'span' in requirements:
        k = requirements['span_axis']
        assert abs(bounds['max'][k]-bounds['min'][k]-requirements['span']) <= requirements['tolerance']
    return dict(passed=True, vertices=len(vertices), faces=len(faces), bounds=bounds,
                boundary_edges=boundary, nonmanifold_edges=nonmanifold,
                all_face_materials=42, pinned_vertices_preserved=True, uv_attributes_preserved=True,
                counts_preserved=True, checked_requirements=requirements,
                executor='independent Python logical-polygon grader')


def run_task(task, binary, out, reference):
    out.mkdir()
    with Client(binary, reference=reference, timeout=180) as client:
        s = Session(client, out)
        backend = s.call(dict(command='capabilities'))
        s.call(dict(command='history'))
        fixture = task['fixture']
        fixture_bytes = ((ROOT/fixture['path']).read_bytes() if 'path' in fixture else json.dumps(fixture, sort_keys=True).encode())
        active_program = fixture['kind'] == 'program'
        if fixture['kind'] == 'native':
            s.call(dict(command='load', path=str(ROOT/fixture['path']), expected_revision=s.revision))
            active_program = json.loads(fixture_bytes)['payload']['content'].get('program') is not None
        else:
            if fixture['kind'] == 'program':
                program = json.loads((ROOT/fixture['path']).read_text())
                for name, value in fixture.get('parameters', {}).items():
                    program['parameters'][name]['value'] = value
                commands = [dict(command='define_program', program=program)]
            else:
                commands = [dict(command='operation', operation=dict(kind='primitive', parameters=dict(kind='box', size=fixture['size'])), output_prefix='body')]
            s.mutation('apply', 'create', commands)
        if active_program:
            s.mutation('apply', 'fixture-explicit-bake', [dict(command='bake_program')])
        resolved = s.call(dict(command='resolve_target', expected_revision=s.revision, target=target()))
        count = resolved['candidate_count']
        exact = target(count=count)
        ambiguous = target(count=1)
        baseline = s.state_bytes('before-failures')
        s.reject('ambiguous_target', dict(command='resolve_target', expected_revision=s.revision, target=ambiguous))
        s.call(dict(command='resolve_target', expected_revision=s.revision, target=exact))
        s.recoveries[-1]['recovered'] = True
        edits = [dict(command='apply_to_target', target=exact, operation=dict(kind='set_material', material=42))]
        impossible = dict(kind='topology', vertices=0, edges=0, faces=0, components=0, closed_components=0)
        s.reject('failed_goal', dict(command='prepare', request_id='failed-goal', expected_revision=s.revision,
                                  commands=edits+[dict(command='check_goals', goals=[impossible])]))
        assert baseline == s.state_bytes('after-failures'), 'failed requests changed published state'
        pins = dict(kind='pinned_vertices', target=target('vertex'), max_displacement=0)
        guarded = edits+[dict(command='check_goals', goals=[pins])]
        preview = s.mutation('prepare', 'discard-candidate', guarded)
        assert preview['goals']['passed']
        s.call(dict(command='inspect_preview', token=preview['token'], target=exact, detail_limit=8))
        s.call(dict(command='discard', token=preview['token']))
        assert baseline == s.state_bytes('after-discard'), 'discard changed published state'
        s.recoveries[-1]['recovered'] = True
        stale = s.mutation('prepare', 'stale-candidate', guarded)
        s.mutation('apply', 'intervening-edit', edits)
        s.reject('stale_preview', dict(command='commit', token=stale['token']))
        preview = s.mutation('prepare', 'commit-candidate', guarded)
        committed = s.call(dict(command='commit', token=preview['token']))
        s.recoveries[-1]['recovered'] = True
        request = dict(command='apply', request_id='exact-retry', expected_revision=s.revision, commands=edits)
        first = s.call(request)
        revision = s.revision
        retry = s.call(request)
        assert s.revision == revision and retry['receipt']['replayed']
        assert retry['receipt']['revision'] == first['receipt']['revision']
        native = out/'continuation.native.json'
        s.call(dict(command='save', path=str(native)))
        s.call(dict(command='load', path=str(native), expected_revision=s.revision))
        s.mutation('apply', 'native-continuation', guarded)
        if task['id'] == 'recovery_precision':
            # This nonrepresentable f32 bound must remain f64 at the client boundary.
            q = target('vertex')
            q['source']['query']['min'][0] = 1.0000000000000002
            q['source']['query']['max'][0] = 2
            s.reject('f64_query_bound_excludes_x_one', dict(command='resolve_target', expected_revision=s.revision, target=q))
            q['source']['query']['min'][0] = 1.
            s.call(dict(command='resolve_target', expected_revision=s.revision, target=q))
            s.recoveries[-1]['recovered'] = True
        # Only the independent final grader downloads the mesh.
        final = s.call(dict(command='get_mesh'))['mesh']
        grading = grade(final, task['requirements'], preview['preview'])
        (out/'grader-final.mesh.json').write_text(json.dumps(final, sort_keys=True, separators=(',', ':'))+'\n')
        assert s.get_mesh_count == 1
        result = dict(task=task['id'], measurement_kind='scripted_contract_baseline',
                      backend=backend, fixture_sha256=hashlib.sha256(fixture_bytes).hexdigest(),
                      fixture_program_explicitly_baked=active_program,
                      total_requests=len(s.requests), errors=len(s.errors),
                      recovery_outcomes=s.recoveries, explicit_get_mesh_count=s.get_mesh_count,
                      controller_explicit_get_mesh_count=0, independent_grader_explicit_get_mesh_count=1,
                      detailed_prepare_snapshot_count=sum(q["command"] == "prepare" for q in s.requests)-sum(q["command"] == "prepare" for q in s.requests if q.get("request_id") == "failed-goal"),
                      mesh_transfer_note="Successful prepare responses include detailed full candidate snapshots in addition to the final explicit get_mesh read.",
                      exact_retry=True, native_continuation=True, independent_geometry=grading,
                      logical_mesh_sha256=hashlib.sha256(json.dumps(final, sort_keys=True, separators=(',', ':')).encode()).hexdigest(),
                      competency_scope='agent-interface recovery on retained geometry fixtures; final edit changes material only',
                      design_checks_not_graded=task['design_checks_not_graded'])
        (out/'requests.jsonl').write_text(''.join(json.dumps(q, separators=(',', ':'))+'\n' for q in s.requests))
        (out/'errors.json').write_text(json.dumps(s.errors, indent=2)+'\n')
        (out/'report.json').write_text(json.dumps(result, indent=2)+'\n')
        return result


def compare_backends(reference, gpu, contract):
    """Require exact IDs/topology/attributes; only an explicit fixture contract permits position roundoff."""
    exact = reference == gpu
    nonpositions_equal = {k:v for k,v in reference.items() if k != 'vertices'} == {k:v for k,v in gpu.items() if k != 'vertices'}
    ids_equal = reference['vertices'].keys() == gpu['vertices'].keys()
    changed_coordinates = 0
    changed_vertices = 0
    max_coordinate = 0.
    max_displacement = 0.
    if ids_equal:
        for id, a in reference['vertices'].items():
            b = gpu['vertices'][id]
            changes = [abs(x-y) for x,y in zip(a,b)]
            changed_coordinates += sum(d != 0. for d in changes)
            changed_vertices += any(d != 0. for d in changes)
            max_coordinate = max(max_coordinate, *changes)
            max_displacement = max(max_displacement, math.dist(a,b))
    bound = contract.get('max_coordinate_difference_exclusive', 0.)
    finite = all(math.isfinite(x) for m in [reference,gpu] for p in m['vertices'].values() for x in p)
    positions_pass = finite and ids_equal and (max_coordinate < bound if bound > 0 else max_coordinate == 0.)
    return dict(passed=nonpositions_equal and positions_pass, exact_logical_mesh=exact,
                nonposition_fields_exact=nonpositions_equal, vertex_ids_exact=ids_equal,
                changed_vertices=changed_vertices, changed_coordinates=changed_coordinates,
                max_coordinate_difference=max_coordinate, max_vertex_displacement=max_displacement,
                max_coordinate_difference_exclusive=bound if bound > 0 else None,
                position_contract=contract or {'require_exact':True})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode', '--backend', dest='mode', choices=['reference', 'gpu', 'both'], default='reference')
    parser.add_argument('--tasks', nargs='+', help='Task IDs; default is all six')
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    output = args.out.resolve()
    local = (ROOT/'artifacts/local').resolve()
    if not output.is_relative_to(local):
        parser.error('--out must be under artifacts/local/')
    if output.exists():
        parser.error('--out must be a fresh directory')
    manifest = json.loads((ROOT/'docs/agent-tasks.json').read_text())
    tasks = [t for t in manifest['tasks'] if not args.tasks or t['id'] in args.tasks]
    if args.tasks and set(args.tasks)-{t['id'] for t in tasks}:
        parser.error('unknown task ID')
    output.mkdir(parents=True)
    start = time.time()
    summary = dict(measurement_kind='scripted_contract_baseline', backend_requested=args.mode,
                   git_sha=subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip(),
                   binary_sha256=hashlib.sha256(args.binary.resolve().read_bytes()).hexdigest(),
                   manifest_sha256=hashlib.sha256((ROOT/'docs/agent-tasks.json').read_bytes()).hexdigest(),
                   source_status=subprocess.check_output(['git', 'status', '--short'], cwd=ROOT, text=True).splitlines(),
                   model_success_measured=False, tasks=[])
    try:
        modes = ['reference', 'gpu'] if args.mode == 'both' else [args.mode]
        for mode in modes:
            mode_out = output/mode
            mode_out.mkdir()
            for task in tasks:
                report = run_task(task, args.binary.resolve(), mode_out/task['id'], mode == 'reference')
                report['executor_requested'] = mode
                summary['tasks'].append(report)
        if args.mode == 'both':
            comparisons = {}
            for task in tasks:
                a = json.loads((output/'reference'/task['id']/'grader-final.mesh.json').read_text())
                b = json.loads((output/'gpu'/task['id']/'grader-final.mesh.json').read_text())
                comparisons[task['id']] = compare_backends(a, b, task.get('reference_gpu_parity', {}))
            summary['reference_gpu_parity'] = comparisons
            summary['reference_gpu_exact_logical_mesh'] = {name:report['exact_logical_mesh'] for name,report in comparisons.items()}
            assert all(report['passed'] for report in comparisons.values()), 'reference/GPU parity contract failed'
        summary['passed'] = True
    except Exception as error:
        summary.update(passed=False, failure_type=type(error).__name__, failure=str(error))
        raise
    finally:
        summary['elapsed_seconds'] = time.time()-start
        (output/'summary.json').write_text(json.dumps(summary, indent=2)+'\n')
    print(json.dumps(dict(passed=True, tasks=len(tasks), output=str(output))))


if __name__ == '__main__':
    main()
