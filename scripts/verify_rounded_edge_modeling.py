#!/usr/bin/env python3
"""Verify frozen attributed rounded enclosure workflows with explicit executors."""
import argparse
import copy
import itertools
import json
import math
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from verify_core_primitive_composition import audit, build, recover, sha256
from verify_seam_bevel_mixed_inset import fields, selected_ids

FIXTURES = ROOT/'docs/examples/rounded-edge-modeling'


def expected_positions(complete, radius, segments=4):
    """Independent authored-box circular miters or normalized octant samples."""
    expected = []
    if complete:
        for signs in itertools.product((-1, 1), repeat=3):
            center = [s*(h-radius) for s, h in zip(signs, (2, 2, 1))]
            for i in range(segments+1):
                for j in range(segments-i+1):
                    w = (i, j, segments-i-j)
                    length = math.sqrt(sum(x*x for x in w))
                    expected.append([c+radius*s*x/length for c, s, x in zip(center, signs, w)])
    else:
        expected.extend([[x, y, 1.] for x, y in itertools.product((-2., 2.), repeat=2)])
        for sx, sy in itertools.product((-1, 1), repeat=2):
            for k in range(segments+1):
                angle = k*math.pi/(2*segments)
                expected.append([sx*(2-radius+radius*math.sin(angle)),
                                 sy*(2-radius+radius*math.sin(angle)),
                                 -1+radius-radius*math.cos(angle)])
    return expected


def rounded_geometry(mesh, complete, radius, expected):
    report = audit(mesh, True)
    assert report['counts'] == expected['rounded_counts'], report
    points = expected_positions(complete, radius, expected['segments'])
    assert len(points) == len(mesh['vertices'])
    remaining = set(mesh['vertices'])
    worst = 0.
    tolerance = radius*expected['position_tolerance_per_radius']
    for point in points:
        error, key = min((max(abs(a-b) for a, b in zip(point, mesh['vertices'][key])), key)
                         for key in remaining)
        assert error <= tolerance, (point, error, tolerance)
        remaining.remove(key)
        worst = max(worst, error)
    return dict(independent_samples=len(points), maximum_position_error=worst,
                tolerance=tolerance, policy='normalized octant barycentric' if complete else 'circular cylindrical miters')


def complete_fields(mesh):
    fields(mesh)
    assert all(face['material'] == 3 for face in mesh['faces'].values())


def seam_count(mesh):
    values = {}
    for key, face in mesh['faces'].items():
        for vertex, uv in zip(face['vertices'], mesh['game_attributes']['uv1'][key]):
            values.setdefault(vertex, set()).add(tuple(uv))
    count = sum(len(samples) > 1 for samples in values.values())
    assert count > 0, 'authored or generated UV1 seams disappeared'
    return count


def retained_charts(source, rounded, modified):
    """Audit retained planar source charts with affine interpolation in their planes."""
    worst, checked = 0., 0
    for key in modified:
        face = rounded['faces'][key]
        points = [rounded['vertices'][str(v)] for v in face['vertices']]
        matches = []
        for owner, original in source['faces'].items():
            p = [source['vertices'][str(v)] for v in original['vertices']]
            axis = next(k for k in range(3) if len({x[k] for x in p}) == 1)
            if all(x[axis] == p[0][axis] for x in points):
                matches.append((owner, p, axis))
        assert len(matches) == 1
        owner, p, axis = matches[0]
        axes = [k for k in range(3) if k != axis]
        a, b, c = [[v[k] for k in axes] for v in p[:3]]
        determinant = (b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])
        for channel in ('uv1', 'corner_uvs'):
            original_values = (source['game_attributes']['uv1'][owner] if channel == 'uv1'
                               else source['faces'][owner]['corner_uvs'])
            actual = (rounded['game_attributes']['uv1'][key] if channel == 'uv1' else face['corner_uvs'])
            for point, value in zip(points, actual):
                x, y = [point[k]-p[0][k] for k in axes]
                u = (x*(c[1]-a[1])-y*(c[0]-a[0]))/determinant
                v = ((b[0]-a[0])*y-(b[1]-a[1])*x)/determinant
                target = [original_values[0][k]+u*(original_values[1][k]-original_values[0][k])+v*(original_values[2][k]-original_values[0][k]) for k in range(2)]
                worst = max(worst, *(abs(x-y) for x, y in zip(target, value)))
                checked += 1
    assert worst <= 2e-6, worst
    return dict(retained_chart_corner_samples=checked, maximum_error=worst, tolerance=2e-6)


