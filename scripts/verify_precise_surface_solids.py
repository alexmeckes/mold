#!/usr/bin/env python3
"""Check the original canopy through explicit precise shell, placement and export.

The original authored controls and geometry gates are imported unchanged. This
driver intentionally uses an explicit baked-program/precise-document boundary;
it does not claim that precise operations run inside Scalar programs.
"""
import argparse
import copy
from collections import Counter
import json
import math
import struct
import subprocess
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from connected_surface_canopy import IDENTITY, PARTS, recipe, target, union
from verify_connected_surfaces import (
    AREA_TOLERANCE, POSITION_TOLERANCE, THICKNESS_TOLERANCE, VOLUME_TOLERANCE,
    expected_geometry, quad_triangles, shell_diagnostics, thickness_measurement,
)
from verify_core_primitive_composition import build
from verify_environment_courtyard import close_client, sha
from verify_planar_offset_modeling import audit, compare_points
from verify_rail_guided_surfaces import mesh_triangles, surface_area, signed_volume

EXPORT_TOLERANCE = 4e-7


def source_program(spec):
    program = copy.deepcopy(spec['program'])
    steps = [step for step in program['steps'] if step['name'] not in ('roof', 'roof_stage')]
    start = next(i for i, step in enumerate(steps) if step['name'] == 'roof_sheet')
    end = next(i for i, step in enumerate(steps) if step['name'] == 'fascia') + 1
    # Construct and stage independent consumers first: without ordinary roof
    # staging, the gutter's temporary construction position touches the roof.
    # Each retained step and every source operand remains byte-for-byte equal.
    program['steps'] = steps[:start] + steps[end:] + steps[start:end]
    return program


def shell_target():
    return union([target('roof_sheet', 'faces', 16),
                  target('lip_sheet', 'faces', 4),
                  target('fascia', 'side_faces', 4)], 24)


def shell_command(controls):
    return dict(command='apply_to_target', target=shell_target(), output_prefix='roof',
                operation=dict(kind='precise_quad_shell', params=dict(
                    thickness=controls['roof_thickness'], placement='inward', weights=[])))


def placement_command():
    return dict(command='apply_to_target', target=target('roof', 'faces', 68),
                output_prefix='roof_stage', operation=dict(kind='precise_place',
                    params=dict(matrix=IDENTITY, offset=[16, 0, 0])))


def extract(mesh, selection):
    ids = {str(entity['id']) for entity in selection['entities']
           if entity['kind'] == 'face'}
    faces = {key: face for key, face in mesh['faces'].items() if key in ids}
    vertices = {str(vertex) for face in faces.values() for vertex in face['vertices']}
    boundaries = {tuple(sorted((a, b))) for face in faces.values()
                  for a, b in zip(face['vertices'], face['vertices'][1:] + face['vertices'][:1])}
    result = dict(vertices={key: value for key, value in mesh['vertices'].items()
                            if key in vertices}, faces=faces,
                  edges={key: value for key, value in mesh['edges'].items()
                         if tuple(sorted(value['vertices'])) in boundaries},
                  next_id=mesh['next_id'])
    if 'game_attributes' in mesh:
        result['game_attributes'] = {
            channel: {key: value for key, value in values.items() if key in ids}
            for channel, values in mesh['game_attributes'].items()}
    return result


def resolve_parts(client, mesh):
    counts = dict(roof=68, gutter=12, unrelated=10)
    return {name: dict(mesh=extract(mesh, client.call(dict(command='precise_resolve',
            target=target(name, 'faces', counts[name])))['selection'])) for name in PARTS}


