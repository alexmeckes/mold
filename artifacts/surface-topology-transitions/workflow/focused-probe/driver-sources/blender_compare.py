#!/usr/bin/env python3
"""Compare bounded local-modeling fixtures against real native BMesh operators.

Uses the public JSONL protocol for both kernel executors. Existing evidence is
never overwritten. This is a geometry/field comparison, not a benchmark.
"""
import argparse
from collections import Counter
from datetime import datetime, timezone
import hashlib
import json
import math
import platform
from pathlib import Path
import subprocess
import sys
import tempfile

from check import Client, ROOT, save

POSITION_TOLERANCE = 2e-6
FIELD_TOLERANCE = 2e-6
MEASURE_TOLERANCE = 2e-5


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def new_output(requested):
    if requested:
        out = requested.resolve()
        out.mkdir(parents=True, exist_ok=False)
        return out
    parent = ROOT / 'artifacts/local'
    parent.mkdir(parents=True, exist_ok=True)
    return Path(tempfile.mkdtemp(prefix='blender-comparison-', dir=parent))


def obj_input(fixture, path):
    lines = ['# Bounded comparison fixture; one OBJ UV per polygon corner.']
    for point in fixture.get('import_points', fixture['points']):
        lines.append('v ' + ' '.join(map(str, point)))
    faces = []
    uv_index = 1
    for fi, vertices in enumerate(fixture['faces']):
        corners = []
        for ci, vi in enumerate(vertices):
            uv = fixture['uv0'][fi][ci] if 'uv0' in fixture else fixture['points'][vi][:2]
            lines.append('vt ' + ' '.join(map(str, uv)))
            corners.append(f'{vi+1}/{uv_index}')
            uv_index += 1
        faces.append('f ' + ' '.join(corners))
    lines += faces
    path.write_text('\n'.join(lines) + '\n')


def cycle(values):
    values = tuple(values)
    return min(values[i:]+values[:i] for i in range(len(values)))


def kernel_record(mesh):
    assert all(not f.get('hole_starts') for f in mesh['faces'].values()), 'Comparison fan metrics do not support holes'
    ids = list(mesh['vertices'])
    indices = {int(vertex): i for i, vertex in enumerate(ids)}
    attrs = mesh.get('game_attributes', {})
    result = dict(vertices=[mesh['vertices'][v] for v in ids], faces=[], edges=[])
    for face_id, face in mesh['faces'].items():
        result['faces'].append(dict(
            vertices=[indices[v] for v in face['vertices']], uv0=face['corner_uvs'],
            uv1=attrs.get('uv1', {}).get(face_id), colors=attrs.get('colors', {}).get(face_id),
            material=face['material'], smooth=face.get('shading', 'flat') == 'smooth',
            quad_diagonal=face.get('quad_diagonal')))
    for edge in mesh['edges'].values():
        result['edges'].append(dict(vertices=[indices[v] for v in edge['vertices']],
                                    seam=edge['seam'], crease=edge['crease']))
    convex_domain(result)
    result['triangles'] = []
    for face in result['faces']:
        v = face['vertices']
        if face['quad_diagonal'] == 'one_three':
            result['triangles'] += [[v[i] for i in t] for t in [(0, 1, 3), (1, 2, 3)]]
        else:
            result['triangles'] += [[v[0], v[i], v[i+1]] for i in range(1, len(v)-1)]
    return result


