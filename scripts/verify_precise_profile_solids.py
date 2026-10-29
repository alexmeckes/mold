#!/usr/bin/env python3
"""Original frozen profile-solid oracle through authored-f64 precise features.

Preserves the ordinary source fixture/manifests and their 2e-6 dimensional and
volume gates. Exact CPU/GPU agreement is an additional, separate acceptance gate.
"""
import argparse
import copy
from collections import Counter
import json
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from verify_core_primitive_composition import sha256
from verify_precise_feature_stack import (
    canonical_mesh, edge_record, encoded, face_record, float_bits, mesh_bits,
    native_snapshot, published_unchanged, request_sequence, without_allocator,
)
from verify_precise_surface_solids import glb_triangles
from verify_profile_solid_construction import FIXTURES, STATIONS, TOLERANCE, expected_points, gate, integral

KINDS = ('hollow-controls', 'draft', 'stepped', 'hollow')
CHANGED_STATIONS = [(0., 0.), (3., .25), (3., .625), (4., .625)]


def frozen_fixtures():
    manifests = {name: json.loads((FIXTURES / name).read_text())
                 for name in ('manifest.json', 'controls-manifest.json')}
    for manifest in manifests.values():
        for name, expected in manifest['fixtures'].items():
            assert sha256(FIXTURES / (name + '.json')) == expected['sha256'], name
    return manifests


def profile_source():
    """Read original authored coordinates without an ordinary f32 mesh boundary."""
    fixture = json.loads((FIXTURES / 'enclosure-controls.json').read_text())
    action = fixture['program']['steps'][0]['action']
    outer = copy.deepcopy(action['outer']['points'])
    holes = [dict(name=hole['name'], points=copy.deepcopy(hole['shape']['points']))
             for hole in action['holes']]
    count = len(outer) + sum(len(hole['points']) for hole in holes)
    return dict(outer=outer, holes=holes, material=3, shading='flat',
                colors=[[.25, .5, .75, 1.]] * count,
                uv1=True)


def parameters(kind, changed=False):
    if kind == 'draft':
        return dict(kind='draft', height=4. if changed else 3., top_offset=.25 if changed else .375)
    stations = copy.deepcopy(CHANGED_STATIONS if changed and kind == 'hollow-controls' else STATIONS)
    if changed and kind == 'stepped':
        stations[-1] = (4., .625)
    result = dict(kind='stepped' if kind == 'stepped' else 'hollow',
                  stations=[dict(height=z, offset=d) for z, d in stations])
    if kind != 'stepped':
        result.update(wall=.625 if changed else .5, floor=.5)
    return result


def oracle_args(kind, changed=False):
    params = parameters(kind, changed)
    stations = ([(0., 0.), (params['height'], params['top_offset'])]
                if kind == 'draft' else [(p['height'], p['offset']) for p in params['stations']])
    return dict(wall=params.get('wall', .5), stations=stations)


def feature_command(kind):
    return dict(command='precise_feature_stack', action=dict(action='define', features=[
        dict(name='solid', operation=dict(operation='profile_solid', profile=profile_source(),
                                         params=parameters(kind)))]))


def edit_command(kind, changed):
    return dict(command='precise_feature_stack', action=dict(
        action='edit_profile_solid', name='solid', params=parameters(kind, changed)))


def solid_outputs(mesh, outputs):
    """Every solid role has exact membership, independent of regenerated IDs."""
    result = {}
    for name, selection in outputs.items():
        if not name.startswith('solid.'):
            continue
        entities = []
        for entity in selection['entities']:
            kind, owner = entity['kind'], str(entity['id'])
            if kind == 'vertex':
                value = float_bits(mesh['vertices'][owner], 64)
            elif kind == 'edge':
                value = edge_record(mesh, owner)
            else:
                assert kind == 'face', kind
                value = face_record(mesh, owner)
            entities.append(dict(kind=kind, value=value))
        result[name] = sorted(entities, key=encoded)
    assert 'solid.faces' in result
    all_faces = outputs['solid.faces']['entities']
    assert len(all_faces) == len(mesh['faces'])
    assert {(e['kind'], str(e['id'])) for e in all_faces} == {('face', f) for f in mesh['faces']}
    return result


