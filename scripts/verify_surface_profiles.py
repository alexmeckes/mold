#!/usr/bin/env python3
"""Curved-source profile acceptance using an already built CLI and fresh outputs."""
import argparse
import copy
import hashlib
import json
import math
from pathlib import Path

from check import ROOT, Client, fresh_output, save
from verify_modeling_composition import load_program
from verify_quad_profile_graph import prefix
from verify_quad_bevel_routes import inspect_mesh, inspect_subdivision
from verify_connected_bevels import canonical_mesh, refs
from verify_extended_profiles import assert_position_change, signed_volume
from verify_curved_modeling import connectivity

STAGES = ['base', 'border', 'reinforcement', 'shell', 'smooth']
EXPECTED_COUNTS = dict(base=(81, 144, 64), border=(681, 1344, 664),
                       reinforcement=(926, 1834, 909), shell=(1852, 3700, 1850),
                       smooth=(7402, 14800, 7400))
CHANGED = dict(curvature=1/64, rib_depth=.109375, rib_width=.59375, end_pole=.375)


def native_payload(path):
    value = json.loads(path.read_text())['payload']
    allocator = value.pop('next_id')
    return value, allocator


def boundary_vertices(mesh):
    counts = {}
    for face in mesh['faces'].values():
        vertices = list(map(str, face['vertices']))
        for a, b in zip(vertices, vertices[1:]+vertices[:1]):
            edge = tuple(sorted((a, b)))
            counts[edge] = counts.get(edge, 0)+1
    return {v for edge, count in counts.items() if count == 1 for v in edge}


def retained_source(source, result, island=False):
    """Compare original polygon fields and vertices, not only position counts."""
    retained = []
    for key, face in source['faces'].items():
        ps = [source['vertices'][str(v)] for v in face['vertices']]
        selected = all(-4 <= p[0] <= 4 and -4 <= p[1] <= 4 for p in ps) if island else key in result['faces']
        if selected:
            assert result['faces'][key] == face
            for v in face['vertices']:
                assert source['vertices'][str(v)] == result['vertices'][str(v)]
            retained.append(key)
    if island:
        assert len(retained) == 16
    else:
        assert retained
    for vertex in boundary_vertices(source):
        assert result['vertices'][vertex] == source['vertices'][vertex]
    return dict(exact_source_faces=len(retained), exact_original_perimeter_vertices=len(boundary_vertices(source)))


def check_curvature(mesh, coefficient):
    errors = [abs(p[2]-coefficient*p[0]*p[0]) for p in mesh['vertices'].values()]
    assert max(errors) < 1e-7
    slopes = {(round(p[0], 7), round(p[2], 7)) for p in mesh['vertices'].values()}
    assert len({p[1] for p in slopes}) > 3
    return dict(curvature=coefficient, maximum_source_vertex_height_error=max(errors),
                source='piecewise planar cylindrical rows, not an analytic parabola between rows')


def cross(a, b):
    return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]


def unit(v):
    length = math.sqrt(sum(x*x for x in v))
    assert length > 0
    return [x/length for x in v]


def source_samples(source, region):
    """Independent represented source triangles and area-weighted corner normals."""
    triangles, sums = [], {}
    for face in source['faces'].values():
        ids = list(map(str, face['vertices']))
        ps = [source['vertices'][v] for v in ids]
        if not all(region(p) for p in ps):
            continue
        # Ordinary convex +Z-facing fixture quads use the kernel's first-ear
        # convention: corner zero clips the (3,0,1) ear, hence diagonal 1--3.
        # Explicit warped-quads use their declared represented diagonal.
        diagonal = face.get('quad_diagonal')
        indices = [(0, 1, 2), (0, 2, 3)] if diagonal == 'zero_two' else [(0, 1, 3), (1, 2, 3)]
        for tri in indices:
            points = [ps[i] for i in tri]
            normal = cross([b-a for a, b in zip(points[0], points[1])],
                           [b-a for a, b in zip(points[0], points[2])])
            for i in tri:
                sums[ids[i]] = [a+b for a, b in zip(sums.get(ids[i], [0, 0, 0]), normal)]
            triangles.append(([ids[i] for i in tri], points, [face['corner_uvs'][i] for i in tri]))
    return triangles, {key: unit(value) for key, value in sums.items()}