def convex_domain(mesh):
    # This runner intentionally supports only its small convex fixture family.
    # Refuse arbitrary --fixtures inputs rather than report invalid fan metrics.
    points = mesh['vertices']
    assert len(points) <= 256 and len({tuple(p) for p in points}) == len(points), 'Comparison requires bounded unique coordinates'
    assert all(math.isfinite(v) and abs(v) <= 10000 for p in points for v in p), 'Comparison coordinate bound'
    for face in mesh['faces']:
        ring = [points[v] for v in face['vertices']]
        assert 3 <= len(ring) <= 64, 'Comparison polygon bound'
        normal = [0., 0., 0.]
        for a, b in zip(ring, ring[1:]+ring[:1]):
            for k in range(3):
                normal[k] += (a[(k+1)%3]-b[(k+1)%3])*(a[(k+2)%3]+b[(k+2)%3])
        drop = max(range(3), key=lambda k: abs(normal[k]))
        axes = [k for k in range(3) if k != drop]
        projected = [[p[k] for k in axes] for p in ring]
        turns = []
        for i, b in enumerate(projected):
            a, c = projected[i-1], projected[(i+1)%len(projected)]
            turns.append((b[0]-a[0])*(c[1]-b[1])-(b[1]-a[1])*(c[0]-b[0]))
        positive = max(turns) > 0 and min(turns) >= -1e-10
        negative = min(turns) < 0 and max(turns) <= 1e-10
        assert positive or negative, 'Comparison fan metrics require convex projected polygons'


def measures(mesh):
    convex_domain(mesh)
    positions = mesh['vertices']
    incidence = Counter()
    for face in mesh['faces']:
        vertices = face['vertices']
        for a, b in zip(vertices, vertices[1:]+vertices[:1]):
            incidence[tuple(sorted((a, b)))] += 1
    area = volume = 0.
    for triangle in mesh['triangles']:
        a, b, c = [positions[i] for i in triangle]
        ab, ac = [[q-p for p, q in zip(a, b)], [q-p for p, q in zip(a, c)]]
        def cross(a, b):
            return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]
        area += math.sqrt(sum(v*v for v in cross(ab, ac)))/2.
        volume += sum(p*q for p, q in zip(a, cross(b, c)))/6.
    return dict(vertices=len(positions), edges=len(mesh['edges']), faces=len(mesh['faces']),
                triangles=len(mesh['triangles']), area=area, signed_volume=volume,
                boundary_edges=sum(n == 1 for n in incidence.values()),
                nonmanifold_edges=sum(n > 2 for n in incidence.values()),
                loose_edges=sum(tuple(sorted(e['vertices'])) not in incidence for e in mesh['edges']),
                euler=len(positions)-len(mesh['edges'])+len(mesh['faces']),
                bounds=dict(min=[min(p[k] for p in positions) for k in range(3)],
                            max=[max(p[k] for p in positions) for k in range(3)]),
                corner_channels={channel: sum(face.get(channel) is not None for face in mesh['faces'])
                                 for channel in ['uv0', 'uv1', 'colors']})


def expected_metrics(actual, expected):
    for key, value in expected.items():
        if key in ['area', 'signed_volume']:
            assert abs(actual[key]-value) <= MEASURE_TOLERANCE, (key, actual[key], value)
        else:
            assert actual[key] == value, (key, actual[key], value)
    assert actual['nonmanifold_edges'] == 0 and actual['loose_edges'] == 0, actual


def vertex_mapping(a, b):
    assert len(a) == len(b), ('vertex count', len(a), len(b))
    unmatched = set(range(len(b)))
    mapping = {}
    maximum = 0.
    for i, point in enumerate(a):
        distances = [(max(abs(p-q) for p, q in zip(point, b[j])), j) for j in unmatched]
        distance, index = min(distances)
        assert distance <= POSITION_TOLERANCE, ('vertex position', point, b[index], distance)
        mapping[i] = index
        maximum = max(maximum, distance)
        unmatched.remove(index)
    return mapping, maximum


