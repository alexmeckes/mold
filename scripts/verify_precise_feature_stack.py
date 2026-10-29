#!/usr/bin/env python3
"""Verify one fixed original canopy through a persistent precise feature stack.

Only roof thickness changes (0.1 -> 0.12 -> 0.1). Ordinary construction runs
once, before precise entry. This does not replay the separate multi-control
``recipe(True)`` experiment or put precise operations in Scalar programs.
The original canopy recipe, geometry gates and GLB reader are imported unchanged.
"""
import argparse
import copy
from collections import Counter
import hashlib
import json
from pathlib import Path
import struct
import subprocess

from check import Client, ROOT, fresh_output, save
from connected_surface_canopy import IDENTITY, PARTS, recipe, target
from verify_connected_surfaces import (
    AREA_TOLERANCE, POSITION_TOLERANCE, THICKNESS_TOLERANCE, VOLUME_TOLERANCE,
)
from verify_core_primitive_composition import build
from verify_environment_courtyard import close_client, sha
from verify_precise_surface_solids import (
    EXPORT_TOLERANCE, audit_export, extract, geometry, shell_target, source_program,
)


def feature_command():
    """The original shell and staging become two dependent precise features."""
    return dict(command='precise_feature_stack', action=dict(action='define', features=[
        dict(name='roof', target=shell_target(), operation=dict(
            operation='quad_shell', thickness=0.1, placement='inward')),
        dict(name='roof_stage', target=target('roof', 'faces', 68), operation=dict(
            operation='place', params=dict(matrix=IDENTITY, offset=[16, 0, 0]))),
    ]))


def thickness_command(value):
    return dict(command='precise_feature_stack', action=dict(
        action='edit_shell', name='roof', thickness=value))


def thickness_spec(value):
    """Keep every original source control fixed, including the authored program."""
    spec = recipe(False)
    spec['controls']['roof_thickness'] = value
    return spec


def encoded(value):
    return json.dumps(value, sort_keys=True, separators=(',', ':'), allow_nan=False)


def digest(value):
    return hashlib.sha256(encoded(value).encode()).hexdigest()


def without_allocator(mesh):
    return {key: value for key, value in mesh.items() if key != 'next_id'}


def float_bits(value, width):
    """Compare typed IEEE values, including signed zero, without decimal rounding."""
    if isinstance(value, list):
        return [float_bits(item, width) for item in value]
    return struct.pack('>d' if width == 64 else '>f', value).hex()


def mesh_bits(mesh):
    """Normalize only known f32 fields; logical positions retain all f64 bits.

    Native serde and the JSON Value response can print the same f32 field using
    different decimal spellings. Their binary32 bit patterns are the contract.
    This conversion never casts a logical position to f32.
    """
    result = copy.deepcopy(mesh)
    result['vertices'] = {key: float_bits(value, 64) for key, value in mesh['vertices'].items()}
    for face in result['faces'].values():
        face['corner_uvs'] = float_bits(face['corner_uvs'], 32)
    for edge in result['edges'].values():
        if 'crease' in edge:
            edge['crease'] = float_bits(edge['crease'], 32)
    for values in result.get('game_attributes', {}).values():
        for owner, samples in values.items():
            values[owner] = float_bits(samples, 32)
    return result


def face_record(mesh, owner):
    """Canonical exact oriented polygon, represented diagonal and corner fields.

    This fixture has unique vertex coordinates, no holes and only face-owned
    color/UV1 channels. Unexpected ownership rejects instead of being ignored.
    Cyclic corner rotation is allowed; winding reversal is not.
    """
    face = mesh['faces'][str(owner)]
    vertices = [str(vertex) for vertex in face['vertices']]
    assert len(vertices) in (3, 4) and not face.get('hole_starts')
    channels = mesh.get('game_attributes', {})
    assert set(channels) <= {'uv1', 'colors'}, set(channels)
    corners = []
    for index, vertex in enumerate(vertices):
        corner = dict(position=float_bits(mesh['vertices'][vertex], 64),
                      uv0=float_bits(face['corner_uvs'][index], 32))
        for name, values in channels.items():
            if str(owner) in values:
                assert len(values[str(owner)]) == len(vertices)
                corner[name] = float_bits(values[str(owner)][index], 32)
        corners.append(corner)
    metadata = {key: value for key, value in face.items()
                if key not in ('vertices', 'corner_uvs', 'quad_diagonal')}
    diagonal = face.get('quad_diagonal')
    assert diagonal in (None, 'zero_two', 'one_three')
    if len(vertices) == 4:
        a, b = (1, 3) if diagonal == 'one_three' else (0, 2)
        metadata['represented_diagonal'] = sorted(
            [float_bits(mesh['vertices'][vertices[a]], 64),
             float_bits(mesh['vertices'][vertices[b]], 64)])
    else:
        assert diagonal is None
    metadata['corners'] = min((corners[i:] + corners[:i] for i in range(len(corners))), key=encoded)
    return metadata


