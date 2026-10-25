#!/usr/bin/env python3
"""Measure endpoint controls after actual finite subdivision on one curved source.

Both variants use the same source, dimensions, physical sampling regions and target.
No improvement threshold is imposed: mean and worst regressions remain in report.
"""
import argparse
import copy
import hashlib
import json
import math
from functools import lru_cache
from pathlib import Path

from check import ROOT, Client, fresh_output, save
from curved_profile_metrics import hermite, measure
from verify_modeling_composition import load_program
from verify_quad_profile_graph import prefix
from verify_surface_profiles import source_samples, sample_source_uv
from verify_extended_profiles import assert_position_change


def authored_dimensions(program, source):
    step = next(step for step in program['steps'] if step['name'] == 'reinforcement')
    operation = step['action']['operation']
    profile = operation['params']['profile']['section']['refined']['profile']
    def value(scalar):
        if isinstance(scalar, dict):
            return program['parameters'][scalar['parameter']]['value']*scalar.get('scale', 1)+scalar.get('offset', 0)
        return scalar
    knots = operation['params']['profile']['section']['wall_profile']
    assert len(knots) == 1, 'metric currently requires exactly one authored wall knot'
    edge = operation['graph']['source']['targets'][2]['source']['query']
    inside = lambda p: all(edge['min'][axis] <= p[axis] <= edge['max'][axis] for axis in range(3))
    edges = [entry for entry in source['edges'].values() if all(inside(source['vertices'][str(v)]) for v in entry['vertices'])]
    assert len(edges) == 1, 'quality upper arm must resolve to exactly one source edge'
    endpoints = [source['vertices'][str(v)] for v in edges[0]['vertices']]
    authored_center = next(step for step in program['steps'] if step['name'] == 'oblique_center')['action']['operation']['offset']
    center = next(point for point in endpoints if point[:2] == authored_center[:2])
    leaf = next(point for point in endpoints if point != center)
    direction = [leaf[axis]-center[axis] for axis in range(2)]
    length = math.hypot(*direction)
    axis = [entry/length for entry in direction]
    patch = step['action']['target']['source']['query']
    return dict(width=value(profile['width']), floor=value(profile['floor_width']),
                depth=value(profile['depth']), taper=profile['cap']['length'],
                knot_offset=value(knots[0]['offset']), knot_depth=value(knots[0]['depth']),
                root=0, center=-length, leaf_world=leaf, axis=axis,
                shoulder=operation['params']['profile']['section']['refined']['shoulder_collar'],
                patch_min=patch['min'], patch_max=patch['max'])


def frame_point(point, dimensions, vector=False):
    origin = [0, 0, 0] if vector else dimensions['leaf_world']
    delta = [p-o for p, o in zip(point, origin)]
    axis = dimensions['axis']
    return [axis[1]*delta[0]-axis[0]*delta[1], axis[0]*delta[0]+axis[1]*delta[1], point[2]]


def framed_mesh(mesh, dimensions):
    framed = copy.deepcopy(mesh)
    framed['vertices'] = {key: frame_point(point, dimensions) for key, point in mesh['vertices'].items()}
    return framed