def export_correspondence(triangles, mesh):
    """Exporter must retain represented triangles and winding, with no duplicates."""
    def canonical(ids):
        return min(tuple(ids[i:] + ids[:i]) for i in range(3))
    expected = []
    for face in mesh['faces'].values():
        ids = [str(v) for v in face['vertices']]
        assert not face.get('hole_starts') and len(ids) in (3,4)
        if len(ids) == 3:
            indices = [(0,1,2)]
        elif face.get('quad_diagonal') == 'one_three':
            indices = [(0,1,3),(1,2,3)]
        else:
            assert face.get('quad_diagonal') in (None,'zero_two')
            indices = [(0,1,2),(0,2,3)]
        expected.extend(canonical([ids[i] for i in tri]) for tri in indices)
    actual = []
    for triangle in triangles:
        ids = []
        for point in triangle:
            matches = [v for v,p in mesh['vertices'].items()
                       if max(abs(a-b) for a,b in zip(point,p)) <= TOLERANCE]
            assert len(matches) == 1, (point,matches)
            ids.append(matches[0])
        actual.append(canonical(ids))
    assert Counter(actual) == Counter(expected), 'decoded represented triangles or winding changed'
    return dict(oriented_triangle_multiset_passed=True)


def export_gate(path, kind, changed=False, source_mesh=None):
    """Independent decoded export dimensions, oriented manifold and volume audit.

    Builds an indexed triangle mesh from actual serialized positions, then uses
    the original frozen oracle. Cap triangulation is not prescribed by this gate.
    """
    triangles = glb_triangles(path)
    correspondence = export_correspondence(triangles, source_mesh) if source_mesh is not None else {}
    vertices, by_point, faces, pairs = {}, {}, {}, set()
    for triangle in triangles:
        ids = []
        for point in triangle:
            key = tuple(point)
            if key not in by_point:
                by_point[key] = len(vertices)
                vertices[str(by_point[key])] = point
            ids.append(by_point[key])
        assert len(set(ids)) == 3, 'collapsed decoded export triangle'
        # Charts/fields here are synthetic only to reuse the topology oracle;
        # source attribute checks use the actual precise mesh separately.
        a, b, c = triangle
        normal = [(b[1]-a[1])*(c[2]-a[2])-(b[2]-a[2])*(c[1]-a[1]),
                  (b[2]-a[2])*(c[0]-a[0])-(b[0]-a[0])*(c[2]-a[2]),
                  (b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])]
        drop = max(range(3), key=lambda i: abs(normal[i]))
        uv = [[p[k] for k in range(3) if k != drop] for p in triangle]
        faces[str(len(faces))] = dict(vertices=ids, corner_uvs=uv, material=3)
        pairs.update(tuple(sorted(pair)) for pair in zip(ids, ids[1:]+ids[:1]))
    mesh = dict(vertices=vertices, faces=faces,
        edges={str(i): dict(vertices=list(pair)) for i, pair in enumerate(sorted(pairs))},
        game_attributes=dict(colors={k: [[.25,.5,.75,1.]]*3 for k in faces},
                             uv1={k: f['corner_uvs'] for k,f in faces.items()}))
    result = gate(mesh, kind, **oracle_args(kind, changed), collect_quality=True)
    assert result['position_gate_passed'], result
    result.update(correspondence)
    result.update(decoded_triangle_count=len(triangles), attributes_audited_on_source_mesh=True,
                  exported_volume_is_diagnostic=True)
    return result


def capture(client, folder, label, kind, changed, revision, backend, fixed_source=None):
    out = folder / label
    out.mkdir()
    state = native_snapshot(client, out / 'solid.precise.json')
    assert state['revision'] == revision
    mesh = client.call(dict(command='precise_get_mesh'))['mesh']
    assert mesh_bits(mesh) == mesh_bits(state['content']['mesh'])
    report = gate(mesh, kind, **oracle_args(kind, changed))
    stack = state['content']['feature_stack']
    if fixed_source is not None:
        assert encoded(stack['source']) == encoded(fixed_source), 'immutable precise source changed'
    assert stack['features'] == [dict(
        name='solid', operation=dict(operation='profile_solid', profile=profile_source(),
                                     params=parameters(kind, changed)))], stack['features']
    outputs = solid_outputs(mesh, state['content']['outputs'])
    receipt = state['history'][state['cursor']-1]['receipt']
    assert receipt['backend'] == backend
    assert [entry['program_step'] for entry in receipt['provenance']] == ['$base', 'solid']
    assert receipt['provenance'][-1]['backend'] == backend
    inspection = client.call(dict(command='precise_inspect_features', expected_revision=revision))
    assert inspection['executor'] == 'cpu_inspection' and inspection['published'] is False
    assert inspection['report']['features'] == stack['features']
    path = out / 'solid.glb'
    engine = client.call(dict(command='precise_export_glb', expected_revision=revision,
        target=dict(source=dict(kind='output', step='solid', role='faces'), entity_kind='face',
                    min_count=len(mesh['faces']), max_count=len(mesh['faces'])),
        path=str(path), placement=[0,0,0], max_world_error=TOLERANCE))
    report = dict(revision=revision, parameters=parameters(kind, changed), geometry=report,
                  exported_geometry=export_gate(path, kind, changed, mesh), export_report=engine,
                  construction_backend=receipt['backend'], named_roles=list(outputs),
                  feature_inspection_executor=inspection['executor'])
    save(out / 'report.json', report)
    save(out / 'mesh.json', mesh)
    return report, state, outputs, path.read_bytes()