def edge_record(mesh, owner):
    edge = mesh['edges'][str(owner)]
    result = dict(edge, vertices=sorted(float_bits(mesh['vertices'][str(vertex)], 64)
                                       for vertex in edge['vertices']))
    if 'crease' in result:
        result['crease'] = float_bits(result['crease'], 32)
    return result


def canonical_mesh(mesh):
    """Exact geometry/attribute correspondence without generated allocation IDs."""
    assert set(mesh) <= {'vertices', 'faces', 'edges', 'next_id', 'game_attributes'}
    points = [tuple(float_bits(point, 64)) for point in mesh['vertices'].values()]
    assert len(set(points)) == len(points), 'fixture requires unambiguous exact vertex correspondence'
    attributes = mesh.get('game_attributes', {})
    assert set(attributes) <= {'uv1', 'colors'}, set(attributes)
    assert all(set(values) <= set(mesh['faces']) for values in attributes.values())
    triangles = []
    for face in mesh['faces'].values():
        vertices = [float_bits(mesh['vertices'][str(vertex)], 64) for vertex in face['vertices']]
        if len(vertices) == 3:
            indices = [(0, 1, 2)]
        elif face.get('quad_diagonal') == 'one_three':
            indices = [(0, 1, 3), (1, 2, 3)]
        else:
            indices = [(0, 1, 2), (0, 2, 3)]
        for indices_ in indices:
            tri = [vertices[index] for index in indices_]
            triangles.append(min((tri[i:] + tri[:i] for i in range(3)), key=encoded))
    return dict(vertices=sorted(float_bits(point, 64) for point in mesh['vertices'].values()),
                faces=sorted((face_record(mesh, owner) for owner in mesh['faces']), key=encoded),
                edges=sorted((edge_record(mesh, owner) for owner in mesh['edges']), key=encoded),
                oriented_triangles=sorted(triangles, key=encoded))


def canonical_outputs(mesh, outputs):
    """Compare every retained feature output role, including its entity kind."""
    result = {}
    for name, selection in outputs.items():
        if not name.startswith(('roof.', 'roof_stage.')):
            continue
        entities = []
        for entity in selection['entities']:
            kind, owner = entity['kind'], str(entity['id'])
            if kind == 'vertex':
                record = float_bits(mesh['vertices'][owner], 64)
            elif kind == 'edge':
                record = edge_record(mesh, owner)
            else:
                assert kind == 'face'
                record = face_record(mesh, owner)
            entities.append(dict(kind=kind, value=record))
        result[name] = sorted(entities, key=encoded)
    assert 'roof.faces' in result and 'roof_stage.faces' in result
    return result


def published_unchanged(before, after):
    """Prepared/rejected work may reserve IDs but cannot publish any content."""
    assert after['next_id'] >= before['next_id']
    assert encoded({key: value for key, value in before.items() if key != 'next_id'}) == encoded({
        key: value for key, value in after.items() if key != 'next_id'})


def request_sequence(records, folder):
    """Normalize private tokens and output paths for paired executor requests."""
    tokens = {}

    def normalize(value):
        if isinstance(value, list):
            return [normalize(item) for item in value]
        if isinstance(value, dict):
            return {key: normalize(item) for key, item in value.items()}
        if isinstance(value, str):
            if value.startswith('precise:'):
                return tokens.setdefault(value, f'<private-token-{len(tokens)}>')
            return value.replace(str(folder), '<session-output>')
        return value

    return [normalize(record['request']) for record in records]


def native_snapshot(client, path):
    client.call(dict(command='precise_save', path=str(path)))
    return json.loads(path.read_text())['payload']


def entity_set(mesh):
    return {(kind, int(owner)) for kind, field in [('vertex', 'vertices'), ('edge', 'edges'), ('face', 'faces')]
            for owner in mesh[field]}