def fixed_target(source, dimensions):
    width, floor, depth, taper, root = (dimensions[key] for key in ('width', 'floor', 'depth', 'taper', 'root'))
    triangles, normals = source_samples(source, lambda p: all(dimensions['patch_min'][axis] <= p[axis] <= dimensions['patch_max'][axis] for axis in range(3)))
    triangles = [(ids, [frame_point(p, dimensions) for p in ps], [frame_point(p, dimensions)[:2] for p in ps]) for ids, ps, _ in triangles]
    normals = {key: frame_point(normal, dimensions, vector=True) for key, normal in normals.items()}
    knot = floor+dimensions['knot_offset']
    knot_depth = dimensions['knot_depth']
    assert floor < knot < width

    def lifted(qx, y):
        radius = abs(qx)
        if radius <= floor:
            transverse = depth
        elif radius <= knot:
            transverse = depth+(knot_depth-depth)*(radius-floor)/(knot-floor)
        elif radius <= width:
            transverse = knot_depth*(width-radius)/(width-knot)
        else:
            transverse = 0
        t = min(1, max(0, (y-root)/taper))
        amount = transverse*hermite(t, 0, 0)
        base, normal = sample_source_uv(triangles, normals, [qx, y])
        return [p+amount*n for p, n in zip(base, normal)]

    @lru_cache(maxsize=20000)
    def target(x, y):
        # Invert both physical coordinates because the curved/warped source's
        # interpolated normal can have both X and Y components in this frame.
        qx, qy = x, y
        for _ in range(64):
            result = lifted(qx, qy)
            rx, ry = result[0]-x, result[1]-y
            if max(abs(rx), abs(ry)) < 1e-12:
                break
            qx, qy = qx-rx, qy-ry
        result = lifted(qx, qy)
        assert max(abs(result[0]-x), abs(result[1]-y)) < 1e-9
        return result[2]
    return target


