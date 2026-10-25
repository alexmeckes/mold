#!/usr/bin/env python3
"""Bounded attached quad-detail acceptance, using fresh output and explicit executors.

Quality measurements are finite geometric samples, never analytic limit-surface
or performance claims. A/B comparisons must use identical topology and fixed
boundary, and report their actual positional difference alongside normal changes.
"""
import math


def sub(a, b):
    return [x-y for x, y in zip(a, b)]


def norm(a):
    return math.sqrt(sum(x*x for x in a))


def cross(a, b):
    return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2],
            a[0]*b[1]-a[1]*b[0]]


def finite_quality(mesh, selected_faces):
    """Independent area normals and edgewise finite normal-turn distribution.

Only edges with two owners inside the explicitly supplied region are measured;
region boundary creases do not contaminate the statistic. The primary normal-turn
measure includes the declared internal quad diagonals and uses actual triangle
normals. The separate quad measure uses area-averaged triangle normals.
    """
    selected = set(map(str, selected_faces))
    incidence, normals, areas = {}, {}, {}
    triangle_incidence, triangle_normals, triangle_areas, within_quad = {}, {}, {}, []
    for key in sorted(selected):
        face = mesh['faces'][key]
        ids = list(map(str, face['vertices']))
        assert len(ids) == 4
        points = [mesh['vertices'][v] for v in ids]
        split = ((0, 1, 3), (1, 2, 3)) if face.get('quad_diagonal') == 'one_three' else ((0, 1, 2), (0, 2, 3))
        ns = [cross(sub(points[b], points[a]), sub(points[c], points[a]))
              for a, b, c in split]
        assert all(norm(n) > 1e-12 for n in ns)
        unit = [[x/norm(n) for x in n] for n in ns]
        within_quad.append(math.acos(max(-1., min(1., sum(x*y for x,y in zip(*unit))))))
        for triangle, (indices, normal) in enumerate(zip(split, ns)):
            owner = (key, triangle)
            triangle_normals[owner] = [x/norm(normal) for x in normal]
            triangle_areas[owner] = norm(normal)/2
            corners = [ids[i] for i in indices]
            for a, b in zip(corners, corners[1:]+corners[:1]):
                triangle_incidence.setdefault(tuple(sorted((a,b))), []).append(owner)
        total = [sum(n[k] for n in ns) for k in range(3)]
        size = norm(total)
        assert size > 1e-12
        normals[key] = [x/size for x in total]
        areas[key] = sum(norm(n) for n in ns)/2
        for a, b in zip(ids, ids[1:]+ids[:1]):
            incidence.setdefault(tuple(sorted((a, b))), []).append(key)
    turns, curvatures = [], []
    for edge, owners in incidence.items():
        assert len(owners) <= 2
        if len(owners) != 2:
            continue
        a, b = owners
        cosine = sum(x*y for x, y in zip(normals[a], normals[b]))
        angle = math.acos(max(-1., min(1., cosine)))
        edge_length = norm(sub(*(mesh['vertices'][v] for v in edge)))
        # Dual distance from face area/edge length, a finite local scale.
        dual_distance = (areas[a]+areas[b])/(2*edge_length)
        turns.append(angle)
        curvatures.append(angle/dual_distance)
    assert turns
    def distribution(values):
        average = sum(values)/len(values)
        return dict(mean=average, rms=math.sqrt(sum(x*x for x in values)/len(values)),
                    maximum=max(values), standard_deviation=math.sqrt(
                        sum((x-average)**2 for x in values)/len(values)))
    triangle_turns, triangle_curvatures = [], []
    for edge, owners in triangle_incidence.items():
        assert len(owners) <= 2
        if len(owners) != 2:
            continue
        a, b = owners
        angle = math.acos(max(-1., min(1., sum(x*y for x,y in
            zip(triangle_normals[a], triangle_normals[b])))))
        edge_length = norm(sub(*(mesh['vertices'][v] for v in edge)))
        dual_distance = 2*(triangle_areas[a]+triangle_areas[b])/(3*edge_length)
        triangle_turns.append(angle)
        triangle_curvatures.append(angle/dual_distance)
    return dict(faces=len(selected), interior_quad_edges=len(turns),
                interior_triangle_edges_including_diagonals=len(triangle_turns),
                normal_turn_radians=distribution(triangle_turns),
                finite_curvature_per_model_unit=distribution(triangle_curvatures),
                area_averaged_quad_normal_turn_radians=distribution(turns),
                within_quad_triangle_normal_jump_radians=distribution(within_quad))