def compare(a, b):
    """Compare oriented polygon/edge graphs after a tolerance-bound bijection."""
    mapping, maximum = vertex_mapping(a['vertices'], b['vertices'])
    face_a = {cycle([mapping[i] for i in f['vertices']]): f for f in a['faces']}
    face_b = {cycle(f['vertices']): f for f in b['faces']}
    assert len(face_a) == len(a['faces']) and len(face_b) == len(b['faces']), 'duplicate faces'
    assert face_a.keys() == face_b.keys(), ('oriented face topology mismatch', sorted(face_a), sorted(face_b))
    triangles_a = {cycle([mapping[i] for i in triangle]) for triangle in a.get('triangles', [])}
    triangles_b = {cycle(triangle) for triangle in b.get('triangles', [])}
    edges_a = {tuple(sorted(mapping[i] for i in e['vertices'])): e for e in a['edges']}
    edges_b = {tuple(sorted(e['vertices'])): e for e in b['edges']}
    assert len(edges_a) == len(a['edges']) and len(edges_b) == len(b['edges']), 'duplicate edges'
    assert edges_a.keys() == edges_b.keys(), 'edge topology mismatch'
    mismatches = {channel: [] for channel in ['uv0', 'uv1', 'colors', 'material', 'smooth']}
    for face_key, fa in face_a.items():
        fb = face_b[face_key]
        for channel in ['uv0', 'uv1', 'colors']:
            if fa.get(channel) is None or fb.get(channel) is None:
                if fa.get(channel) != fb.get(channel):
                    mismatches[channel].append(list(face_key))
                continue
            va = {mapping[v]: value for v, value in zip(fa['vertices'], fa[channel])}
            vb = dict(zip(fb['vertices'], fb[channel]))
            if any(max(abs(p-q) for p, q in zip(va[v], vb[v])) > FIELD_TOLERANCE for v in va):
                mismatches[channel].append(list(face_key))
        for channel in ['material', 'smooth']:
            if fa[channel] != fb[channel]:
                mismatches[channel].append(list(face_key))
    policies = []
    seam_changes = []
    crease_changes = []
    for edge_key, ea in edges_a.items():
        eb = edges_b[edge_key]
        if ea['seam'] != eb['seam']:
            seam_changes.append(dict(vertices=list(edge_key), native=ea['seam'], kernel=eb['seam']))
        if abs(ea['crease']-eb['crease']) > FIELD_TOLERANCE:
            crease_changes.append(dict(vertices=list(edge_key), native=ea['crease'], kernel=eb['crease']))
        if ea['seam'] != eb['seam'] or abs(ea['crease']-eb['crease']) > FIELD_TOLERANCE:
            policies.append(list(edge_key))
    return dict(geometry_and_oriented_polygon_topology_match=True,
                maximum_position_error=maximum,
                derived_triangle_topology_match=triangles_a == triangles_b,
                corner_field_mismatch_faces={k: len(v) for k, v in mismatches.items()},
                edge_policy_mismatch_count=len(policies),
                mismatch_faces=mismatches, mismatch_edges=policies, seam_changes=seam_changes, crease_changes=crease_changes)