def run_case(binary, folder, reference, kind):
    folder.mkdir()
    client = Client(binary, folder, reference, recording_mode='jsonl', response_timeout=120)
    report = dict(status='running', stages={})
    states, outputs, exports = {}, {}, {}
    try:
        caps = client.call(dict(command='capabilities'))
        backend = caps['backend']
        assert (backend == 'explicit-reference') == reference
        if not reference:
            assert caps['adapter'], 'actual GPU adapter required'
        report.update(backend=backend, adapter=caps['adapter'])
        for command in ('precise_apply', 'precise_prepare', 'precise_inspect_features', 'precise_export_glb'):
            save(folder / (command + '.discovery.json'), client.call(dict(
                command='describe_command', command_name=command)))
        client.call(dict(command='precise_begin', expected_revision=0))
        save(folder / 'operation.discovery.json', client.call(dict(command='describe_operation',
            operation='precise_profile_solid')))
        initial = native_snapshot(client, folder / 'initial.precise.json')
        define = dict(command='precise_apply', request_id='define', expected_revision=0,
                      commands=[feature_command(kind)])
        fixed_source = None
        for label, changed, revision in [('baseline',False,1),('changed',True,2),('returned',False,5)]:
            request = define if label == 'baseline' else dict(command='precise_apply',
                request_id=label, expected_revision=revision-1, commands=[edit_command(kind, changed)])
            before = native_snapshot(client, folder / (label + '-before.precise.json'))
            preview = client.call(dict(request, command='precise_prepare'))
            gate(preview['preview']['mesh'], kind, **oracle_args(kind, changed))
            published_unchanged(before, native_snapshot(client, folder / (label + '-preview.precise.json')))
            client.call(dict(command='precise_discard', token=preview['token']))
            client.call(dict(command='precise_commit', token=preview['token']), ok=False)
            published_unchanged(before, native_snapshot(client, folder / (label + '-discard.precise.json')))
            preview = client.call(dict(request, command='precise_prepare'))
            committed = client.call(dict(command='precise_commit', token=preview['token']))
            assert committed['current_revision'] == revision
            assert mesh_bits(client.call(dict(command='precise_get_mesh'))['mesh']) == mesh_bits(preview['preview']['mesh'])
            replay_before = native_snapshot(client, folder / (label + '-replay-before.precise.json'))
            replay = client.call(request)
            assert replay['receipt']['replayed'] and replay['current_revision'] == revision
            published_unchanged(replay_before, native_snapshot(client, folder / (label + '-replay-after.precise.json')))
            result, state, roles, glb = capture(client, folder, label, kind, changed, revision, backend, fixed_source)
            report['stages'][label] = result
            states[label], outputs[label], exports[label] = state, roles, glb
            if label == 'baseline':
                fixed_source = state['content']['feature_stack']['source']
                assert not fixed_source['mesh']['faces']
                assert without_allocator(mesh_bits(fixed_source['mesh'])) == without_allocator(mesh_bits(initial['content']['mesh']))
                assert fixed_source['outputs'] == initial['content']['outputs']
                assert fixed_source['selections'] == initial['content']['selections']
            if label == 'changed':
                invalid = edit_command(kind, True)
                params = invalid['action']['params']
                if kind == 'draft':
                    params['height'] = -1.
                elif kind == 'stepped':
                    params['stations'][-1]['height'] = -1.
                else:
                    params['wall'] = -1.
                invalids = [invalid, dict(command='precise_feature_stack', action=dict(
                    action='edit_profile_solid', name='solid', params=dict(kind='draft',height=3.,top_offset=.375)))
                    if kind != 'draft' else dict(command='precise_feature_stack', action=dict(
                    action='edit_profile_solid', name='missing', params=parameters(kind)))]
                before = native_snapshot(client, folder / 'invalid-before.precise.json')
                for index, command in enumerate(invalids):
                    for mode in ('precise_apply', 'precise_prepare'):
                        client.call(dict(command=mode, request_id=f'invalid-{mode}-{index}',
                            expected_revision=revision, commands=[command]), ok=False)
                        published_unchanged(before, native_snapshot(client, folder / f'invalid-{mode}-{index}.precise.json'))
                client.call(dict(command='precise_load', expected_revision=revision,
                    path=str(folder / label / 'solid.precise.json')))
                reopened = native_snapshot(client, folder / 'reopened.precise.json')
                assert encoded(state) == encoded(reopened)
                client.call(dict(command='precise_undo', expected_revision=2))
                assert without_allocator(mesh_bits(client.call(dict(command='precise_get_mesh'))['mesh'])) == without_allocator(mesh_bits(states['baseline']['content']['mesh']))
                client.call(dict(command='precise_redo', expected_revision=3))
                assert without_allocator(mesh_bits(client.call(dict(command='precise_get_mesh'))['mesh'])) == without_allocator(mesh_bits(state['content']['mesh']))
        assert canonical_mesh(states['baseline']['content']['mesh']) == canonical_mesh(states['returned']['content']['mesh'])
        assert outputs['baseline'] == outputs['returned']
        assert outputs['baseline'] != outputs['changed']
        report.update(status='passed', preview_discard_commit=True, replay=True,
            invalid_apply_and_prepare_atomic=True, native_reopen_and_continuation=True,
            undo_redo=True, baseline_return_exact_geometry_attributes_roles=True,
            immutable_source=True)
        sequence = request_sequence(client.records, folder)
        save(folder / 'paired-request-sequence.json', sequence)
        return report, dict(meshes={k: mesh_bits(v['content']['mesh']) for k,v in states.items()},
            outputs=outputs, exports=exports, source=fixed_source, requests=sequence)
    except BaseException as error:
        report.update(status='failed', error=str(error) or type(error).__name__)
        raise
    finally:
        try:
            client.close()
        except BaseException as error:
            report.update(status='failed', shutdown_error=str(error) or type(error).__name__)
            raise
        finally:
            save(folder / 'report.json', report)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--mode', choices=['reference','gpu','both'], default='both')
    args = parser.parse_args()
    out = fresh_output(args.out)
    binary = args.binary.resolve()
    binary_hash = sha256(binary)
    manifests = frozen_fixtures()
    save(out / 'frozen-manifests.json', manifests)
    save(out / 'metadata.json', dict(binary_sha256=binary_hash,
        driver_sha256=sha256(Path(__file__)), tolerance=TOLERANCE, optimization='paused',
        scope='original enclosure draft/stepped/hollow and combined wall/height/lower-draft cycle',
        combined_changed_expected_volume=171.6875, original_fixtures_unchanged=True))
    reports, results = {}, {}
    try:
        modes = ['reference','gpu'] if args.mode == 'both' else [args.mode]
        for mode in modes:
            reports[mode], results[mode] = {}, {}
            (out / mode).mkdir()
        for kind in KINDS:
            for mode in modes:
                reports[mode][kind], results[mode][kind] = run_case(binary, out / mode / kind, mode == 'reference', kind)
                print(mode + ' ' + kind + ': passed', flush=True)
        paired = args.mode == 'both'
        if paired:
            assert results['reference'] == results['gpu'], 'CPU/GPU meshes, attributes, outputs, immutable source, GLBs or normalized requests differ'
        assert sha256(binary) == binary_hash
        assert frozen_fixtures() == manifests
        save(out / 'summary.json', dict(status='passed', acceptance_complete=True,
            exact_cpu_gpu_mesh_outputs_source_glb_requests=paired, frozen_hashes_verified=True,
            reports=reports))
    except BaseException as error:
        save(out / 'summary.json', dict(status='failed', acceptance_complete=False,
            error=str(error) or type(error).__name__, completed=reports))
        raise


if __name__ == '__main__':
    main()
