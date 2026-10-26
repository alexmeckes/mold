#!/usr/bin/env python3
"""Verify unchanged seam-aware bevel and frozen mixed surface-inset workflows.

Uses an immutable supplied CLI, explicit executors and fresh evidence directories.
No changes to prior primitive-composition fixtures or their acceptance gates.
"""
import argparse
import copy
import json
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from verify_core_primitive_composition import audit, build, recover, run_case, sha256
from verify_connected_bevels import refs

FIXTURES = ROOT/'docs/examples/seam-bevel-mixed-inset'
OPERATIONS = ('bevel_edges', 'inset', 'extrude', 'inset_surface_region',
              'variable_shell', 'extrude_normal_region', 'triangulate_faces')


def source_triangles(face):
    """Frozen convex +Z ridge quads use profile.rs's first valid ear at k=0.

    For an ordinary convex four-corner ring this clips (3,0,1), then
    (1,2,3). Explicit diagonals select their authored decomposition instead.
    This is one fixed policy, not a diagonal search against observed output.
    """
    assert len(face['vertices']) == 4 and not face.get('hole_starts')
    diagonal = face.get('quad_diagonal')
    if diagonal == 'zero_two':
        return [(0, 1, 2), (0, 2, 3)]
    assert diagonal in (None, 'one_three')
    return [(3, 0, 1), (1, 2, 3)]


def shell_normals(source):
    normals = {key: [0., 0., 0.] for key in source['vertices']}
    triangles = []
    for face in source['faces'].values():
        ids = [str(value) for value in face['vertices']]
        points = [source['vertices'][key] for key in ids]
        # These fixtures are convex graph quads facing +Z, so k=0 is an
        # admissible first ear in the profile's XY projection.
        for index in range(4):
            a, b, c = [points[j % 4] for j in (index-1, index, index+1)]
            assert (b[0]-a[0])*(c[1]-b[1])-(b[1]-a[1])*(c[0]-b[0]) > 0
        for tri in source_triangles(face):
            keys = [ids[i] for i in tri]
            a, b, c = [source['vertices'][key] for key in keys]
            u, v = ([p[k]-a[k] for k in range(3)] for p in (b, c))
            n = [u[1]*v[2]-u[2]*v[1], u[2]*v[0]-u[0]*v[2], u[0]*v[1]-u[1]*v[0]]
            assert n[2] > 0
            for key in keys:
                normals[key] = [x+y for x, y in zip(normals[key], n)]
            triangles.append(keys)
    return normals, triangles


def shell_normal_offsets(source, shell, thickness, front_ids):
    """Certify frozen source decomposition before deriving normal targets."""
    import math
    normals, triangles = shell_normals(source)
    cycle = lambda ids: min(tuple(ids[i:]+ids[:i]) for i in range(len(ids)))
    actual = [list(map(str, shell['faces'][key]['vertices'])) for key in front_ids]
    assert sorted(map(cycle, actual)) == sorted(map(cycle, triangles))
    expected = []
    for key, position in source['vertices'].items():
        n = normals[key]
        length = math.sqrt(sum(x*x for x in n))
        expected.extend([position, [a-thickness*b/length for a, b in zip(position, n)]])
    assert len(shell['vertices']) == len(expected)
    unused, worst = set(shell['vertices']), 0.
    for position in expected:
        error, key = min((max(abs(a-b) for a, b in zip(position, shell['vertices'][v])), v)
                         for v in unused)
        assert error <= thickness*2e-6, (position, error)
        worst = max(worst, error)
        unused.remove(key)
    assert not unused
    return dict(normal_offset_pairs=len(source['vertices']), thickness=thickness,
                maximum_position_error=worst, tolerance=thickness*2e-6,
                source_front_triangles_verified=len(triangles),
                ordinary_convex_quad_policy='first ear (3,0,1), final (1,2,3)')


def selected_ids(client, name):
    return set(refs(client, name))


def fields(mesh, face_ids=None):
    """Check complete authored optional channels and exact uniform RGBA."""
    face_ids = set(mesh['faces']) if face_ids is None else set(face_ids)
    for channel in ('colors', 'uv1'):
        assert face_ids <= set(mesh['game_attributes'][channel])
    for key in face_ids:
        assert all(value == [.25, .5, .75, 1.]
                   for value in mesh['game_attributes']['colors'][key])