def run_case(binary, output, reference, fixture, expected):
    output.mkdir()
    stages, meshes = {}, {}
    complete = fixture['name'] == 'complete-enclosure'
    for index, step in enumerate(fixture['program']['steps'], 1):
        name = step['name']
        folder = output/f'{index:02d}-{name}'
        folder.mkdir()
        client = Client(binary, folder, reference, response_timeout=120)
        try:
            caps = client.call(dict(command='capabilities'))
            assert (caps['backend'] == 'explicit-reference') == reference
            if not reference:
                assert caps['adapter']
            if index == 1:
                client.call(dict(command='schema'))
                for operation in ('fillet_edges', 'fillet_network', 'inset', 'extrude'):
                    client.call(dict(command='describe_operation', operation=operation))
            program = copy.deepcopy(fixture['program'])
            program['steps'] = program['steps'][:index]
            request = build(program)
            preview = client.call(dict(request, command='prepare'))
            assert not client.call(dict(command='get_mesh'))['mesh']['faces']
            client.call(dict(command='commit', token=preview['token']))
            assert client.call(request)['receipt']['replayed']
            mesh = client.call(dict(command='get_mesh'))['mesh']
            stages[name] = audit(mesh, True)
            meshes[name] = mesh
            if index >= 4:
                complete_fields(mesh)
                stages[name]['uv1_seam_vertices'] = seam_count(mesh)
            if name == 'rounded':
                stages[name]['geometry'] = rounded_geometry(mesh, complete, expected['radius'], expected)
                stages[name]['retained_charts'] = retained_charts(meshes['uv1'], mesh, selected_ids(client, 'rounded.modified_faces'))
            save(folder/'mesh.json', mesh)
            if index == len(fixture['program']['steps']):
                assert stages[name]['counts'] == expected['counts']
                recovery, changed = recover(client, folder, fixture, mesh)
                complete_fields(changed)
                assert audit(changed, True)['counts'] == expected['counts']
                meshes['regenerated'] = changed
                client.call(dict(command='view', path=str(folder/'viewer.html')))
                client.call(dict(command='export_glb', path=str(folder/'model.glb')))
                glb = (folder/'model.glb').read_bytes()
        finally:
            client.close()
    # Independently check radius regeneration before downstream panel changes.
    changed_fixture = copy.deepcopy(fixture)
    changed_fixture['program']['steps'] = changed_fixture['program']['steps'][:5]
    changed_fixture['program']['parameters']['radius']['value'] = expected['changed_radius']
    folder = output/'changed-rounded'
    folder.mkdir()
    client = Client(binary, folder, reference)
    try:
        client.call(build(changed_fixture['program']))
        changed = client.call(dict(command='get_mesh'))['mesh']
        complete_fields(changed)
        stages['changed-rounded'] = rounded_geometry(changed, complete, expected['changed_radius'], expected)
        meshes['changed-rounded'] = changed
        save(folder/'mesh.json', changed)
    finally:
        client.close()
    return dict(status='passed', backend=caps['backend'], adapter=caps['adapter'], stages=stages,
                recovery=recovery), meshes, glb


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
    for name, expected in manifest['fixtures'].items():
        assert sha256(FIXTURES/(name+'.json')) == expected['sha256']
    save(output/'frozen-manifest.json', manifest)
    reports, results = {}, {}
    for mode in (['reference', 'gpu'] if args.mode == 'both' else [args.mode]):
        (output/mode).mkdir()
        reports[mode], results[mode] = {}, {}
        for name, expected in manifest['fixtures'].items():
            fixture = json.loads((FIXTURES/(name+'.json')).read_text())
            try:
                report, meshes, glb = run_case(binary, output/mode/name, mode == 'reference', fixture, expected)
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
    for name, expected in manifest['fixtures'].items():
        assert sha256(FIXTURES/(name+'.json')) == expected['sha256']
    save(output/'summary.json', dict(status='baseline-recorded' if args.baseline else 'passed',
        binary_sha256=binary_hash, driver_sha256=driver_hash, frozen_fixtures=manifest,
        acceptance_complete=not args.baseline, exact_stage_mesh_and_glb_equality=args.mode == 'both' and not args.baseline,
        reports=reports))


if __name__ == '__main__':
    main()