def compare_same_topology(before, after):
    """Require exact correspondence; audit all boundary positions independently."""
    assert before['faces'] == after['faces']
    assert before['edges'] == after['edges']
    assert before.get('game_attributes') == after.get('game_attributes')
    assert before['vertices'].keys() == after['vertices'].keys()
    incidence = {}
    for face in before['faces'].values():
        ids = list(map(str, face['vertices']))
        for a, b in zip(ids, ids[1:]+ids[:1]):
            incidence.setdefault(tuple(sorted((a, b))), 0)
            incidence[tuple(sorted((a, b)))] += 1
    boundary = {v for edge, count in incidence.items() if count == 1 for v in edge}
    assert boundary
    assert all(before['vertices'][v] == after['vertices'][v] for v in boundary)
    errors = [norm(sub(before['vertices'][v], after['vertices'][v])) for v in before['vertices']]
    return dict(fixed_boundary_vertices=len(boundary), maximum_position_difference=max(errors),
                rms_position_difference=math.sqrt(sum(x*x for x in errors)/len(errors)))


def metric_self_check():
    """Known flat, 45-degree fold and diagonal-warp controls."""
    vertices = {str(y*3+x): [float(x), float(y), 0.]
                for y in range(2) for x in range(3)}
    mesh = dict(vertices=vertices, faces={
        'a': dict(vertices=[0,1,4,3]), 'b': dict(vertices=[1,2,5,4])})
    flat = finite_quality(mesh, ['a','b'])
    assert flat['normal_turn_radians']['maximum'] < 1e-7
    vertices['2'][2] = vertices['5'][2] = 1.
    crease = finite_quality(mesh, ['a','b'])
    assert abs(crease['normal_turn_radians']['maximum']-math.pi/4) < 1e-7
    assert crease['within_quad_triangle_normal_jump_radians']['maximum'] < 1e-7
    vertices['5'][2] = 0.
    warp = finite_quality(mesh, ['a','b'])
    assert warp['within_quad_triangle_normal_jump_radians']['maximum'] > .5
    return dict(flat_zero=True, known_45_degree_fold=True, diagonal_warp_detected=True)


def through_step(program, name):
    index = next(i for i, step in enumerate(program['steps']) if step['name'] == name)
    return program['steps'][:index+1]


def run_program(binary, output, reference, program):
    from check import Client
    client = Client(binary, output, reference, response_timeout=600)
    client.call(dict(command='apply', request_id='build', expected_revision=0,
                     commands=[dict(command='define_program', program=program)]))
    return client


