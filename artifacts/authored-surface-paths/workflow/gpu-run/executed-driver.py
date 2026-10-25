#!/usr/bin/env python3
"""Authored curved helmet panel acceptance; explicit executors and fresh outputs."""
import argparse
import copy
import hashlib
import math
from pathlib import Path

from check import ROOT, Client, fresh_output, save
from authored_path_oracles import (authored_off_source_edges, expanded_graph_witness, fillet_samples, inspect_quad_mesh as inspect_mesh, junction_incidence,
                                   match_positions, signed_turns, source_sampler, station_value)
from verify_connected_bevels import canonical_mesh, refs
from verify_extended_profiles import assert_position_change, signed_volume
from verify_modeling_composition import load_program
from verify_quad_bevel_routes import inspect_subdivision
from verify_quad_profile_graph import prefix
from verify_surface_profile_quality import metrics_with_means
from verify_surface_profiles import boundary_vertices, check_curvature, native_payload

STAGES = ['base', 'border', 'cage', 'shell', 'smooth']
CHANGED = dict(curvature=9/1024, corner_width=1., corner_floor=.625,
               corner_depth=.375, corner_radius=3.125, corner_y=3.375)


def scalar(value, program):
    return (program['parameters'][value['parameter']]['value']*value.get('scale', 1)+value.get('offset', 0)
            if isinstance(value, dict) else value)


def resolved_params(program, stage):
    params = next(step for step in program['steps'] if step['name'] == stage)['action']['operation']['params']
    def resolve(value):
        if isinstance(value, dict):
            return scalar(value, program) if 'parameter' in value else {key:resolve(item) for key, item in value.items()}
        return list(map(resolve, value)) if isinstance(value, list) else value
    return resolve(params)


def source_bounds(program, stage):
    query = next(step for step in program['steps'] if step['name'] == stage)['action']['target']['source']['query']
    return query['min'][:2], query['max'][:2]


def outside_exact(source, mesh, program, stages, preserve_ids=True, require_retained=True):
    result_faces = {tuple(tuple(mesh['vertices'][str(v)]) for v in face['vertices']):(key, face)
                    for key, face in mesh['faces'].items()}
    retained, edge_pairs = [], set()
    for key, face in source['faces'].items():
        ps = [source['vertices'][str(v)] for v in face['vertices']]
        def contained(stage):
            lower, upper = source_bounds(program, stage)
            return all(all(lower[i] <= p[i] <= upper[i] for i in range(2)) for p in ps)
        if any(contained(stage) for stage in stages):
            continue
        if preserve_ids:
            result_key, result_face = key, mesh['faces'][key]
            assert result_face == face
            for vertex in face['vertices']:
                assert mesh['vertices'][str(vertex)] == source['vertices'][str(vertex)]
        else:
            result_key, result_face = result_faces[tuple(map(tuple, ps))]
            assert {k:v for k,v in result_face.items() if k != 'vertices'} == {k:v for k,v in face.items() if k != 'vertices'}
        for channel in ('uv1', 'colors'):
            before = source.get('game_attributes', {}).get(channel, {})
            if key in before:
                assert mesh['game_attributes'][channel][result_key] == before[key]
        retained.append(key)
        vertices = list(map(str, face['vertices']))
        edge_pairs.update(tuple(sorted(pair)) for pair in zip(vertices,vertices[1:]+vertices[:1]))
    assert retained or not require_retained
    exact_edges = 0
    if preserve_ids:
        for key, edge in source['edges'].items():
            if tuple(sorted(map(str,edge['vertices']))) in edge_pairs:
                assert mesh['edges'][key] == edge
                exact_edges += 1
    positions = set(map(tuple, mesh['vertices'].values()))
    for key in boundary_vertices(source):
        assert (mesh['vertices'][key] == source['vertices'][key] if preserve_ids
                else tuple(source['vertices'][key]) in positions)
    return dict(exact_outside_faces=len(retained), exact_original_perimeter_vertices=len(boundary_vertices(source)),
                exact_outside_edges=exact_edges, same_revision_ids_checked=preserve_ids)