def capture(client, folder, label, spec, revision, fixed_source, untouched, backend):
    """Retain the live stack, unchanged geometry oracles and actual GLB decode."""
    output = folder / label
    output.mkdir()
    native = native_snapshot(client, output / 'canopy.precise.json')
    mesh = client.call(dict(command='precise_get_mesh'))['mesh']
    assert mesh_bits(mesh) == mesh_bits(native['content']['mesh']) and native['revision'] == revision
    stack = native['content']['feature_stack']
    assert encoded(stack['source']) == encoded(fixed_source), 'immutable source changed during regeneration'
    features = stack['features']
    assert [feature['name'] for feature in features] == ['roof', 'roof_stage']
    assert features[0]['operation']['thickness'] == spec['controls']['roof_thickness']
    assert features[1]['operation']['params'] == dict(matrix=IDENTITY, offset=[16, 0, 0])
    receipt = native['history'][native['cursor'] - 1]['receipt']
    assert receipt['backend'] == backend
    assert [entry['program_step'] for entry in receipt['provenance']] == ['$base', 'roof', 'roof_stage']
    reset, *feature_provenance = receipt['provenance']
    previous = entity_set(native['history'][native['cursor'] - 1]['before']['mesh'])
    source_entities = entity_set(fixed_source['mesh'])
    assert {(entity['kind'], entity['id']) for entity in reset['created']} == source_entities - previous
    assert {(entity['kind'], entity['id']) for entity in reset['removed']} == previous - source_entities
    assert reset['output_roles'] == reset['face_ancestry'] == {}
    assert all(entry['backend'] == backend for entry in feature_provenance)
    report, parts = geometry(client, spec, mesh)
    for name, original in untouched.items():
        assert without_allocator(mesh_bits(parts[name]['mesh'])) == without_allocator(mesh_bits(original)), name
    exports, export_bytes = {}, {}
    for instance in spec['assembly']['instances']:
        name = instance['name']
        path = output / f'{name}.glb'
        placement = instance['placement']['frame']['translation']
        part = parts[name]['mesh']
        engine = client.call(dict(command='precise_export_glb', expected_revision=revision,
            target=target(name, 'faces', len(part['faces'])), path=str(path), placement=placement,
            options=dict(materials=spec['materials']), max_world_error=EXPORT_TOLERANCE))
        exports[name] = dict(engine=engine,
            independent=audit_export(path, part, placement, spec['controls'], name))
        export_bytes[name] = path.read_bytes()
    inspection = client.call(dict(command='precise_inspect_features', expected_revision=revision))
    assert inspection['executor'] == 'cpu_inspection' and inspection['published'] is False
    assert inspection['report']['active'] and inspection['report']['mesh_downloaded'] is False
    assert encoded(inspection['report']['features']) == encoded(features)
    assert inspection['report']['frozen_weight_domains'] == stack['frozen_weight_domains'] == {}
    save(output / 'feature-inspection.json', inspection)
    save(output / 'mesh.json', mesh)
    result = dict(revision=revision, thickness=spec['controls']['roof_thickness'],
        geometry=report, exports=exports, immutable_source_sha256=digest(fixed_source),
        features=features, construction_backend=receipt['backend'],
        recomputed_feature_steps=[entry['program_step'] for entry in feature_provenance],
        source_reset=dict(provenance=reset, executor_dispatch=False,
                          work='CPU immutable source restore and generated entity retirement'),
        feature_provenance=feature_provenance, untouched_geometry_attributes_and_ids_exact=True)
    save(output / 'report.json', result)
    return result, native, export_bytes