def quality_comparison(binary, output, reference, program):
    import copy
    from check import save
    results, meshes = {}, {}
    for variant, values in [('abrupt', (.2, -.2)), ('distributed', (.1, -.1))]:
        stage = output / variant
        stage.mkdir()
        control = copy.deepcopy(program)
        control['steps'] = through_step(control, 'network')
        for name, value in zip(('transition_outer', 'transition_inner'), values):
            control['parameters'][name]['value'] = value
        client = run_program(binary, stage, reference, control)
        try:
            cage = client.call(dict(command='get_mesh'))['mesh']
            control['steps'].append(dict(name='finite', action=dict(kind='edit',
                target=dict(source=dict(kind='output',step='network',role='faces'),
                            entity_kind='face',min_count=1024,max_count=1024),
                operation=dict(kind='subdivide'))))
            client.call(dict(command='apply', request_id='finite-subdivide', expected_revision=1,
                commands=[dict(command='replace_program', program=control)]))
            sampled = client.call(dict(command='get_mesh'))['mesh']
            # Explicit fixed-coordinate ROI includes the attached raised/recessed
            # transition and its T junction; it excludes the separate X junction.
            selected = [key for key, f in sampled['faces'].items() if all(
                -.85 <= sampled['vertices'][str(v)][0] <= .85 and
                -3.55 <= sampled['vertices'][str(v)][1] <= -.45
                for v in f['vertices'])]
            results[variant] = finite_quality(sampled, selected)
            meshes[variant] = (cage, sampled)
            save(stage / 'cage.mesh.json', cage)
            save(stage / 'finite-subdivision.mesh.json', sampled)
            client.call(dict(command='view', path=str(stage / 'viewer.html')))
            client.call(dict(command='export_glb', path=str(stage / 'model.glb')))
        finally:
            client.close()
    results['correspondence'] = compare_same_topology(meshes['abrupt'][0], meshes['distributed'][0])
    results['sample_correspondence'] = compare_same_topology(meshes['abrupt'][1], meshes['distributed'][1])
    assert results['correspondence']['maximum_position_difference'] <= .100001
    assert results['sample_correspondence']['maximum_position_difference'] <= .100001
    anchors = {}
    for name, xy, depth in [('rim', (0., -3.), .2), ('channel', (0., 0.), -.2)]:
        positions = []
        for cage, _ in meshes.values():
            point = next(p for p in cage['vertices'].values() if tuple(p[:2]) == xy)
            assert abs(point[2]-depth) < 1e-7
            positions.append(point)
        assert positions[0] == positions[1]
        anchors[name] = positions[0]
    results['fixed_represented_depth_anchors'] = anchors
    before = results['abrupt']['normal_turn_radians']['rms']
    after = results['distributed']['normal_turn_radians']['rms']
    assert after < before, (before, after)
    assert results['distributed']['normal_turn_radians']['maximum'] <= results['abrupt']['normal_turn_radians']['maximum']
    assert results['distributed']['within_quad_triangle_normal_jump_radians']['maximum'] < results['abrupt']['within_quad_triangle_normal_jump_radians']['maximum']
    assert results['distributed']['finite_curvature_per_model_unit']['rms'] < results['abrupt']['finite_curvature_per_model_unit']['rms']
    results['normal_turn_rms_reduction_fraction'] = 1-after/before
    results['scope'] = ('Authored abrupt versus distributed signed node depths, same source graph, '
        'width, refinement, topology, material/UV fields and fixed perimeter; finite one-pass '
        'subdivision geometric normals inside explicit flat attachment ROI. Endpoint ridge '
        'and channel depths remain +0.2 and -0.2. This is not an automatic fairing guarantee.')
    save(output / 'report.json', results)
    return results