def attributes(mesh):
    colors = mesh['game_attributes']['colors']
    assert set(colors) == set(mesh['faces'])
    expected = [.12, .22, .31, 1]
    assert all(len(colors[key]) == 4 and all(max(abs(a-b) for a,b in zip(rgba, expected)) < 2e-7
               for rgba in colors[key]) for key in colors)
    assert all(face['material'] == 3 and len(face['corner_uvs']) == 4 for face in mesh['faces'].values())
    return dict(material=3, all_face_colors_preserved=True, complete_corner_uvs=True)


def path_witnesses(client, source, mesh, program, stage):
    from profile_transition_metrics import triangles
    params = resolved_params(program, stage)
    nodes, section = params['nodes'], params['section']
    bounds = source_bounds(program, stage)
    lift = source_sampler(source, bounds)
    turns, circles, rounded_sections = [], [], []
    for path in params['paths']:
        sequence = path['nodes']
        for j, index in enumerate(sequence):
            node = nodes[index]
            if not node['radius']:
                continue
            assert path['closed'] or 0 < j < len(sequence)-1
            circle = fillet_samples(nodes[sequence[j-1]]['position'], node['position'],
                                    nodes[sequence[(j+1)%len(sequence)]]['position'],
                                    node['radius'], params['turn_segments'])
            depth = station_value(node, section, 'depth')
            turns.extend(lift(q, depth) for q in circle['samples'])
            circles.append(circle)
            # Interior equally spaced circle samples have radial miter rows.
            # The chord turn is sweep/segments, giving offset w/cos(turn/2).
            width = station_value(node, section, 'width')
            floor = station_value(node, section, 'floor_width')
            bands = [(floor-section['floor_collar'], depth), (floor, depth),
                     (width, 0), (width+section['shoulder_collar'], 0)]
            bands.extend((floor+knot['offset']/(section['width']-section['floor_width'])*(width-floor),
                          knot['depth']/section['depth']*depth) for knot in section['wall_profile'])
            miter = 1/math.cos(abs(circle['sweep_radians'])/params['turn_segments']/2)
            for point in circle['samples'][1:-1]:
                radial = [(point[i]-circle['center'][i])/node['radius'] for i in range(2)]
                for half_width, amount in bands:
                    for sign in (-1, 1):
                        rounded_sections.append(lift([point[i]+sign*half_width*miter*radial[i] for i in range(2)],amount))
    if turns:
        actual = [mesh['vertices'][key] for key in refs(client, stage+'.vertices.turns')]
        radius_report = match_positions(actual, turns, exact=True)
        rounded_report = match_positions(list(mesh['vertices'].values()), rounded_sections)
    else:
        empty = client.call(dict(command='resolve', name=stage+'.vertices.turns'), ok=False)
        assert empty['diagnostic']['condition'] == 'invalid document: selection is empty after topology changes'
        assert rounded_sections == []
        radius_report = dict(witnesses=0, straight_authored_path=True)
        rounded_report = dict(witnesses=0, straight_authored_path=True)
    report = dict(radius_samples=radius_report, circular_turns=circles,
                  independent_initial_edge_distance=authored_off_source_edges(source, [node['position'] for node in nodes]))
    report['rounded_section_dimensions'] = rounded_report
    report['expanded_graph'] = expanded_graph_witness(mesh, params, refs(client, stage+'.vertices.path_samples'),
                                                       refs(client, stage+'.edges.centerline'), lift)
    assert params['direction'] == [0, 0, 1]
    shoulder_mesh = dict(mesh, faces={key:mesh['faces'][key] for key in refs(client, stage+'.shoulders')})
    deviations = []
    for tri in triangles(shoulder_mesh):
        for weights in [(1/3, 1/3, 1/3), (.5, .5, 0), (.5, 0, .5), (0, .5, .5)]:
            point = [sum(w*p[i] for w,p in zip(weights,tri)) for i in range(3)]
            deviations.append(abs(point[2]-lift(point[:2], 0)[2]))
    assert deviations and max(deviations) <= params['max_source_deviation']+4e-6
    report['zero_depth_shoulders'] = dict(finite_triangle_samples=len(deviations),
         maximum_directional_source_deviation=max(deviations), authored_bound=params['max_source_deviation'],
         limitation='finite centroid and edge-midpoint audit, not continuous extrema')
    # Every authored station is witnessed at its normal-displaced center and its
    # square-cap corners: each extends one half width along and across the path.
    leaf = nodes[params['paths'][-1]['nodes'][-1]]
    previous = nodes[params['paths'][-1]['nodes'][-2]]
    axis = [leaf['position'][i]-previous['position'][i] for i in range(2)]
    length = math.hypot(*axis)
    across = [-axis[1]/length, axis[0]/length]
    expected = [lift(leaf['position'][:2], station_value(leaf, section, 'depth'))]
    for radius, amount in [(station_value(leaf, section, 'floor_width'), station_value(leaf, section, 'depth')),
                           (station_value(leaf, section, 'width'), 0)]:
        for sign in (-1, 1):
            expected.append(lift([leaf['position'][i]+radius*axis[i]/length+sign*radius*across[i]
                                  for i in range(2)], amount))
    report['station_dimensions'] = match_positions(list(mesh['vertices'].values()), expected)
    if stage == 'border':
        # The fixture's equal-radius bottom corners leave a symmetric straight
        # run. Its transverse midpoint rows independently witness default width,
        # floor width, wall depth, and zero-depth shoulder collar.
        first, second = (nodes[index] for index in params['paths'][0]['nodes'][:2])
        assert first['radius'] == second['radius'] and first['position'][1] == second['position'][1]
        center = [(first['position'][i]+second['position'][i])/2 for i in range(2)]
        section_expected = [lift(center, section['depth'])]
        bands = [(section['floor_width'], section['depth']), (section['width'], 0),
                 (section['width']+section['shoulder_collar'], 0)]
        bands.extend((section['floor_width']+knot['offset'], knot['depth']) for knot in section['wall_profile'])
        for radius, amount in bands:
            for sign in (-1, 1):
                section_expected.append(lift([center[0], center[1]+sign*radius], amount))
        report['default_section_dimensions'] = match_positions(list(mesh['vertices'].values()), section_expected)
        cycle = [nodes[index]['position'] for index in params['paths'][0]['nodes']]
        turn_signs = signed_turns(cycle)
        assert min(turn_signs) < 0 < max(turn_signs)
        report['genuine_concavity'] = dict(signed_cross_products=turn_signs)
        junctions = refs(client, stage+'.vertices.junctions')
        assert len(junctions) == 1
        report['shared_topology'] = junction_incidence(mesh, junctions[0], refs(client, stage+'.edges.centerline'))
        index = set(params['paths'][0]['nodes']) & set(params['paths'][1]['nodes'])
        assert len(index) == 1
        node = nodes[index.pop()]
        report['junction_depth'] = match_positions([mesh['vertices'][junctions[0]]],
                                                   [lift(node['position'][:2], station_value(node, section, 'depth'))], exact=True)
    return report