def kernel_fixture(binary, output, fixture, fields, reference):
    output.mkdir()
    client = Client(binary, output, reference)
    revision = 0
    serial = 0
    try:
        caps = client.call(dict(command='capabilities'))
        if reference:
            assert caps['backend'] == 'explicit-reference', caps
        else:
            assert caps['backend'] != 'explicit-reference' and caps['adapter'], caps
        source_obj = output / 'input.obj'
        obj_input(fixture, source_obj)
        imported = client.call(dict(command='import_obj', path=str(source_obj), expected_revision=0))
        revision = imported['revision']
        source = client.call(dict(command='get_mesh'))['mesh']
        # Resolve the import's live entities by coordinates and complete oriented
        # face boundaries. Numeric IDs are never authored into fixture inputs.
        input_points = fixture.get('import_points', fixture['points'])
        vertices = {i: int(next(v for v, p in source['vertices'].items() if p == point))
                    for i, point in enumerate(input_points)}
        face_map = {cycle(f['vertices']): int(i) for i, f in source['faces'].items()}
        faces = [face_map[cycle([vertices[i] for i in ring])] for ring in fixture['faces']]
        edge_map = {tuple(sorted(e['vertices'])): int(i) for i, e in source['edges'].items()}

        def apply(operations, ok=True):
            nonlocal revision, serial
            serial += 1
            response = client.call(dict(command='apply', request_id=f'fixture-{serial}',
                                       expected_revision=revision, commands=[dict(command='operation',
                                       operation=operation) for operation in operations]), ok=ok)
            if ok:
                revision = response['current_revision']
            return response

        setup = [dict(kind='set_material', parameters=dict(faces=faces, material=fields['material'])),
                 dict(kind='set_face_shading', parameters=dict(faces=faces, shading='smooth')),
                 dict(kind='game', parameters=dict(kind='edit', faces=faces,
                      edit=dict(kind='project_uv', channel=1,
                                projection=dict(kind='planar', origin=[0, 0, 0], u=[1, 0, 0], v=[0, 1, 0])))),
                 dict(kind='game', parameters=dict(kind='edit', faces=faces,
                      edit=dict(kind='set_colors', rgba=fields['color'])))]
        geometry_setup = []
        if 'quad_diagonal' in fixture:
            geometry_setup.append(dict(kind='set_quad_diagonal', parameters=dict(faces=faces,
                                                                       diagonal=fixture['quad_diagonal'])))
            for i, point in enumerate(fixture['points']):
                delta = [a-b for a, b in zip(point, input_points[i])]
                if any(delta):
                    geometry_setup.append(dict(kind='transform', parameters=dict(vertices=[vertices[i]],
                                 matrix=[[1, 0, 0], [0, 1, 0], [0, 0, 1]], offset=delta)))
        if 'source_edge_policy' in fixture:
            setup.append(dict(kind='set_edge_attributes', parameters=dict(
                edges=list(edge_map.values()), **fixture['source_edge_policy'])))
        if 'protected_edge_indices' in fixture:
            setup.append(dict(kind='set_edge_attributes', parameters=dict(
                edges=[edge_map[tuple(sorted((vertices[a], vertices[b])))]
                       for a, b in fixture['protected_edge_indices']], seam=True, crease=0.)))
        apply(geometry_setup + setup)
        source = client.call(dict(command='get_mesh'))['mesh']
        save(output / 'source.json', source)
        operation = dict(fixture['operation'])
        kind = operation.pop('kind')
        if kind in ['shrink_fatten', 'vertex_slide', 'rip_vertices', 'dissolve_vertices']:
            operation['vertices'] = [vertices[i] for i in operation.pop('vertex_indices')]
            if kind == 'vertex_slide':
                operation['rails'] = [[vertices[a], vertices[b]] for a, b in operation.pop('rail_indices')]
            if kind == 'rip_vertices':
                operation['side_faces'] = [faces[i] for i in operation.pop('side_face_indices')]
        elif kind in ['spin_extrude', 'rip_edges', 'triangles_to_quads', 'dissolve_edges_region']:
            operation['edges'] = [edge_map[tuple(sorted((vertices[a], vertices[b])))]
                                  for a, b in operation.pop('edge_indices')]
            if kind == 'rip_edges':
                operation['side_faces'] = [faces[i] for i in operation.pop('side_face_indices')]
        else:
            operation['faces'] = faces
        before_revision = client.call(dict(command='inspect'))['revision']
        rejected = fixture['comparison'] == 'kernel_rejects'
        response = apply([dict(kind=kind, parameters=operation)], ok=not rejected)
        result = client.call(dict(command='get_mesh'))['mesh']
        save(output / 'result.json', result)
        if rejected:
            assert result == source, 'Rejected operation changed the published mesh'
            assert client.call(dict(command='inspect'))['revision'] == before_revision, 'Rejected operation changed the revision'
            assert fixture['kernel_error'] in json.dumps(response), response
        else:
            assert client.call(dict(command='intersections'))['intersections'] == [], 'candidate intersection'
        return dict(backend=caps['backend'], adapter=caps['adapter'], source=source,
                    result=result, response=response, rejected=rejected)
    finally:
        client.close()