def geometry(client, spec, mesh):
    parts = resolve_parts(client, mesh)
    reports = {}
    # Same original geometric expectations and gates. The old wrapper also
    # requires f32 assembly frames, whereas this path exports explicit f64
    # placement. That placement is audited from actual GLB data below.
    for index, name in enumerate(PARTS, 1):
        part = parts[name]['mesh']
        report = audit(part)
        points, faces = expected_geometry(spec['controls'], name)
        expected = [[p[0] + 16 * index, p[1], p[2]] for p in points]
        report['max_position_error'] = compare_points(part, expected, POSITION_TOLERANCE)
        assert report['components'] == 1
        expected_area = surface_area(quad_triangles(points, faces))
        area = surface_area(mesh_triangles(part))
        assert abs(area - expected_area) <= AREA_TOLERANCE
        report.update(expected_surface_area=expected_area, surface_area=area,
                      area_error=abs(area - expected_area))
        if name == 'gutter':
            assert report['boundary_edges'] == 14 and report['boundary_loops'] == 1
            assert report['euler_characteristic'] == 1 and len(part['faces']) == 12
            assert all(len(face['vertices']) == 4 for face in part['faces'].values())
            report.pop('signed_volume')
            report['open_sheet'] = True
        else:
            assert report['boundary_edges'] == 0 and report['euler_characteristic'] == 2
            expected_volume = signed_volume(quad_triangles(points, faces))
            volume = signed_volume(mesh_triangles(part))
            assert expected_volume > 0 and abs(volume - expected_volume) <= VOLUME_TOLERANCE
            report.update(expected_volume=expected_volume, signed_volume=volume,
                          volume_error=abs(volume - expected_volume))
        if name == 'roof':
            assert report['counts'] == [70, 136, 68]
            thickness = thickness_measurement(part, spec['controls'], 16)
            assert thickness['thickness_passed'], thickness
            report.update(thickness)
        displaced = copy.deepcopy(part)
        next(iter(displaced['vertices'].values()))[0] += 0.01
        try:
            compare_points(displaced, expected, POSITION_TOLERANCE)
        except AssertionError:
            report['negative_displacement_calibration_rejected'] = True
        else:
            raise AssertionError('position oracle accepted displacement')
        reports[name] = report
    return reports, parts


def glb_triangles(path):
    """Decode stored f32 POSITION buffers and complete serialized glTF node TRS.

    Returns oriented Z-up world triangles. Uses f64 node evaluation; consumer-specific
    GPU world arithmetic is deliberately outside this mathematical decode.
    """
    data = path.read_bytes()
    magic, version, size = struct.unpack_from('<III', data)
    assert magic == 0x46546C67 and version == 2 and size == len(data)
    offset = 12
    chunks = {}
    while offset < size:
        length, kind = struct.unpack_from('<II', data, offset)
        chunks[kind] = data[offset + 8:offset + 8 + length]
        offset += 8 + length
    document = json.loads(chunks[0x4E4F534A])
    binary = chunks[0x004E4942]

    def apply(node, point):
        if 'matrix' in node:
            matrix = node['matrix']
            return [sum(matrix[column * 4 + row] * point[column] for column in range(3))
                    + matrix[12 + row] for row in range(3)]
        scaled = [p * s for p, s in zip(point, node.get('scale', [1, 1, 1]))]
        x, y, z, w = node.get('rotation', [0, 0, 0, 1])
        cross = [y * scaled[2] - z * scaled[1], z * scaled[0] - x * scaled[2],
                 x * scaled[1] - y * scaled[0]]
        second = [y * cross[2] - z * cross[1], z * cross[0] - x * cross[2],
                  x * cross[1] - y * cross[0]]
        return [scaled[k] + 2 * (w * cross[k] + second[k]) + node.get('translation', [0, 0, 0])[k]
                for k in range(3)]

    triangles = []

    def visit(index, ancestors):
        node = document['nodes'][index]
        chain = [node] + ancestors
        if 'mesh' in node:
            for primitive in document['meshes'][node['mesh']]['primitives']:
                # This reader deliberately accepts the owned exporter contract.
                assert primitive.get('mode', 4) == 4, 'export primitive is not TRIANGLES'
                assert 'indices' not in primitive, 'indexed export is outside this reader contract'
                accessor = document['accessors'][primitive['attributes']['POSITION']]
                assert accessor['componentType'] == 5126 and accessor['type'] == 'VEC3'
                assert accessor['count'] > 0 and accessor['count'] % 3 == 0
                points = []
                view = document['bufferViews'][accessor['bufferView']]
                begin = view.get('byteOffset', 0) + accessor.get('byteOffset', 0)
                for index in range(accessor['count']):
                    point = struct.unpack_from('<fff', binary, begin + index * view.get('byteStride', 12))
                    for transform in chain:
                        point = apply(transform, point)
                    points.append([point[0], -point[2], point[1]])
                triangles.extend(tuple(points[i:i + 3]) for i in range(0, len(points), 3))
        for child in node.get('children', []):
            visit(child, chain)

    for root in document['scenes'][document.get('scene', 0)]['nodes']:
        visit(root, [])
    assert triangles
    return triangles