def full_with_parameters(program, parameters):
    value = copy.deepcopy(program)
    value['parameters'] = copy.deepcopy(parameters)
    return value


def finish_from_checkpoint(client, folder, program, path, expected, expected_parameters):
    revision = client.call(dict(command='inspect'))['revision']
    client.call(dict(command='load', path=str(path), expected_revision=revision))
    assert canonical_mesh(client.call(dict(command='get_mesh'))['mesh']) == canonical_mesh(expected)
    restored = client.call(dict(command='inspect'))
    assert restored['program']['parameters'] == expected_parameters
    recipe = full_with_parameters(program, restored['program']['parameters'])
    client.call(dict(command='apply', request_id='derive-'+path.stem, expected_revision=restored['revision'],
                     commands=[dict(command='replace_program', program=recipe)]))
    mesh = client.call(dict(command='get_mesh'))['mesh']
    inspect_mesh(mesh, True)
    attributes(mesh)
    assert client.call(dict(command='intersections'))['intersections'] == []
    destination = folder/(path.stem+'-derived.glb')
    client.call(dict(command='export_glb', path=str(destination)))
    save(folder/(path.stem+'-derived.mesh.json'), mesh)
    return mesh, destination.read_bytes()


def recovery(client, folder, baseline, source, program):
    checkpoint = folder/'authoring.native.json'
    client.call(dict(command='save', path=str(checkpoint)))
    request = dict(command='apply', request_id='change-path-and-dimensions', expected_revision=1,
                   commands=[dict(command='set_parameters', values=CHANGED)])
    prepared = client.call(dict(request, command='prepare'))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='discard', token=prepared['token']))
    client.call(request)
    assert client.call(request)['receipt']['replayed']
    changed = client.call(dict(command='get_mesh'))['mesh']
    assert_position_change(baseline, changed)
    attributes(changed)
    changed_program = copy.deepcopy(program)
    for key, value in CHANGED.items():
        changed_program['parameters'][key]['value'] = value
    changed_source = copy.deepcopy(source)
    for point in changed_source['vertices'].values():
        point[2] = CHANGED['curvature']*point[0]*point[0]
    changed_witnesses = path_witnesses(client, changed_source, changed, changed_program, 'border')
    path_witnesses(client, changed_source, changed, changed_program, 'cage')
    changed_locality = outside_exact(changed_source, changed, changed_program, ('border','cage'),
                                     preserve_ids=False, require_retained=False)
    changed_checkpoint = folder/'changed-authoring.native.json'
    client.call(dict(command='save', path=str(changed_checkpoint)))
    invalid = prefix(changed_program, 'cage')
    border = next(step for step in invalid['steps'] if step['name'] == 'border')
    border['action']['operation']['params']['nodes'][3]['radius'] = 100
    failure = client.call(dict(command='apply', request_id='reject-overlapping-radius', expected_revision=2,
        commands=[dict(command='replace_program', program=invalid)]), ok=False)
    assert failure['revision'] == 2 and failure['diagnostic']['step'] == 'border'
    assert failure['diagnostic']['cause']['operation']['kind'] == 'surface_profile_paths'
    assert failure['diagnostic']['cause']['condition'] == 'adjacent turn radii consume the authored run'
    after = folder/'after-rejection.native.json'
    client.call(dict(command='save', path=str(after)))
    before_payload, before_allocator = native_payload(changed_checkpoint)
    after_payload, after_allocator = native_payload(after)
    assert before_payload == after_payload and after_allocator >= before_allocator
    client.call(dict(command='undo', expected_revision=2))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='redo', expected_revision=3))
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    derived, exports = {}, {}
    for label, path, cage, parameters in [('baseline', checkpoint, baseline, program['parameters']),
                                         ('changed', changed_checkpoint, changed, changed_program['parameters'])]:
        derived[label], exports[label] = finish_from_checkpoint(client, folder, program, path, cage, parameters)
    assert_position_change(derived['baseline'], derived['changed'])
    return dict(preview_discard=True, replay=True, undo_redo=True, rejection_full_native_payload_except_allocator=True,
                rejection=failure['diagnostic'], changed_border_witnesses=changed_witnesses,
                changed_locality=changed_locality,
                cage_and_full_recipe_reopened_and_derived=True, derived_intersections=0), derived, exports