def sample_source_uv(triangles, normals, uv):
    for ids, points, uvs in triangles:
        a, b, c = uvs
        v = [b[i]-a[i] for i in range(2)]
        w = [c[i]-a[i] for i in range(2)]
        q = [uv[i]-a[i] for i in range(2)]
        determinant = v[0]*w[1]-v[1]*w[0]
        u = (q[0]*w[1]-q[1]*w[0])/determinant
        t = (v[0]*q[1]-v[1]*q[0])/determinant
        weights = [1-u-t, u, t]
        if min(weights) >= -2e-6:
            point = [sum(weight*p[i] for weight, p in zip(weights, points)) for i in range(3)]
            normal = unit([sum(weight*normals[key][i] for weight, key in zip(weights, ids)) for i in range(3)])
            return point, normal
    raise AssertionError(('UV outside selected source', uv))


def check_border_depth(client, source, mesh):
    region = lambda p: -8 <= p[0] <= 8 and -8 <= p[1] <= 8 and not (-4 < p[0] < 4 and -4 < p[1] < 4)
    triangles, normals = source_samples(source, region)
    errors, count = [], 0
    for key in refs(client, 'border.floor'):
        face = mesh['faces'][key]
        for vertex, uv in zip(face['vertices'], face['corner_uvs']):
            base, normal = sample_source_uv(triangles, normals, uv)
            expected = [p-.125*n for p, n in zip(base, normal)]
            errors.append(max(abs(a-b) for a, b in zip(mesh['vertices'][str(vertex)], expected)))
            count += 1
    assert count and max(errors) < 2e-5, max(errors)
    return dict(source_uv_correspondence_witnesses=count, maximum_normal_depth_coordinate_error=max(errors),
                depth=-.125, normal='selected represented-triangle area-weighted vertex normals, barycentrically interpolated then normalized')


def check_zero_depth_shoulders(client, source, mesh):
    selected = lambda p: -8 <= p[0] <= 8 and -8 <= p[1] <= 8 and not (-4 < p[0] < 4 and -4 < p[1] < 4)
    triangles, normals = source_samples(source, selected)
    chart_triangles = [(ids, ps, [p[:2] for p in ps]) for ids, ps, _ in triangles]
    errors = []
    weights = [(1/3, 1/3, 1/3), (.5, .5, 0), (.5, 0, .5), (0, .5, .5)]
    for key in refs(client, 'border.shoulders'):
        face = mesh['faces'][key]
        ps = [mesh['vertices'][str(v)] for v in face['vertices']]
        indices = [(0, 1, 3), (1, 2, 3)] if face.get('quad_diagonal') == 'one_three' else [(0, 1, 2), (0, 2, 3)]
        for tri in indices:
            for barycentric in weights:
                p = [sum(w*ps[j][axis] for w, j in zip(barycentric, tri)) for axis in range(3)]
                base, _ = sample_source_uv(chart_triangles, normals, p[:2])
                errors.append(math.dist(p, base))
    assert errors and max(errors) <= .25+2e-6
    angles = [math.degrees(math.acos(max(-1, min(1, normal[2])))) for normal in normals.values()]
    assert max(angles) < 30 and max(angles)-min(angles) > .5
    return dict(finite_triangle_samples=len(errors), maximum_sampled_source_deviation=max(errors),
                authored_bound=.25, source_vertex_normal_angle_range_degrees=[min(angles), max(angles)],
                limitation='finite mid-edge and centroid audit; planner separately audits triangle-overlay vertices with floating coverage bounds')