def run_session(binary, folder, reference):
    folder.mkdir()
    client = Client(binary, folder, reference, recording_mode='jsonl')
    report = dict(status='running', scope='original canopy, thickness-only persistent edit')
    meshes, outputs, exports, sources = {}, {}, {}, {}
    try:
        caps = client.call(dict(command='capabilities'))
        assert (caps['backend'] == 'explicit-reference') == reference
        if not reference:
            assert caps.get('adapter'), 'actual GPU adapter is required'
        report.update(backend=caps['backend'], adapter=caps.get('adapter'))
        for command in ('precise_apply', 'precise_prepare', 'precise_inspect_features'):
            save(folder / f'{command}.json', client.call(dict(command='describe_command', command_name=command)))
        for operation in ('precise_quad_shell', 'precise_place'):
            save(folder / f'{operation}.json', client.call(dict(
                command='describe_operation', operation=operation)))
        spec = recipe(False)
        client.call(build(source_program(spec)))
        ordinary = client.call(dict(command='get_mesh'))['mesh']
        widened = copy.deepcopy(ordinary)
        widened['vertices'] = {key: [struct.unpack('<f', struct.pack('<f', x))[0] for x in point]
                              for key, point in ordinary['vertices'].items()}
        client.call(dict(command='apply', request_id='bake-once', expected_revision=1,
                         commands=[dict(command='bake_program')]))
        client.call(dict(command='precise_begin', expected_revision=2))
        assert mesh_bits(client.call(dict(command='precise_get_mesh'))['mesh']) == mesh_bits(widened)
        initial = native_snapshot(client, folder / 'source.precise.json')
        untouched = {name: extract(widened, client.call(dict(command='precise_resolve',
            target=target(name, 'faces', count)))['selection'])
            for name, count in [('gutter', 12), ('unrelated', 10)]}
        define = dict(command='precise_apply', request_id='define-features',
                      expected_revision=0, commands=[feature_command()])
        preview = client.call(dict(define, command='precise_prepare'))
        published_unchanged(initial, native_snapshot(client, folder / 'define-preview.precise.json'))
        client.call(dict(command='precise_discard', token=preview['token']))
        client.call(dict(command='precise_commit', token=preview['token']), ok=False)
        published_unchanged(initial, native_snapshot(client, folder / 'define-discard.precise.json'))
        preview = client.call(dict(define, command='precise_prepare'))
        client.call(dict(command='precise_commit', token=preview['token']))
        baseline = native_snapshot(client, folder / 'baseline-live.precise.json')
        expected_content = copy.deepcopy(preview['preview'])
        expected_content['mesh'] = mesh_bits(expected_content['mesh'])
        actual_content = copy.deepcopy(baseline['content'])
        actual_content['mesh'] = mesh_bits(actual_content['mesh'])
        expected_content['feature_stack']['source']['mesh'] = mesh_bits(
            expected_content['feature_stack']['source']['mesh'])
        actual_content['feature_stack']['source']['mesh'] = mesh_bits(
            actual_content['feature_stack']['source']['mesh'])
        assert encoded(actual_content) == encoded(expected_content)
        fixed_source = baseline['content']['feature_stack']['source']
        assert without_allocator(mesh_bits(fixed_source['mesh'])) == without_allocator(mesh_bits(widened))
        for key in ('selections', 'outputs'):
            assert fixed_source[key] == initial['content'][key]
        replay = client.call(define)
        assert replay['receipt']['replayed'] and replay['current_revision'] == 1
        published_unchanged(baseline, native_snapshot(client, folder / 'define-replay.precise.json'))
        report['stages'] = {}
        for label, value, revision in [('baseline', 0.1, 1), ('changed', 0.12, 2), ('returned', 0.1, 5)]:
            if label != 'baseline':
                request = dict(command='precise_apply', request_id=f'thickness-{label}',
                               expected_revision=revision - 1, commands=[thickness_command(value)])
                if label == 'changed':
                    before = native_snapshot(client, folder / 'edit-before.precise.json')
                    preview = client.call(dict(request, command='precise_prepare'))
                    published_unchanged(before, native_snapshot(client, folder / 'edit-preview.precise.json'))
                    client.call(dict(command='precise_discard', token=preview['token']))
                    published_unchanged(before, native_snapshot(client, folder / 'edit-discard.precise.json'))
                    preview = client.call(dict(request, command='precise_prepare'))
                    client.call(dict(command='precise_commit', token=preview['token']))
                    assert mesh_bits(client.call(dict(command='precise_get_mesh'))['mesh']) == mesh_bits(preview['preview']['mesh'])
                else:
                    client.call(request)
                replay = client.call(request)
                assert replay['receipt']['replayed'] and replay['current_revision'] == revision
            result, state, files = capture(client, folder, label, thickness_spec(value),
                revision, fixed_source, untouched, caps['backend'])
            report['stages'][label] = result
            meshes[label], outputs[label], exports[label] = state['content']['mesh'], state['content']['outputs'], files
            sources[label] = state['content']['feature_stack']['source']
            if label == 'changed':
                before = native_snapshot(client, folder / 'invalid-before.precise.json')
                invalid = [thickness_command(-0.1), dict(command='precise_feature_stack', action=dict(
                    action='edit_place', name='roof_stage', params=dict(
                        matrix=[[2, 0, 0], [0, 1, 0], [0, 0, 1]], offset=[16, 0, 0])))]
                for index, command in enumerate(invalid):
                    client.call(dict(command='precise_apply', request_id=f'invalid-{index}',
                                     expected_revision=2, commands=[command]), ok=False)
                    published_unchanged(before, native_snapshot(client, folder / f'invalid-{index}.precise.json'))
                # Reopen at the changed thickness before any return edit. The
                # complete original source and frozen targets must survive.
                path = folder / 'changed' / 'canopy.precise.json'
                client.call(dict(command='precise_load', expected_revision=2, path=str(path)))
                reopened = native_snapshot(client, folder / 'changed-reopened.precise.json')
                assert encoded(reopened) == encoded(state)
                client.call(dict(command='precise_undo', expected_revision=2))
                undone = client.call(dict(command='precise_get_mesh'))['mesh']
                assert without_allocator(mesh_bits(undone)) == without_allocator(mesh_bits(meshes['baseline']))
                client.call(dict(command='precise_redo', expected_revision=3))
                redone = client.call(dict(command='precise_get_mesh'))['mesh']
                assert without_allocator(mesh_bits(redone)) == without_allocator(mesh_bits(meshes['changed']))
        assert canonical_mesh(meshes['baseline']) == canonical_mesh(meshes['returned'])
        assert canonical_outputs(meshes['baseline'], outputs['baseline']) == canonical_outputs(
            meshes['returned'], outputs['returned'])
        assert canonical_mesh(meshes['baseline']) != canonical_mesh(meshes['changed'])
        # One request sequence, one source construction and one bake per session.
        counts = Counter(record['request']['command'] for record in client.records)
        assert counts['precise_begin'] == 1
        assert sum(command['command'] == 'define_program' for record in client.records
                   for command in record['request'].get('commands', [])) == 1
        assert sum(command['command'] == 'bake_program' for record in client.records
                   for command in record['request'].get('commands', [])) == 1
        report.update(status='passed', preview_discard_commit=True, exact_replay=True,
            invalid_edits_atomic=True, changed_native_reopen=True, undo_redo=True,
            immutable_source_and_ids=True, baseline_return_exact_geometry_attributes_and_roles=True,
            generated_ids_reused=meshes['baseline']['faces'].keys() == meshes['returned']['faces'].keys(),
            source_program_builds=1, ordinary_program_bakes=1, request_counts=dict(counts))
        sequence = request_sequence(client.records, folder)
        save(folder / 'paired-request-sequence.json', sequence)
        return report, dict(meshes=meshes, outputs=outputs, exports=exports, sources=sources,
                            requests=sequence)
    except BaseException as error:
        report.update(status='failed', error=str(error) or type(error).__name__)
        raise
    finally:
        try:
            close_client(client, folder)
        except BaseException as error:
            report.update(status='failed', shutdown_error=str(error) or type(error).__name__)
            raise
        finally:
            save(folder / 'report.json', report)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--mode', choices=['reference', 'gpu', 'both'], default='both')
    args = parser.parse_args()
    out = fresh_output(args.out)
    binary = args.binary.resolve()
    paths = subprocess.check_output(['rg', '--files', 'crates', 'scripts',
        'docs/examples/connected-surfaces', 'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml'],
        cwd=ROOT, text=True).splitlines()
    hashes = {path: sha(ROOT / path) for path in paths}
    binary_hash = sha(binary)
    save(out / 'metadata.json', dict(source_sha256=hashes, binary_sha256=binary_hash,
        position_tolerance=POSITION_TOLERANCE, area_tolerance=AREA_TOLERANCE,
        volume_tolerance=VOLUME_TOLERANCE, thickness_tolerance=THICKNESS_TOLERANCE,
        export_position_tolerance=EXPORT_TOLERANCE, optimization='paused',
        scope='original canopy source fixed; precise thickness 0.1 -> 0.12 -> 0.1',
        source_recipe='recipe(False)', multi_control_changed_recipe=False,
        cpu_gpu_comparison='exact native mesh IDs/attributes, outputs, source and GLB for same requests'))
    save(out / 'original.recipe.json', recipe(False))
    save(out / 'source-program.json', source_program(recipe(False)))
    results, snapshots = {}, {}
    try:
        for mode in (['reference', 'gpu'] if args.mode == 'both' else [args.mode]):
            results[mode], snapshots[mode] = run_session(binary, out / mode, mode == 'reference')
        paired = len(results) == 2
        if paired:
            assert snapshots['reference']['exports'] == snapshots['gpu']['exports'], 'paired GLB bytes differ'
            assert encoded({key: value for key, value in snapshots['reference'].items() if key != 'exports'}) == encoded({
                key: value for key, value in snapshots['gpu'].items() if key != 'exports'}), 'paired CPU/GPU content or request sequence differs'
        assert sha(binary) == binary_hash
        assert {path: sha(ROOT / path) for path in hashes} == hashes
        save(out / 'summary.json', dict(status='passed', executors=results,
            exact_cpu_gpu_mesh_outputs_source_glb_and_requests=paired,
            frozen_hashes_verified=True, live_precise_feature_stack=True,
            scalar_program_precise_operations=False, optimization='paused'))
    except BaseException as error:
        save(out / 'summary.json', dict(status='failed', error=str(error) or type(error).__name__, completed=results))
        raise


if __name__ == '__main__':
    main()