def quality(binary, folder, reference, program, cage):
    from profile_transition_metrics import height_at, triangles
    folder.mkdir()
    client = Client(binary, folder, reference, response_timeout=600)
    try:
        caps = client.call(dict(command='capabilities'))
        assert (caps['backend'] == 'explicit-reference') == reference
        assert reference or caps['adapter']
        recipe = prefix(program, 'cage')
        step = copy.deepcopy(next(step for step in program['steps'] if step['name'] == 'subdivision'))
        step['action']['target'].update(min_count=len(cage['faces']), max_count=len(cage['faces']))
        recipe['steps'].append(step)
        client.call(dict(command='apply', request_id='finite-quality', expected_revision=0,
                         commands=[dict(command='define_program', program=recipe)]))
        mesh = client.call(dict(command='get_mesh'))['mesh']
        inspect_mesh(mesh, False)
        assert client.call(dict(command='intersections'))['intersections'] == []
        save(folder/'finite-subdivision.mesh.json', mesh)
        destination = folder/'finite-subdivision.glb'
        client.call(dict(command='export_glb', path=str(destination)))
        client.call(dict(command='view', path=str(folder/'viewer.html')))
        cage_triangles = triangles(cage)
        target = lambda x,y: height_at(cage_triangles, x, y)
        regions = []
        for region in quality_regions(program):
            regions.append(dict(region=region, metrics=metrics_with_means(mesh, region, target)))
        report = dict(subdivision='one actual finite Catmull-Clark pass on the open authoring cage',
                    executor=dict(backend=caps['backend'], adapter=caps['adapter']),
                    intersections=dict(executor='CPU represented-triangle spatial query', count=0),
                    target='same original represented authored cage, fixed physical XY; no fitted alignment',
                    limitation='finite grids and equal four-point normal stencils; deviations measure shape loss, not analytic continuity or a generic improvement',
                    regions=regions)
        return mesh, destination.read_bytes(), report
    finally:
        client.close()