def check_junction(client, source, mesh, depth):
    ids = refs(client, 'reinforcement.vertices.junctions')
    assert len(ids) == 1
    _, normals = source_samples(source, lambda p: -4 <= p[0] <= 4 and -4 <= p[1] <= 4)
    source_id = next(key for key, p in source['vertices'].items() if p[:2] == [.125, .125])
    normal = normals[source_id]
    expected = [p+depth*n for p, n in zip(source['vertices'][source_id], normal)]
    error = max(abs(a-b) for a, b in zip(mesh['vertices'][ids[0]], expected))
    assert error < 2e-6, (mesh['vertices'][ids[0]], expected)
    return dict(local_normal_depth=depth, source_normal=normal, expected=expected, maximum_coordinate_error=error)


def check_upper_section(client, source, mesh, width, depth):
    source_triangles, normals = source_samples(source, lambda p: -4 <= p[0] <= 4 and -4 <= p[1] <= 4)
    chart_triangles = [(ids, ps, [p[:2] for p in ps]) for ids, ps, _ in source_triangles]
    witnesses = []
    for role, radius, amount in [('shoulder_collar', width, 0), ('floor_collar', width-.25, depth)]:
        candidates = {str(v) for key in refs(client, 'reinforcement.'+role) for v in mesh['faces'][key]['vertices']}
        for sign in (-1, 1):
            base, normal = sample_source_uv(chart_triangles, normals, [sign*radius*15/math.sqrt(226), 2+sign*radius/math.sqrt(226)])
            expected = [p+amount*n for p, n in zip(base, normal)]
            error = min(max(abs(a-b) for a, b in zip(mesh['vertices'][v], expected)) for v in candidates)
            assert error < 3e-6, (role, expected, error)
            witnesses.append(dict(role=role, half_width=radius, normal_depth=amount, expected=expected, maximum_coordinate_error=error))
    return witnesses