def final_checks(mesh, expected):
    result = audit(mesh, expected['closed'])
    assert result['counts'] == expected['counts']
    assert result['euler_characteristic'] == expected['euler_characteristic']
    fields(mesh)
    return result


def retained_outside(source, result, selected):
    """Retiring disk faces may change; all other records/fields stay exact."""
    outside = set(source['faces']) - set(selected)
    for key in outside:
        assert result['faces'][key] == source['faces'][key]
        for vertex in source['faces'][key]['vertices']:
            vertex = str(vertex)
            assert result['vertices'][vertex] == source['vertices'][vertex]
        for channel in ('colors', 'uv1'):
            assert result['game_attributes'][channel][key] == source['game_attributes'][channel][key]
    # Existing boundary coordinates are not rounded or resampled by inset.
    common = set(source['vertices']) & set(result['vertices'])
    assert all(result['vertices'][key] == source['vertices'][key] for key in common)
    return dict(exact_outside_faces=len(outside), exact_retained_vertices=len(common))


def inset_fields(client, mesh):
    """On this frozen ridge, planar UV1 is the source x/y linear field."""
    ids = selected_ids(client, 'inset.faces')
    fields(mesh, ids)
    worst = 0.
    for key in ids:
        face = mesh['faces'][key]
        for vertex, uv in zip(face['vertices'], mesh['game_attributes']['uv1'][key]):
            p = mesh['vertices'][str(vertex)]
            worst = max(worst, abs(uv[0]-p[0]), abs(uv[1]-p[1]))
    assert worst <= 2e-6
    return dict(linear_source_uv1_max_error=worst, tolerance=2e-6,
                uniform_rgba_exact=True)


def negative_width(client, fixture, baseline):
    # Authored maximum is .25; no geometry or precision guard is loosened.
    rejected = client.call(dict(command='apply', request_id='reject-width', expected_revision=1,
        commands=[dict(command='set_parameters', values=dict(width=.5))]), ok=False)
    assert rejected['revision'] == 1
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    return dict(out_of_range_atomic=True, diagnostic=rejected['diagnostic'])