def quality_regions(program):
    """Freeze physical regions from authored baseline controls, before evaluation."""
    border, groove = (resolved_params(program, stage) for stage in ('border', 'cage'))
    nodes, cycle = border['nodes'], border['paths'][0]['nodes']
    first, second = [nodes[index]['position'] for index in cycle[:2]]
    assert first[1] == second[1]
    center = [(first[i]+second[i])/2 for i in range(2)]
    half = abs(second[0]-first[0])*.2
    width = border['section']['width']*1.2
    def box(name, xmin, xmax, ymin, ymax):
        return dict(name=name, x_min=xmin, x_max=xmax, y_min=ymin, y_max=ymax, nx=17, ny=17)
    regions = [box('border_floor_and_walls', center[0]-half, center[0]+half, center[1]-width, center[1]+width)]
    points = [nodes[index]['position'] for index in cycle]
    turns = signed_turns(points)
    area = sum(a[0]*b[1]-a[1]*b[0] for a,b in zip(points,points[1:]+points[:1]))
    def turn_box(params, path, j, name):
        sequence, all_nodes = path['nodes'], params['nodes']
        node = all_nodes[sequence[j]]
        circle = fillet_samples(all_nodes[sequence[j-1]]['position'], node['position'],
                                all_nodes[sequence[(j+1)%len(sequence)]]['position'], node['radius'], params['turn_segments'])
        pad = params['section']['width']*1.2
        return box(name, min(p[0] for p in circle['samples'])-pad, max(p[0] for p in circle['samples'])+pad,
                   min(p[1] for p in circle['samples'])-pad, max(p[1] for p in circle['samples'])+pad)
    convex = next(i for i in range(1,len(cycle)) if turns[i]*area > 0 and nodes[cycle[i]]['radius'] > 0)
    concave = next(i for i in range(len(cycle)) if turns[i]*area < 0 and nodes[cycle[i]]['radius'] > 0)
    regions.extend([turn_box(border, border['paths'][0], convex, 'rounded_convex_turn'),
                    turn_box(border, border['paths'][0], concave, 'rounded_concave_turn')])
    shared, = set(cycle)&set(border['paths'][1]['nodes'])
    point = nodes[shared]['position']
    regions.append(box('shared_branch_junction', point[0]-width, point[0]+width, point[1]-width, point[1]+width))
    groove_corners = [i for i,index in enumerate(groove['paths'][0]['nodes']) if groove['nodes'][index]['radius'] > 0]
    if groove_corners:
        regions.append(turn_box(groove, groove['paths'][0], groove_corners[0], 'groove_turn'))
    else:
        a,b = [groove['nodes'][index]['position'] for index in groove['paths'][0]['nodes']]
        assert a[1] == b[1]
        center = [(a[i]+b[i])/2 for i in range(2)]
        half = abs(b[0]-a[0])*.25
        width = max(groove['section']['width'], *(station_value(node,groove['section'],'width') for node in groove['nodes']))*1.2
        regions.append(box('straight_groove_floor_and_walls', center[0]-half, center[0]+half, center[1]-width, center[1]+width))
    return regions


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
            assert reference or caps['adapter']
            client.call(dict(command='describe_operation', operation='surface_profile_paths'))
            request = dict(command='apply', request_id='build-'+stage, expected_revision=0,
                           commands=[dict(command='define_program', program=prefix(program, stage))])
            preview = client.call(dict(request, command='prepare'))
            assert not client.call(dict(command='get_mesh'))['mesh']['faces']
            client.call(dict(command='commit', token=preview['token']))
            mesh = client.call(dict(command='get_mesh'))['mesh']
            meshes[stage] = mesh
            reports[stage] = inspect_mesh(mesh, stage in ('shell', 'smooth'))
            reports[stage]['attributes'] = attributes(mesh)
            assert client.call(dict(command='intersections'))['intersections'] == []
            reports[stage]['intersections'] = dict(executor='CPU represented-triangle spatial query', count=0)
            if stage == 'base':
                reports[stage]['curvature_before_details'] = check_curvature(mesh, program['parameters']['curvature']['value'])
            if stage in ('border', 'cage'):
                before = meshes['base' if stage == 'border' else 'border']
                reports[stage]['outside'] = outside_exact(before, mesh, program, (stage,))
                reports[stage]['authored_path'] = path_witnesses(client, meshes['base'], mesh, program, stage)
            if stage == 'cage':
                assert len(mesh['faces']) <= 1024
            if stage == 'shell':
                cage = meshes['cage']
                assert len(mesh['vertices']) == 2*len(cage['vertices'])
                assert len(mesh['faces']) == 2*len(cage['faces'])+reports['cage']['boundary_edges']
                volume = signed_volume(mesh)
                source = meshes['base']
                area = sum(sum(source['vertices'][str(a)][0]*source['vertices'][str(b)][1]
                               -source['vertices'][str(b)][0]*source['vertices'][str(a)][1]
                               for a,b in zip(face['vertices'], face['vertices'][1:]+face['vertices'][:1]))/2
                           for face in source['faces'].values())
                expected = area*program['parameters']['thickness']['value']
                assert abs(volume-expected) < 2e-4
                reports[stage]['signed_volume'] = dict(expected=expected, measured=volume)
            if stage == 'smooth':
                inspect_subdivision(meshes['shell'], mesh)
                assert canonical_mesh(mesh) == canonical_mesh(meshes['derived_baseline'])
            save(folder/'mesh.json', mesh)
            destination = folder/'model.glb'
            client.call(dict(command='export_glb', path=str(destination)))
            client.call(dict(command='view', path=str(folder/'viewer.html')))
            exports[stage] = destination.read_bytes()
            if stage == 'smooth':
                assert exports[stage] == exports['derived_baseline']
            if stage == 'cage':
                reports[stage]['recovery'], derived, recovered_exports = recovery(client, folder, mesh, meshes['base'], program)
                meshes.update({'derived_'+key:value for key,value in derived.items()})
                exports.update({'derived_'+key:value for key,value in recovered_exports.items()})
            print(f'{output.name}: {stage} verified', flush=True)
        finally:
            client.close()
    meshes['finite_quality'], exports['finite_quality'], reports['finite_quality'] = quality(
        binary, output/'quality', reference, program, meshes['cage'])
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
        parser.error('--out must be fresh under artifacts/local')
    output = fresh_output(args.out)
    example = ROOT/'docs/examples/authored-surface-paths.jsonl'
    shared = ['authored_path_oracles.py', 'check.py', 'verify_surface_profiles.py',
              'verify_surface_profile_quality.py', 'profile_transition_metrics.py',
              'curved_profile_metrics.py', 'verify_quad_bevel_routes.py',
              'verify_connected_bevels.py', 'verify_extended_profiles.py',
              'verify_modeling_composition.py', 'verify_quad_profile_graph.py',
              'verify_curved_modeling.py']
    inputs = [args.binary.resolve(), example, Path(__file__).resolve()]+[ROOT/'scripts'/name for name in shared]
    hashes = {str(path):hashlib.sha256(path.read_bytes()).hexdigest() for path in inputs}
    (output/'program.jsonl').write_bytes(example.read_bytes())
    (output/'executed-driver.py').write_bytes(Path(__file__).read_bytes())
    sources = output/'driver-sources'
    sources.mkdir()
    for path in inputs:
        if path.suffix == '.py':
            (sources/path.name).write_bytes(path.read_bytes())
    program = load_program(example)
    modes = ['reference', 'gpu'] if args.mode == 'both' else [args.mode]
    results = {mode:run(args.binary.resolve(), output/mode, mode == 'reference', program) for mode in modes}
    if args.mode == 'both':
        assert results['reference'][:2] == results['gpu'][:2]
    assert hashes == {str(path):hashlib.sha256(path.read_bytes()).hexdigest() for path in inputs}
    save(output/'summary.json', dict(status='passed', exact_mesh_and_glb_agreement=args.mode == 'both',
         input_sha256=hashes, reports={mode:result[2] for mode,result in results.items()}))
    print(output/'summary.json')


if __name__ == '__main__':
    main()