def recovery(client, folder, baseline, program, baseline_source):
    checkpoint = folder/'authoring.native.json'
    client.call(dict(command='save', path=str(checkpoint)))
    request = dict(command='apply', request_id='change-curvature-and-profile', expected_revision=1,
                   commands=[dict(command='set_parameters', values=CHANGED)])
    preview = client.call(dict(request, command='prepare'))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='discard', token=preview['token']))
    client.call(request)
    assert client.call(request)['receipt']['replayed']
    changed = client.call(dict(command='get_mesh'))['mesh']
    assert_position_change(baseline, changed)
    assert connectivity(baseline) == connectivity(changed)
    changed_source = copy.deepcopy(baseline_source)
    for point in changed_source['vertices'].values():
        point[2] = CHANGED['curvature']*point[0]*point[0]
    check_junction(client, changed_source, changed, CHANGED['rib_depth'])
    width_witnesses = check_upper_section(client, changed_source, changed, CHANGED['rib_width'], CHANGED['rib_depth'])
    changed_positions = {tuple(p) for p in changed['vertices'].values()}
    for key in boundary_vertices(changed_source):
        assert tuple(changed_source['vertices'][key]) in changed_positions
    changed_checkpoint = folder/'changed-authoring.native.json'
    client.call(dict(command='save', path=str(changed_checkpoint)))
    invalid = prefix(program, 'reinforcement')
    for name, value in CHANGED.items():
        invalid['parameters'][name]['value'] = value
    invalid['parameters']['curvature'].update(value=1., max=1.)
    def expand_height_queries(value):
        if isinstance(value, dict):
            if value.get('kind') in ('face_bounds', 'edge_bounds', 'vertex_bounds'):
                value['min'][2], value['max'][2] = -100, 100
            for item in value.values():
                expand_height_queries(item)
        elif isinstance(value, list):
            for item in value:
                expand_height_queries(item)
    expand_height_queries(invalid)
    failed = client.call(dict(command='apply', request_id='reject-angle', expected_revision=2,
        commands=[dict(command='replace_program', program=invalid)]), ok=False)
    assert failed['revision'] == 2
    cause = failed['diagnostic']['cause']
    rejection_condition = 'surface patch exceeds chart normal angle or reverses projection'
    assert cause['condition'] == rejection_condition
    assert cause['operation']['kind'] == 'surface_profile_network'
    after = folder/'after-rejection.native.json'
    client.call(dict(command='save', path=str(after)))
    old, old_allocator = native_payload(changed_checkpoint)
    new, new_allocator = native_payload(after)
    assert old == new and new_allocator >= old_allocator
    client.call(dict(command='undo', expected_revision=2))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='redo', expected_revision=3))
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    derived, exports, intersections = {}, {}, {}
    for label, path, expected in [('baseline', checkpoint, baseline), ('changed', changed_checkpoint, changed)]:
        revision = client.call(dict(command='inspect'))['revision']
        client.call(dict(command='load', expected_revision=revision, path=str(path)))
        assert canonical_mesh(client.call(dict(command='get_mesh'))['mesh']) == canonical_mesh(expected)
        restored = client.call(dict(command='inspect'))
        expected_parameters = copy.deepcopy(program['parameters'])
        if label == 'changed':
            for name, value in CHANGED.items():
                expected_parameters[name]['value'] = value
        assert restored['program']['parameters'] == expected_parameters
        full = copy.deepcopy(program)
        full['parameters'] = restored['program']['parameters']
        client.call(dict(command='apply', request_id='derive-'+label, expected_revision=restored['revision'],
                         commands=[dict(command='replace_program', program=full)]))
        assert client.call(dict(command='inspect'))['program']['parameters'] == full['parameters']
        derived[label] = client.call(dict(command='get_mesh'))['mesh']
        inspect_mesh(derived[label], True)
        assert tuple(len(derived[label][key]) for key in ('vertices', 'edges', 'faces')) == EXPECTED_COUNTS['smooth']
        assert client.call(dict(command='intersections'))['intersections'] == []
        intersections[label] = dict(executor='CPU spatial query', count=0)
        save(folder/(label+'-derived.mesh.json'), derived[label])
        glb = folder/(label+'-derived.glb')
        client.call(dict(command='export_glb', path=str(glb)))
        exports[label] = glb.read_bytes()
    assert_position_change(derived['baseline'], derived['changed'])
    return dict(preview_discard=True, replay=True, undo_redo=True,
                rejection_full_native_payload_exact_except_allocator=True,
                rejection_condition=rejection_condition, derived_finish_intersections=intersections,
                saved_authoring_cage_and_full_recipe=True, restored_parameters=CHANGED,
                independent_changed_width_witnesses=width_witnesses,
                id_independent_regeneration=True, independently_changed_curvature_perimeter_vertices=len(boundary_vertices(changed_source))), derived, exports