def glb_points(path):
    return [point for triangle in glb_triangles(path) for point in triangle]


def audit_oriented_triangles(triangles, mesh, placement):
    """Match unique source vertices and compare complete oriented triangle multisets.

    Cyclic corner rotations preserve winding; reversed corners, missing/duplicate
    triangles and different connectivity reject even if every point is retained.
    This bounded fixture has distinct source vertices separated beyond tolerance.
    """
    expected_points = {str(vertex): [point[k] + placement[k] for k in range(3)]
                       for vertex, point in mesh['vertices'].items()}

    def canonical(triangle):
        return min(tuple(triangle[i:] + triangle[:i]) for i in range(3))

    expected = []
    for face in mesh['faces'].values():
        vertices = [str(vertex) for vertex in face['vertices']]
        assert not face.get('hole_starts') and len(vertices) in (3, 4)
        if len(vertices) == 3:
            indices = [(0, 1, 2)]
        elif face.get('quad_diagonal') == 'one_three':
            indices = [(0, 1, 3), (1, 2, 3)]
        else:
            assert face.get('quad_diagonal') in (None, 'zero_two')
            indices = [(0, 1, 2), (0, 2, 3)]
        expected.extend(canonical([vertices[i] for i in tri]) for tri in indices)
    actual = []
    for triangle in triangles:
        assert len(triangle) == 3
        mapped = []
        for point in triangle:
            matches = [vertex for vertex, expected_point in expected_points.items()
                       if math.dist(point, expected_point) <= EXPORT_TOLERANCE]
            assert len(matches) == 1, ('export corner does not identify one source vertex', point, matches)
            mapped.append(matches[0])
        assert len(set(mapped)) == 3, ('collapsed export triangle', mapped)
        actual.append(canonical(mapped))
    assert Counter(actual) == Counter(expected), 'export oriented triangle multiset differs from source'
    return dict(oriented_triangle_count=len(actual), oriented_triangle_multiset_passed=True)


def audit_export(path, mesh, placement, controls, name):
    triangles = glb_triangles(path)
    oriented = audit_oriented_triangles(triangles, mesh, placement)
    points = [point for triangle in triangles for point in triangle]
    expected = [[p[k] + placement[k] for k in range(3)] for p in mesh['vertices'].values()]
    forward = max(min(math.dist(p, q) for q in points) for p in expected)
    reverse = max(min(math.dist(p, q) for q in expected) for p in points)
    assert max(forward, reverse) <= EXPORT_TOLERANCE, (name, forward, reverse)
    report = dict(oriented, decoded_world_position_error=max(forward, reverse),
                  tolerance=EXPORT_TOLERANCE, position_corners=len(points),
                  node_evaluation='f64 mathematical TRS from serialized file')
    if name == 'roof':
        # Undo only the original instance placement for the unchanged staged oracle.
        restored = {str(i): [point[k] - placement[k] for k in range(3)]
                    for i, point in enumerate(points)}
        thickness = thickness_measurement(dict(vertices=restored), controls, 16)
        assert thickness['thickness_passed'], thickness
        report.update(thickness)
    return report