def affine_join_domain(mesh):
    """Keep native free-tessellation joins limited to planar affine fixtures."""
    for face in mesh['faces']:
        assert len(face['vertices']) == 4, 'Native join baseline requires quads'
        points = [mesh['vertices'][v] for v in face['vertices']]
        a, b, c = points[:3]
        ab = [q-p for p, q in zip(a, b)]
        ac = [q-p for p, q in zip(a, c)]
        aa, bb, cc = sum(v*v for v in ab), sum(v*v for v in ac), sum(u*v for u, v in zip(ab, ac))
        determinant = aa*bb-cc*cc
        assert determinant > 0, 'Degenerate join fixture'
        normal = [ab[1]*ac[2]-ab[2]*ac[1], ab[2]*ac[0]-ab[0]*ac[2], ab[0]*ac[1]-ab[1]*ac[0]]
        for i, point in enumerate(points):
            q = [x-y for x, y in zip(point, a)]
            assert abs(sum(x*y for x, y in zip(q, normal))) <= POSITION_TOLERANCE*math.sqrt(determinant), 'Native join baseline cannot prove warped tessellation parity'
            qa, qb = sum(x*y for x, y in zip(q, ab)), sum(x*y for x, y in zip(q, ac))
            u, v = (qa*bb-qb*cc)/determinant, (qb*aa-qa*cc)/determinant
            for channel in ['uv0', 'uv1', 'colors']:
                values = face.get(channel)
                if values is not None:
                    predicted = [(1-u-v)*x+u*y+v*z for x, y, z in zip(values[0], values[1], values[2])]
                    assert all(abs(x-y) <= FIELD_TOLERANCE for x, y in zip(predicted, values[i])), 'Native join baseline cannot prove non-affine field tessellation parity'


def assert_field_policy(fixture, comparison, kernel_mesh):
    fields = comparison['corner_field_mismatch_faces']
    assert not comparison['crease_changes'], comparison
    assert fields['colors'] == fields['material'] == fields['smooth'] == 0, comparison
    if fixture['comparison'] in ['exact', 'affine_join_diagonal']:
        assert fields['uv0'] == fields['uv1'] == 0, comparison
        assert comparison['edge_policy_mismatch_count'] == 0, comparison
        if fixture['comparison'] == 'affine_join_diagonal':
            affine_join_domain(kernel_mesh)
            return [fixture['representation_note']]
        return []
    assert fixture['comparison'] in ['unit_rim_charts', 'unit_side_charts', 'unit_attached_side_charts']
    expected = fixture['expected_uv_difference_faces']
    assert fields['uv0'] == fields['uv1'] == expected, comparison
    assert comparison['edge_policy_mismatch_count'] > 0, comparison
    mismatched = {tuple(key) for key in comparison['mismatch_faces']['uv0']}
    assert mismatched == {tuple(key) for key in comparison['mismatch_faces']['uv1']}, comparison
    side_edges = set()
    for face in kernel_mesh['faces']:
        if cycle(face['vertices']) in mismatched:
            assert sorted(face['uv0']) == [[0., 0.], [0., 1.], [1., 0.], [1., 1.]], face
            assert face['uv1'] == face['uv0'], face
            ring = face['vertices']
            side_edges.update(tuple(sorted((a, b))) for a, b in zip(ring, ring[1:]+ring[:1]))
    assert len(mismatched) == expected and side_edges
    # compare() maps the native side to kernel indices, so these keys use the
    # kernel vertex domain as does kernel_mesh here.
    preserved_root_edges = set()
    if fixture['comparison'] == 'unit_attached_side_charts':
        # Attached spin retains the authored root seam flag. Resolve source
        # endpoints by unchanged coordinates, never by generated numeric IDs.
        def source_vertex(index):
            point = fixture['points'][index]
            matches = [i for i, q in enumerate(kernel_mesh['vertices'])
                       if max(abs(a-b) for a, b in zip(point, q)) <= POSITION_TOLERANCE]
            assert len(matches) == 1, ('ambiguous preserved spin source vertex', index)
            return matches[0]
        preserved_root_edges = {tuple(sorted((source_vertex(a), source_vertex(b))))
                                for a, b in fixture['operation']['edge_indices']}
        assert preserved_root_edges <= side_edges, 'Spin root must attach to generated sides'
        assert not fixture.get('source_edge_policy', {}).get('seam', False), 'Bounded spin fixture expects unmarked roots'
    assert side_edges-preserved_root_edges == {tuple(edge) for edge in comparison['mismatch_edges']}, comparison
    assert all(change['native'] is False and change['kernel'] is True for change in comparison['seam_changes']), comparison
    kernel_edges = {tuple(sorted(edge['vertices'])): edge for edge in kernel_mesh['edges']}
    assert all(kernel_edges[edge]['seam'] for edge in side_edges-preserved_root_edges), comparison
    assert all(not kernel_edges[edge]['seam'] for edge in preserved_root_edges), comparison
    return ['Native BMesh interpolates UV0/UV1; kernel caps retain/sample their source charts and each generated rim/side owns a unit chart.',
            'Kernel marks generated rim/side boundary seams; attached spin preserves its authored root edge flags. Native BMesh retains source seam defaults.']