def run_surface(binary, output, reference, fixture, expected):
    output.mkdir()
    stages, meshes = {}, {}
    selected = None
    for count, step in enumerate(fixture['program']['steps'], 1):
        name = step['name']
        folder = output/f'{count:02d}-{name}'
        folder.mkdir()
        client = Client(binary, folder, reference, response_timeout=120)
        try:
            caps = client.call(dict(command='capabilities'))
            assert (caps['backend'] == 'explicit-reference') == reference
            if not reference:
                assert caps['adapter']
            if count == 1:
                client.call(dict(command='schema'))
                for operation in OPERATIONS:
                    client.call(dict(command='describe_operation', operation=operation))
            program = copy.deepcopy(fixture['program'])
            program['steps'] = program['steps'][:count]
            request = build(program)
            preview = client.call(dict(request, command='prepare'))
            assert not client.call(dict(command='get_mesh'))['mesh']['faces']
            client.call(dict(command='commit', token=preview['token']))
            assert client.call(request)['receipt']['replayed']
            mesh = client.call(dict(command='get_mesh'))['mesh']
            stages[name] = audit(mesh)
            meshes[name] = mesh
            if name == 'mixed':
                assert stages[name]['counts'] == [9, 13, 5]
                assert stages[name]['face_sizes'] == {'3': 2, '4': 3}
                selected = set(mesh['faces'])
            if name == 'ridge':
                assert sorted(set(p[2] for p in mesh['vertices'].values())) == [0., .25]
                fields(mesh)
            if name == 'shell':
                assert stages[name]['counts'] == [18, 48, 32]
                assert stages[name]['face_sizes'] == {'3': 32}
                stages[name]['normal_offsets'] = shell_normal_offsets(
                    meshes['ridge'], mesh, .0625, selected_ids(client, 'shell.front'))
                selected = selected_ids(client, 'shell.source.0.front')
                assert len(selected) == 2
            if name == 'inset':
                source = meshes['mixed' if fixture['name'] == 'mixed-sheet' else 'shell']
                stages[name]['retention'] = retained_outside(source, mesh, selected)
                stages[name]['fields'] = inset_fields(client, mesh)
                cap = selected_ids(client, 'inset.cap')
                cap_sizes = sorted(len(mesh['faces'][key]['vertices']) for key in cap)
                assert cap_sizes == ([3, 3, 4, 4, 4] if fixture['name'] == 'mixed-sheet' else [3, 3])
                stages[name]['cap_face_sizes'] = cap_sizes
            save(folder/'mesh.json', mesh)
            if count == len(fixture['program']['steps']):
                final = final_checks(mesh, expected)
                rejection = negative_width(client, fixture, mesh)
                recovery, changed = recover(client, folder, fixture, mesh)
                final_checks(changed, expected)
                meshes['regenerated'] = changed
                client.call(dict(command='view', path=str(folder/'viewer.html')))
                client.call(dict(command='export_glb', path=str(folder/'model.glb')))
                glb = (folder/'model.glb').read_bytes()
        finally:
            client.close()
    return dict(status='passed', backend=caps['backend'], adapter=caps['adapter'],
                stages=stages, final=final, negative=rejection, recovery=recovery), meshes, glb


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--mode', choices=['reference', 'gpu', 'both'], default='both')
    parser.add_argument('--baseline', action='store_true')
    args = parser.parse_args()
    output, binary = fresh_output(args.out), args.binary.resolve()
    binary_hash, driver_hash = sha256(binary), sha256(Path(__file__))
    manifest = json.loads((FIXTURES/'manifest.json').read_text())
    original_path = ROOT/manifest['original_planar_box']['path']
    assert sha256(original_path) == manifest['original_planar_box']['sha256']
    original = json.loads(original_path.read_text())
    fixtures = {name: json.loads((FIXTURES/(name+'.json')).read_text()) for name in manifest['fixtures']}
    for name, expected in manifest['fixtures'].items():
        assert sha256(FIXTURES/(name+'.json')) == expected['sha256']
    save(output/'frozen-manifest.json', manifest)
    modes = ['reference', 'gpu'] if args.mode == 'both' else [args.mode]
    reports, results = {}, {}
    for mode in modes:
        (output/mode).mkdir()
        reports[mode], results[mode] = {}, {}
        for name, fixture in [('original-planar-box', original), *fixtures.items()]:
            try:
                if name == 'original-planar-box':
                    report, meshes, glb = run_case(binary, output/mode/name, mode == 'reference',
                        fixture, manifest['original_planar_box']['expected'], False)
                    report.update(status='passed', unchanged_original_program=True)
                else:
                    report, meshes, glb = run_surface(binary, output/mode/name, mode == 'reference',
                        fixture, manifest['fixtures'][name])
                reports[mode][name] = report
                results[mode][name] = (meshes, glb)
            except (AssertionError, RuntimeError, TimeoutError) as error:
                reports[mode][name] = dict(status='failed', error=str(error))
                if not args.baseline:
                    save(output/'failure.json', dict(mode=mode, fixture=name, error=str(error)))
                    raise
            print(f'{mode}: {name}: {reports[mode][name]["status"]}', flush=True)
    if args.mode == 'both' and not args.baseline:
        assert results['reference'] == results['gpu']
    assert sha256(binary) == binary_hash and sha256(Path(__file__)) == driver_hash
    assert sha256(original_path) == manifest['original_planar_box']['sha256']
    for name, expected in manifest['fixtures'].items():
        assert sha256(FIXTURES/(name+'.json')) == expected['sha256']
    status = 'baseline-recorded' if args.baseline else 'passed'
    save(output/'summary.json', dict(status=status, binary_sha256=binary_hash,
        driver_sha256=driver_hash, frozen_fixtures=manifest,
        exact_stage_mesh_and_glb_equality=args.mode == 'both' and not args.baseline,
        original_acceptance_complete=not args.baseline, reports=reports))
    print(json.dumps(dict(status=status, output=str(output))))


if __name__ == '__main__':
    main()