def export_viewer(folder, spec, backend):
    """Display audited export triangles; this snapshot is never republished."""
    from verify_environment_cottage import write_view

    snapshot = dict(document='precise-canopy-export', revision=3, backend=backend,
                    positions=[], triangles=[], triangle_faces=[], corner_normals=[],
                    faces=[], edges=[])
    for material, name in enumerate(PARTS):
        face = dict(id=name, instance=name, part=name, material=material)
        snapshot['faces'].append(face)
        for points in glb_triangles(folder / f'{name}.glb'):
            first = len(snapshot['positions'])
            snapshot['positions'].extend(points)
            snapshot['triangles'].append([first, first + 1, first + 2])
            snapshot['triangle_faces'].append(name)
            a = [points[1][k] - points[0][k] for k in range(3)]
            b = [points[2][k] - points[0][k] for k in range(3)]
            normal = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2],
                      a[0] * b[1] - a[1] * b[0]]
            length = math.sqrt(sum(x * x for x in normal))
            normal = [x / length for x in normal]
            snapshot['corner_normals'].append([normal, normal, normal])
            snapshot['edges'].extend([[first, first + 1], [first + 1, first + 2], [first + 2, first]])
    snapshot['edge_count'] = len(snapshot['edges'])
    path = folder / 'viewer.html'
    write_view(path, snapshot, spec['materials'])
    text = path.read_text().replace('Cottage environment · assembled parts', 'Precise canopy · decoded GLB')
    text = text.replace('Assembly preview. Parts may deliberately overlap; this is not a mesh union. Edit the saved program and assembly through the headless API.',
                        'Display of independently decoded GLB triangles. Geometry was checked headlessly; this viewer is not visual acceptance.')
    path.write_text(text)