def metrics_with_means(mesh, region, target):
    # Shared evaluator returns RMS and worst; compute explicit absolute means on
    # the same inclusive grid and equal four-point physical normal stencils.
    from curved_profile_metrics import angle, normal
    from profile_transition_metrics import height_at, triangles
    report = measure(mesh, region, target)
    nx, ny = region['nx'], region['ny']
    dx = (region['x_max']-region['x_min'])/(nx-1)
    dy = (region['y_max']-region['y_min'])/(ny-1)
    local = [tri for tri in triangles(mesh)
             if max(p[0] for p in tri) >= region['x_min'] and min(p[0] for p in tri) <= region['x_max']
             and max(p[1] for p in tri) >= region['y_min'] and min(p[1] for p in tri) <= region['y_max']]
    actual, expected = [], []
    for j in range(ny):
        y = region['y_min']+j*dy
        actual.append([height_at(local, region['x_min']+i*dx, y) for i in range(nx)])
        expected.append([target(region['x_min']+i*dx, y) for i in range(nx)])
    report['height_error_mean_absolute'] = sum(abs(a-b) for ar, br in zip(actual, expected) for a, b in zip(ar, br))/(nx*ny)
    errors = []
    for j in range(ny-1):
        for i in range(nx-1):
            ns = [normal(g[j][i], g[j][i+1], g[j+1][i], g[j+1][i+1], dx, dy) for g in (actual, expected)]
            errors.append(math.degrees(angle(*ns)))
    report['normal_error_mean_degrees'] = sum(errors)/len(errors)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode', choices=['reference', 'gpu'], default='reference')
    parser.add_argument('--baseline-pole', type=float)
    parser.add_argument('--controlled-pole', type=float)
    parser.add_argument('--controlled-end-rows', type=json.loads, default=[], help='JSON array of physical cap inset fractions')
    args = parser.parse_args()
    if not args.out.resolve().is_relative_to(ROOT/'artifacts/local'):
        parser.error('--out must be fresh under artifacts/local')
    out = fresh_output(args.out)
    example = ROOT/'docs/examples/surface-profiles.jsonl'
    inputs = [args.binary.resolve(), example, Path(__file__).resolve(), ROOT/'scripts/verify_surface_profiles.py',
              ROOT/'scripts/curved_profile_metrics.py', ROOT/'scripts/profile_transition_metrics.py']
    hashes = {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs}
    meshes = {}
    baseline_source = None
    (out/'executed-driver.py').write_bytes(Path(__file__).read_bytes())
    (out/'program.jsonl').write_bytes(example.read_bytes())
    program = load_program(example)
    baseline_pole = args.baseline_pole if args.baseline_pole is not None else program['parameters']['end_pole']['value']
    controlled_pole = args.controlled_pole if args.controlled_pole is not None else (.5 if baseline_pole != .5 else .25)
    for name, pole, rows in [('baseline', baseline_pole, []), ('controlled', controlled_pole, args.controlled_end_rows)]:
        folder = out/name
        folder.mkdir()
        client = Client(args.binary.resolve(), folder, args.mode == 'reference', response_timeout=600)
        try:
            caps = client.call(dict(command='capabilities'))
            assert (caps['backend'] == 'explicit-reference') == (args.mode == 'reference')
            base_program = prefix(program, 'base')
            client.call(dict(command='apply', request_id='base', expected_revision=0,
                commands=[dict(command='define_program', program=base_program)]))
            source = client.call(dict(command='get_mesh'))['mesh']
            if baseline_source is None:
                baseline_source = source
            else:
                assert source == baseline_source, 'pole variants used different curved sources'
            save(folder/'source.mesh.json', source)
            full = prefix(program, 'reinforcement')
            full['parameters']['end_pole']['value'] = pole
            operation = full['steps'][-1]['action']['operation']
            operation['params']['profile']['section']['end_blend']['row_spacing'] = rows
            full['steps'].append(dict(name='finite_subdivision', action=dict(kind='edit', target=dict(
                source=dict(kind='query', query=dict(kind='face_bounds', min=[-20]*3, max=[20]*3, mode='contained')),
                entity_kind='face', min_count=1, max_count=1024), operation=dict(kind='subdivide'))))
            client.call(dict(command='apply', request_id='finish', expected_revision=1,
                commands=[dict(command='replace_program', program=full)]))
            meshes[name] = client.call(dict(command='get_mesh'))['mesh']
            save(folder/'mesh.json', meshes[name])
            save(folder/'program.json', full)
            client.call(dict(command='export_glb', path=str(folder/'model.glb')))
        finally:
            client.close()
    assert_position_change(meshes['baseline'], meshes['controlled'])
    dimensions = authored_dimensions(program, source)
    target = fixed_target(source, dimensions)
    width, floor, taper, root, center, shoulder = (dimensions[key] for key in ('width', 'floor', 'taper', 'root', 'center', 'shoulder'))
    assert 0 < floor < width < 1 and 0 < taper < 2 and root > center
    reports = []
    cap_lo, cap_hi = root+taper/32, root+taper*31/32
    shoulder_lo, shoulder_hi = center+(root-center)*.65, center+(root-center)*.9
    for name, xmin, xmax, ymin, ymax in [('cap_floor', -floor*.8, floor*.8, cap_lo, cap_hi),
        ('cap_walls_and_floor', -width*.98, width*.98, cap_lo, cap_hi),
        ('root_band', -width*.98, width*.98, root-taper/8, root+taper/8),
        ('left_shoulder', -width-shoulder*.875, -width-shoulder/32, shoulder_lo, shoulder_hi),
        ('right_shoulder', width+shoulder/32, width+shoulder*.875, shoulder_lo, shoulder_hi)]:
        region = dict(name=name, x_min=xmin, x_max=xmax, y_min=ymin, y_max=ymax, nx=25, ny=25)
        values = {key: metrics_with_means(framed_mesh(mesh, dimensions), region, target) for key, mesh in meshes.items()}
        delta = {key: values['controlled'][key]-values['baseline'][key] for key in values['baseline'] if key != 'samples'}
        reports.append(dict(region=region, metrics=values, controlled_minus_baseline=delta,
                            regressions=[key for key, value in delta.items() if value > 0]))
    assert hashes == {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs}
    save(out/'report.json', dict(status='passed', executor=caps, input_sha256=hashes,
        subdivision='one actual kernel Catmull-Clark pass on the curved open detailed cage',
        target='same represented cylindrical source plus interpolated normal depth times zero-slope Hermite fade; inverse normal lift into physical XY',
        fixture=dimensions,
        coordinate_frame='same authored upper-arm XY rotation and leaf origin for both meshes and target; Z unchanged; no fitted alignment',
        exact_same_curved_source=True,
        baseline=dict(pole=baseline_pole, end_rows=[]), controlled=dict(pole=controlled_pole, end_rows=args.controlled_end_rows),
        limitations='finite inclusive physical samples and normal stencils; no analytic continuity, continuous extrema, performance or generic improvement claim', regions=reports))
    print(out/'report.json')


if __name__ == '__main__':
    main()