def run(binary, output, reference, requests):
    import copy
    from check import save
    from verify_quad_bevel_routes import inspect_mesh, inspect_shell, inspect_subdivision
    from verify_connected_bevels import canonical_mesh
    from verify_curved_modeling import connectivity
    output.mkdir()
    program = requests[1]['commands'][0]['program']
    reports, meshes = {}, {}
    caps = None
    for name, last in [('flat_cage','network'),('cage','curvature'),
                       ('shell','armor'),('subdivision','finish')]:
        stage = output / name
        stage.mkdir()
        control = copy.deepcopy(program)
        control['steps'] = through_step(control, last)
        client = run_program(binary, stage, reference, control)
        try:
            caps = client.call(dict(command='capabilities'))
            assert (caps['backend'] == 'explicit-reference') == reference
            if not reference:
                assert caps['adapter']
            mesh = client.call(dict(command='get_mesh'))['mesh']
            reports[name] = inspect_mesh(mesh, name in ('shell','subdivision'))
            meshes[name] = mesh
            if name == 'flat_cage':
                from verify_connected_bevels import refs
                assert len(refs(client,'network.vertices.junctions')) == 2
                graph_edges = refs(client,'network.edges.graph')
                assert len(graph_edges) == 132
                graph_degree = {}
                for edge in graph_edges:
                    for vertex in mesh['edges'][edge]['vertices']:
                        graph_degree[vertex] = graph_degree.get(vertex,0)+1
                assert sorted(d for d in graph_degree.values() if d>2) == [3,4]
                anchors = {}
                for anchor, xy, depth in [('rim_attachment',(0.,-3.),.2),
                                          ('recessed_x',(0.,0.),-.2)]:
                    point = next(p for p in mesh['vertices'].values() if tuple(p[:2]) == xy)
                    assert abs(point[2]-depth) < 1e-7
                    anchors[anchor] = point
                reports[name]['represented_attachment_depths'] = anchors
                reports[name]['independent_graph_junction_degrees'] = [3,4]
                assert any(p[2]>.19 for p in mesh['vertices'].values())
                assert any(p[2]<-.19 for p in mesh['vertices'].values())
                reports[name]['attached_t_and_x_junctions'] = 2
            if name == 'cage':
                assert connectivity(mesh) == connectivity(meshes['flat_cage'])
            if name == 'shell':
                reports[name].update(inspect_shell(meshes['cage'], mesh, reports['cage'], .125))
            if name == 'subdivision':
                inspect_subdivision(meshes['shell'],mesh)
            save(stage / 'mesh.json', mesh)
            client.call(dict(command='view',path=str(stage / 'viewer.html')))
            client.call(dict(command='export_glb',path=str(stage / 'model.glb')))
            if name in ('flat_cage','subdivision'):
                baseline = mesh
                client.call(requests[3])
                changed = client.call(dict(command='get_mesh'))['mesh']
                assert connectivity(changed) == connectivity(baseline)
                assert changed['vertices'] != baseline['vertices']
                client.call(dict(command='undo',expected_revision=2))
                assert client.call(dict(command='get_mesh'))['mesh'] == baseline
                client.call(dict(command='redo',expected_revision=3))
                assert client.call(dict(command='get_mesh'))['mesh'] == changed
                path = stage / 'document.native.json'
                if name == 'flat_cage':
                    client.call(dict(command='save',path=str(path)))
                    client.call(dict(command='load',expected_revision=4,path=str(path)))
                    reports[name]['native_continuation'] = True
                else:
                    failure = client.call(dict(command='save',path=str(path)),ok=False)
                    assert 'checkpoint exceeds 64 MiB bound' in failure['error']
                    assert failure['revision'] == 4
                    assert client.call(dict(command='get_mesh'))['mesh'] == changed
                    reports[name]['full_history_native_checkpoint'] = dict(
                        status='rejected_without_mesh_mutation',limit_bytes=64*1024*1024,
                        error=failure['error'])
                client.call(dict(command='apply',request_id='restore-baseline',expected_revision=4,
                    commands=[dict(command='set_parameters',values={k:v['value'] for k,v in program['parameters'].items()})]))
                assert canonical_mesh(client.call(dict(command='get_mesh'))['mesh']) == canonical_mesh(baseline)
                reports[name]['parameter_regeneration_undo_redo'] = True
        finally:
            client.close()
    quality = output / 'quality'
    quality.mkdir()
    report = dict(backend=caps['backend'],adapter=caps['adapter'],stages=reports,
                  quality=quality_comparison(binary,quality,reference,program),
                  limitations='Planar convex-quad disk input, whole-component refinement; internal raised ridge; finite sampled subdivision, no analytic fillet or limit-surface guarantee; full subdivision history exceeds the 64 MiB native checkpoint bound, editable native continuation validated on flat graph stage; optimization paused.')
    save(output / 'report.json', report)
    return meshes, report


def main():
    import argparse
    import hashlib
    import json
    from pathlib import Path
    from check import ROOT, fresh_output, save
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    args = parser.parse_args()
    self_check = metric_self_check()
    binary_sha256 = hashlib.sha256(args.binary.read_bytes()).hexdigest()
    output = fresh_output(args.out)
    requests = [json.loads(line) for line in (ROOT / 'docs/examples/branching-forearm.jsonl').read_text().splitlines() if line.strip()]
    results, reports = {}, {}
    for mode in (['reference','gpu'] if args.mode == 'both' else [args.mode]):
        results[mode], reports[mode] = run(args.binary.resolve(),output/mode,mode=='reference',requests)
    if args.mode == 'both':
        assert results['reference'] == results['gpu']
        assert reports['reference']['quality'] == reports['gpu']['quality']
        for stage in ('flat_cage','cage','shell','subdivision'):
            assert (output/'reference'/stage/'model.glb').read_bytes() == (output/'gpu'/stage/'model.glb').read_bytes()
    assert hashlib.sha256(args.binary.read_bytes()).hexdigest() == binary_sha256
    save(output/'summary.json',dict(status='passed',binary_sha256=binary_sha256,
        reports=reports,metric_self_check=self_check,exact_executor_mesh_stage_glb_equality=args.mode=='both'))
    print(json.dumps(dict(status='passed',output=str(output))))


if __name__ == '__main__':
    main()