def run(binary, output, reference, program):
    output.mkdir()
    meshes, exports, reports = {}, {}, {}
    for stage in STAGES:
        folder = output/stage
        folder.mkdir()
        client = Client(binary, folder, reference, response_timeout=600)
        try:
            caps = client.call(dict(command='capabilities'))
            assert (caps['backend'] == 'explicit-reference') == reference
            if not reference:
                assert caps['adapter']
            client.call(dict(command='describe_operation', operation='surface_profile_network'))
            request = dict(command='apply', request_id='build', expected_revision=0,
                           commands=[dict(command='define_program', program=prefix(program, stage))])
            preview = client.call(dict(request, command='prepare'))
            assert not client.call(dict(command='get_mesh'))['mesh']['faces']
            client.call(dict(command='commit', token=preview['token']))
            mesh = client.call(dict(command='get_mesh'))['mesh']
            meshes[stage] = mesh
            reports[stage] = inspect_mesh(mesh, stage in ('shell', 'smooth'))
            assert tuple(len(mesh[key]) for key in ('vertices', 'edges', 'faces')) == EXPECTED_COUNTS[stage]
            if stage == 'base':
                reports[stage]['curved_before_details'] = check_curvature(mesh, program['parameters']['curvature']['value'])
            if stage == 'border':
                reports[stage]['island'] = retained_source(meshes['base'], mesh, island=True)
                reports[stage]['local_depth'] = check_border_depth(client, meshes['base'], mesh)
                reports[stage]['shoulders'] = check_zero_depth_shoulders(client, meshes['base'], mesh)
            if stage == 'reinforcement':
                reports[stage]['locality'] = retained_source(meshes['border'], mesh)
                reports[stage]['junction'] = check_junction(client, meshes['base'], mesh, program['parameters']['rib_depth']['value'])
                reports[stage]['width_witnesses'] = check_upper_section(client, meshes['base'], mesh, program['parameters']['rib_width']['value'], program['parameters']['rib_depth']['value'])
            if stage == 'shell':
                cage = meshes['reinforcement']
                assert len(mesh['vertices']) == 2*len(cage['vertices'])
                assert len(mesh['faces']) == 2*len(cage['faces'])+reports['reinforcement']['boundary_edges']
                area = sum(sum(meshes['base']['vertices'][str(a)][0]*meshes['base']['vertices'][str(b)][1]-meshes['base']['vertices'][str(b)][0]*meshes['base']['vertices'][str(a)][1] for a,b in zip(face['vertices'], face['vertices'][1:]+face['vertices'][:1]))/2 for face in meshes['base']['faces'].values())
                expected = area*program['parameters']['thickness']['value']
                volume = signed_volume(mesh)
                # Integral projection of a normal-displaced feature can change
                # the open sheet footprint internally but its fixed perimeter
                # leaves this authored-direction shell volume unchanged.
                assert abs(volume-expected) < 2e-4, (volume, expected)
                reports[stage]['signed_volume'] = dict(expected=expected, measured=volume)
            if stage == 'smooth':
                inspect_subdivision(meshes['shell'], mesh)
                assert canonical_mesh(mesh) == canonical_mesh(meshes['derived_baseline'])
                reports[stage]['cpu_intersection_query_same_canonical_geometry'] = reports['reinforcement']['recovery']['derived_finish_intersections']['baseline']
            save(folder/'mesh.json', mesh)
            glb = folder/'model.glb'
            client.call(dict(command='export_glb', path=str(glb)))
            exports[stage] = glb.read_bytes()
            client.call(dict(command='view', path=str(folder/'viewer.html')))
            if stage == 'reinforcement':
                reports[stage]['recovery'], derived, derived_exports = recovery(client, folder, mesh, program, meshes['base'])
                for label, value in derived.items():
                    meshes['derived_'+label] = value
                    exports['derived_'+label] = derived_exports[label]
            if stage == 'smooth':
                assert exports[stage] == exports['derived_baseline']
            print(f'{output.name}: {stage} verified', flush=True)
        finally:
            client.close()
    report = dict(backend=caps['backend'], adapter=caps['adapter'], stages=reports)
    save(output/'report.json', report)
    return meshes, exports, report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode', choices=['reference', 'gpu', 'both'], default='both')
    args = parser.parse_args()
    if not args.out.resolve().is_relative_to(ROOT/'artifacts/local'):
        parser.error('--out must be fresh and under artifacts/local')
    out = fresh_output(args.out)
    example = ROOT/'docs/examples/surface-profiles.jsonl'
    program = load_program(example)
    inputs = [args.binary.resolve(), Path(__file__).resolve(), example]
    hashes = {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs}
    (out/'program.jsonl').write_bytes(example.read_bytes())
    (out/'executed-driver.py').write_bytes(Path(__file__).read_bytes())
    modes = ['reference', 'gpu'] if args.mode == 'both' else [args.mode]
    results = {mode: run(args.binary.resolve(), out/mode, mode == 'reference', program) for mode in modes}
    if args.mode == 'both':
        assert results['reference'][:2] == results['gpu'][:2]
    assert hashes == {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs}
    save(out/'summary.json', dict(status='passed', exact_mesh_and_glb_agreement=args.mode == 'both',
        input_sha256=hashes, mesh_snapshots_per_executor=len(next(iter(results.values()))[0]),
        glb_snapshots_per_executor=len(next(iter(results.values()))[1]),
        reports={mode: result[2] for mode, result in results.items()}))
    print(out/'summary.json')


if __name__ == '__main__':
    main()