def run(args, output):
    fixture_path = args.fixtures.resolve()
    worker = ROOT / 'scripts/blender_compare_worker.py'
    binary = args.binary.resolve()
    blender = args.blender.resolve()
    payload = json.loads(fixture_path.read_text())
    lineage = None
    if 'source_suite' in payload:
        prior_path = ROOT / payload['source_suite']
        prior = json.loads(prior_path.read_text())
        assert payload['fixtures'][:len(prior['fixtures'])] == prior['fixtures'], 'Prior comparison fixtures were altered'
        lineage = dict(path=str(prior_path), sha256=digest(prior_path), preserved_cases=len(prior['fixtures']))
    save(output / 'fixtures.json', payload)
    summary = dict(status='running', timestamp_utc=datetime.now(timezone.utc).isoformat(),
                   optimization='paused', purpose='bounded geometry/topology/field comparison; no performance or agent-success inference',
                   tolerances=dict(position_absolute=POSITION_TOLERANCE, field_absolute=FIELD_TOLERANCE,
                                   area_volume_absolute=MEASURE_TOLERANCE),
                   inputs=dict(fixtures=str(fixture_path), fixtures_sha256=digest(fixture_path),
                               kernel_binary=str(binary), kernel_binary_sha256=digest(binary),
                               blender_binary=str(blender), blender_binary_sha256=digest(blender),
                               driver_sha256=digest(Path(__file__)), worker_sha256=digest(worker)),
                   environment=dict(python=sys.version, platform=platform.platform(),
                                    rust_toolchain=(ROOT / 'rust-toolchain.toml').read_text(),
                                    git_parent=subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip()),
                   fixture_lineage=lineage, unsupported_native_comparisons=payload.get('unsupported_native_comparisons', []), fixtures=[])
    save(output / 'summary.json', summary)
    try:
        command = [str(blender), '--background', '--factory-startup', '--disable-autoexec',
                   '--threads', '1', '--python-exit-code', '1', '--python', str(worker), '--',
                   str(output / 'fixtures.json'), str(output / 'blender-results.json')]
        summary['blender_command'] = command
        with (output / 'blender.stdout.log').open('x') as stdout, (output / 'blender.stderr.log').open('x') as stderr:
            completed = subprocess.run(command, cwd=ROOT, stdout=stdout, stderr=stderr, timeout=60)
        assert completed.returncode == 0, ('Blender worker failed', completed.returncode)
        blender_results = json.loads((output / 'blender-results.json').read_text())
        assert blender_results['status'] == 'pass', blender_results
        summary['blender'] = blender_results['blender']
        for fixture in payload['fixtures']:
            name = fixture['name']
            print(f'[{name}] reference, actual GPU, native BMesh', flush=True)
            directory = output / name
            directory.mkdir()
            row = dict(name=name, status='running', operation=fixture['operation']['kind'],
                       baseline=fixture['baseline'], policy=fixture['comparison'])
            summary['fixtures'].append(row)
            save(output / 'summary.json', summary)
            try:
                reference = kernel_fixture(binary, directory / 'reference', fixture, payload['fields'], True)
                gpu = kernel_fixture(binary, directory / 'gpu', fixture, payload['fields'], False)
                assert reference['source'] == gpu['source'] and reference['result'] == gpu['result'], 'GPU/reference full mesh mismatch'
                assert reference['rejected'] == gpu['rejected']
                native = blender_results['fixtures'][name]
                source = kernel_record(reference['source'])
                source_comparison = compare(native['source'], source)
                assert all(n == 0 for n in source_comparison['corner_field_mismatch_faces'].values()), source_comparison
                # UV discontinuity is marked as a seam by kernel game attribute
                # setup; native input recreates the identical seam explicitly.
                assert source_comparison['edge_policy_mismatch_count'] == 0, source_comparison
                native_metrics = measures(native['result'])
                expected_metrics(native_metrics, fixture['expected'])
                row.update(reference_backend=reference['backend'], gpu_backend=gpu['backend'], gpu_adapter=gpu['adapter'],
                           gpu_reference_full_mesh_equal=True,
                           same_source_vertices_oriented_polygons_corner_samples_and_edge_policies=True,
                           source_derived_triangle_topology_match=source_comparison['derived_triangle_topology_match'],
                           source_metrics=measures(source), blender_metrics=native_metrics,
                           independent_expectations=fixture['expected'])
                if reference['rejected']:
                    row.update(status='intentional_support_difference', difference=fixture['difference'],
                               kernel_error=reference['response']['error'],
                               kernel_mesh_and_revision_unchanged=True)
                else:
                    kernel_mesh = kernel_record(reference['result'])
                    kernel_metrics = measures(kernel_mesh)
                    expected_metrics(kernel_metrics, fixture['expected'])
                    comparison = compare(native['result'], kernel_mesh)
                    differences = assert_field_policy(fixture, comparison, kernel_mesh)
                    row.update(status=('match_with_documented_representation_difference' if fixture['comparison'] == 'affine_join_diagonal' else 'match_with_documented_policy_difference') if differences else 'match',
                               kernel_metrics=kernel_metrics, comparison=comparison, differences=differences)
                save(directory / 'comparison.json', row)
            except Exception as error:
                row.update(status='fail', error=str(error))
                save(directory / 'comparison.json', row)
                raise
            finally:
                save(output / 'summary.json', summary)
        summary['inputs']['kernel_binary_sha256_after'] = digest(binary)
        assert summary['inputs']['kernel_binary_sha256_after'] == summary['inputs']['kernel_binary_sha256'], 'Kernel binary changed during comparison; rerun against a frozen build'
        summary['status'] = 'pass'
        summary['coverage'] = dict(total=len(summary['fixtures']),
            exact_matches=sum(r['status'] == 'match' for r in summary['fixtures']),
            documented_field_policy_differences=sum(r['status'] == 'match_with_documented_policy_difference' for r in summary['fixtures']),
            documented_representation_differences=sum(r['status'] == 'match_with_documented_representation_difference' for r in summary['fixtures']),
            controlled_support_differences=sum(r['status'] == 'intentional_support_difference' for r in summary['fixtures']),
            unavailable_native_comparisons=len(summary['unsupported_native_comparisons']),
            not_covered=['interactive Knife UI', 'bent or closed knife paths against an independent Blender baseline',
                         'general nonplanar subdivision', 'arbitrary meshes or exhaustive numerical inputs',
                         'interactive vertex slide/rip UI', 'non-affine or warped joined-quad tessellation parity',
                         'interior-tip or closed-loop rip baselines', 'timing, performance or agent-success comparisons'])
    except BaseException as error:
        summary.update(status='fail', error=str(error) or type(error).__name__)
        raise
    finally:
        save(output / 'summary.json', summary)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--blender', type=Path, default=Path('/Applications/Blender.app/Contents/MacOS/Blender'))
    parser.add_argument('--fixtures', type=Path, default=ROOT / 'artifacts/local-mesh-modeling/blender-fixtures.json')
    parser.add_argument('--out', type=Path, help='must not already exist; defaults to a fresh ignored artifacts/local directory')
    args = parser.parse_args()
    output = new_output(args.out)
    print(f'Output: {output}', flush=True)
    run(args, output)
    print('All bounded comparisons passed; see summary.json for classified differences.', flush=True)


if __name__ == '__main__':
    main()