def run_variant(binary, folder, reference, spec):
    folder.mkdir()
    client = Client(binary, folder, reference, recording_mode='jsonl')
    report = dict(status='running')
    try:
        capabilities = client.call(dict(command='capabilities'))
        report['backend'] = capabilities['backend']
        report['adapter'] = capabilities.get('adapter')
        assert (capabilities['backend'] == 'explicit-reference') == reference
        client.call(build(source_program(spec)))
        source = client.call(dict(command='get_mesh'))['mesh']
        # Ordinary JSON prints f32 values compactly; precise entry widens their
        # exact binary32 values, rather than preserving those decimal spellings.
        source['vertices'] = {key: [struct.unpack('<f', struct.pack('<f', x))[0] for x in point]
                              for key, point in source['vertices'].items()}
        client.call(dict(command='apply', request_id='bake', expected_revision=1,
                         commands=[dict(command='bake_program')]))
        client.call(dict(command='precise_begin', expected_revision=2))
        assert client.call(dict(command='precise_get_mesh'))['mesh'] == source
        for operation in ('precise_quad_shell', 'precise_place'):
            save(folder / f'{operation}.json', client.call(dict(command='describe_operation', operation=operation)))
        commands = [shell_command(spec['controls']), placement_command()]
        request = dict(command='precise_apply', request_id='canopy', expected_revision=0, commands=commands)
        prepared = client.call(dict(request, command='precise_prepare'))
        assert client.call(dict(command='precise_get_mesh'))['mesh'] == source
        client.call(dict(command='precise_discard', token=prepared['token']))
        prepared = client.call(dict(request, command='precise_prepare'))
        client.call(dict(command='precise_commit', token=prepared['token']))
        final = client.call(dict(command='precise_get_mesh'))['mesh']
        assert final == prepared['preview']['mesh']
        client.call(request)  # Recover the exact recorded request despite its old revision.
        assert client.call(dict(command='precise_get_mesh'))['mesh'] == final
        report['geometry'], parts = geometry(client, spec, final)
        for name in ('gutter', 'unrelated'):
            for field in ('vertices', 'faces', 'edges'):
                assert all(source[field][key] == value for key, value in parts[name]['mesh'][field].items())
            for channel in ('colors', 'uv1'):
                old = source.get('game_attributes', {}).get(channel, {})
                new = parts[name]['mesh'].get('game_attributes', {}).get(channel, {})
                assert new == {key: old[key] for key in parts[name]['mesh']['faces'] if key in old}
        invalid = dict(request, request_id='invalid', expected_revision=1,
                       commands=[dict(placement_command(), operation=dict(kind='precise_place',
                           params=dict(matrix=[[2, 0, 0], [0, 1, 0], [0, 0, 1]], offset=[0, 0, 0])))])
        client.call(invalid, ok=False)
        assert client.call(dict(command='precise_get_mesh'))['mesh'] == final
        client.call(dict(command='precise_undo', expected_revision=1))
        undone = client.call(dict(command='precise_get_mesh'))['mesh']
        assert all(undone[field] == source[field] for field in ('vertices', 'faces', 'edges'))
        client.call(dict(command='precise_redo', expected_revision=2))
        assert client.call(dict(command='precise_get_mesh'))['mesh'] == final
        checkpoint = folder / 'canopy.precise.json'
        client.call(dict(command='precise_save', path=str(checkpoint)))
        client.call(dict(command='precise_load', path=str(checkpoint), expected_revision=3))
        assert client.call(dict(command='precise_get_mesh'))['mesh'] == final
        report['exports'] = {}
        export_bytes = {}
        for instance in spec['assembly']['instances']:
            name = instance['name']
            path = folder / f'{name}.glb'
            placement = instance['placement']['frame']['translation']
            count = len(parts[name]['mesh']['faces'])
            exported = client.call(dict(command='precise_export_glb', expected_revision=3,
                target=target(name, 'faces', count), path=str(path), placement=placement,
                options=dict(materials=spec['materials']), max_world_error=EXPORT_TOLERANCE))
            report['exports'][name] = dict(engine=exported,
                independent=audit_export(path, parts[name]['mesh'], placement, spec['controls'], name))
            export_bytes[name] = path.read_bytes()
        export_viewer(folder, spec, report['backend'])
        save(folder / 'mesh.json', final)
        report.update(status='passed', preview_discard_commit=True, replay=True,
                      atomic_rejection=True, undo_redo=True, native_recovery=True,
                      unrelated_components_unchanged=True)
        return report, final, export_bytes
    except BaseException as error:
        report.update(status='failed', error=str(error))
        raise
    finally:
        save(folder / 'report.json', report)
        close_client(client, folder)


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
        scope='Explicit program bake, precise shell/place, independently decoded GLB exports'))
    results, meshes, exports, failures, legacy = {}, {}, {}, {}, {}
    try:
        for mode in (['reference', 'gpu'] if args.mode == 'both' else [args.mode]):
            results[mode], meshes[mode], exports[mode] = {}, {}, {}
            legacy[mode] = shell_diagnostics(binary, out / f'{mode}-ordinary-guards',
                mode == 'reference', {'baseline': recipe(False), 'changed': recipe(True)})
            assert all(result['status'] == 'construction_rejected'
                       and 'exceeds dimension-relative f32 placement bound' in result['error']
                       for phases in legacy[mode].values() for result in phases.values())
            for label, changed in [('baseline', False), ('changed', True)]:
                spec = recipe(changed)
                save(out / f'{label}.recipe.json', spec)
                save(out / f'{label}.source-program.json', source_program(spec))
                try:
                    result, mesh, files = run_variant(binary, out / f'{mode}-{label}', mode == 'reference', spec)
                    results[mode][label], meshes[mode][label], exports[mode][label] = result, mesh, files
                except Exception as error:
                    failures[f'{mode}-{label}'] = str(error)
                    results[mode][label] = json.loads((out / f'{mode}-{label}' / 'report.json').read_text())
        assert not failures, failures
        paired = len(results) == 2
        if paired:
            assert meshes['reference'] == meshes['gpu']
            assert exports['reference'] == exports['gpu']
        assert sha(binary) == binary_hash
        assert {path: sha(ROOT / path) for path in hashes} == hashes
        save(out / 'summary.json', dict(status='passed', executors=results,
            exact_cpu_gpu_mesh_and_glb=paired, frozen_hashes_verified=True,
            original_ordinary_precision_rejections_preserved=True,
            live_precise_scalar_program=False, optimization='paused'))
    except BaseException as error:
        save(out / 'summary.json', dict(status='failed', error=str(error), completed=results))
        raise


if __name__ == '__main__':
    main()
