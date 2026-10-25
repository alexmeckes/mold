#!/usr/bin/env python3
"""Bounded authored-path finishing acceptance, using immutable CLI inputs.

Run only into a fresh artifacts/local directory. Actual GPU failure never falls
back. Legacy acceptance scripts and retained evidence are never rewritten.
"""
import argparse
import copy
import hashlib
import json
import math
from pathlib import Path

from check import ROOT, Client, fresh_output, save
from authored_path_oracles import (fillet_samples, inspect_quad_mesh, match_positions,
                                  source_sampler, station_value)
from authored_path_finishing_oracles import (chart_witnesses, control_change,
    ending_chart_witnesses, independent_ending_target, glb_matches_mesh, independent_junction_target, independent_polyline_target, paired_quality, shared_boundary_outlet)
from verify_authored_surface_paths import (attributes, full_with_parameters,
    quality_regions, resolved_params, source_bounds)
from verify_connected_bevels import canonical_mesh, refs
from verify_extended_profiles import signed_volume
from verify_modeling_composition import load_program
from verify_quad_bevel_routes import inspect_subdivision
from verify_quad_profile_graph import prefix
from verify_surface_profile_quality import metrics_with_means
from verify_surface_profiles import boundary_vertices, check_curvature, native_payload


OPERATION = 'surface_profile_paths_finished'
CHANGED = dict(interior_pole_x=.25, interior_guide_x=-.125,
               junction_radius=.875, junction_support=.625,
               junction_pole_x=.03125, ending_length=1.40625, ending_tip=.9375,
               ending_depth=.625)


def base_view(program):
    result = copy.deepcopy(program)
    for step in result['steps']:
        operation = step.get('action',{}).get('operation',{})
        if operation.get('kind') == OPERATION:
            operation['kind'] = 'surface_profile_paths'
            operation['params'] = operation['params']['base']
    return result


def changed_program(program, values=CHANGED):
    result = copy.deepcopy(program)
    for key,value in values.items():
        result['parameters'][key]['value'] = value
    return result


def outlet_intervals(program,stages):
    result = []
    for stage in stages:
        params = resolved_params(program,stage)
        if 'base' not in params:
            continue
        for outlet in params['outlets']:
            base = params['base']
            node = base['nodes'][outlet['node']]
            # This acceptance fixture has an X-directed boundary outlet. General
            # oblique outlet geometry is covered separately by model tests.
            q = node['position'][:2]
            half = station_value(node,base['section'],'width')+base['section']['shoulder_collar']
            result.append(dict(x=q[0],y_min=q[1]-half,y_max=q[1]+half))
    return result


def outside_preservation(source,mesh,program,stages,preserve_ids=True,require_retained=True):
    """Exact original fields, except strictly inside the declared source mouth."""
    mouths = outlet_intervals(program,stages)
    def inside_mouth(point):
        return any(point[0] == m['x'] and m['y_min'] < point[1] < m['y_max'] for m in mouths)
    result_faces = {tuple(tuple(mesh['vertices'][str(v)]) for v in face['vertices']):(key,face)
                    for key,face in mesh['faces'].items()}
    retained,edge_pairs = [],set()
    for key,face in source['faces'].items():
        positions = [source['vertices'][str(v)] for v in face['vertices']]
        def contained(stage):
            lower,upper = source_bounds(program,stage)
            return all(all(lower[i] <= point[i] <= upper[i] for i in range(2)) for point in positions)
        if any(contained(stage) for stage in stages):
            continue
        if preserve_ids:
            result_key,result_face = key,mesh['faces'][key]
            assert result_face == face
            assert all(mesh['vertices'][str(v)] == source['vertices'][str(v)] for v in face['vertices'])
        else:
            result_key,result_face = result_faces[tuple(map(tuple,positions))]
            assert {k:v for k,v in result_face.items() if k != 'vertices'} == {k:v for k,v in face.items() if k != 'vertices'}
        for channel in ('uv1','colors'):
            before = source.get('game_attributes',{}).get(channel,{})
            if key in before:
                assert mesh['game_attributes'][channel][result_key] == before[key]
        ids = list(map(str,face['vertices']))
        edge_pairs.update(tuple(sorted(pair)) for pair in zip(ids,ids[1:]+ids[:1]))
        retained.append(key)
    assert retained or not require_retained
    exact_edges = 0
    if preserve_ids:
        for key,edge in source['edges'].items():
            if tuple(sorted(map(str,edge['vertices']))) in edge_pairs:
                assert mesh['edges'][key] == edge
                exact_edges += 1
    all_positions = set(map(tuple,mesh['vertices'].values()))
    perimeter,excluded = 0,[]
    for key in boundary_vertices(source):
        point = source['vertices'][key]
        if inside_mouth(point):
            excluded.append(point)
            continue
        assert (mesh['vertices'][key] == point if preserve_ids else tuple(point) in all_positions)
        perimeter += 1
    return dict(exact_outside_faces=len(retained),exact_outside_edges=exact_edges,
                exact_original_perimeter_vertices=perimeter,declared_mouth_intervals=mouths,
                original_rim_vertices_strictly_inside_mouth_excluded=excluded,
                same_revision_ids_checked=preserve_ids)


def feature_witnesses(client, source, mesh, program, stage, preserve_source_ids=True):
    """Check unchanged circular turns and incoming dimensions independently.

    Finishing witnesses are added to this report through geometric control audits;
    role labels by themselves never establish a geometric expectation.
    """
    finished = resolved_params(program,stage)
    params = finished['base']
    assert params['direction'] == [0,0,1], 'acceptance source witnesses require the fixture Z chart'
    lift = source_sampler(source,source_bounds(program,stage))
    points, circles = [],[]
    for path in params['paths']:
        for j,index in enumerate(path['nodes']):
            node = params['nodes'][index]
            if node['radius']:
                sequence = path['nodes']
                circle = fillet_samples(params['nodes'][sequence[j-1]]['position'],node['position'],
                    params['nodes'][sequence[(j+1)%len(sequence)]]['position'],node['radius'],params['turn_segments'])
                points.extend(lift(q,station_value(node,params['section'],'depth')) for q in circle['samples'])
                circles.append(circle)
    report = dict(circular_turns=circles)
    report['endings'] = []
    for ending in finished['endings']:
        center_samples,tip_samples,ending_report = ending_chart_witnesses(params,ending)
        ending_report['falloff_center_stations'] = chart_witnesses(mesh,center_samples,lift)
        ending_report['tip_offset_half_ellipse'] = chart_witnesses(mesh,tip_samples,lift)
        report['endings'].append(ending_report)
    if points:
        actual = [mesh['vertices'][key] for key in refs(client,stage+'.vertices.turns')]
        report['unchanged_tangent_circle_samples'] = match_positions(actual,points,exact=True)
    if finished['junction']:
        blend = finished['junction']
        section = params['section']
        cycle,branch = params['paths']
        shared, = set(cycle['nodes'])&set(branch['nodes'])
        node = params['nodes'][shared]
        q = node['position'][:2]
        assert q == [-3.5,0], 'independent junction oracle is fixture-specific'
        radius = blend['radius']
        extent = station_value(node,section,'width')+section['shoulder_collar']+radius
        support = []
        for direction in ([-1,0],):
            for row,distance in enumerate((extent+blend['support_spacing'],extent+2*blend['support_spacing'])):
                point = [q[i]+direction[i]*distance for i in range(2)]
                amount = (section['depth']+(params['nodes'][6]['depth']-section['depth'])*distance/(q[0]-params['nodes'][6]['position'][0])
                          if direction[0] == -1 and row == 1 else section['depth'])
                support.append((point,amount))
        selected = refs(client,stage+'.vertices.junction_support')
        poles = refs(client,stage+'.vertices.junction_poles')
        target_pole = lift([q[i]+blend['pole_offset'][i] for i in range(2)],section['depth'])
        bands = [(section['floor_width']-section['floor_collar'],section['depth']),
                 (section['floor_width'],section['depth']),(section['width'],0),
                 (section['width']+section['shoulder_collar'],0)]
        bands += [(section['floor_width']+k['offset'],k['depth']) for k in section['wall_profile']]
        arcs = []
        for width,amount in bands:
            for sign in (-1,1):
                center = [q[0]-width-radius,q[1]+sign*(width+radius)]
                for j in range(blend['segments']+1):
                    angle = (-math.pi/2*j/blend['segments'] if sign == 1
                             else math.pi/2*(1-j/blend['segments']))
                    arcs.append(([center[0]+radius*math.cos(angle),center[1]+radius*math.sin(angle)],amount))
        distance = extent+2*blend['support_spacing']
        leaf = params['nodes'][6]
        fraction = distance/(q[0]-leaf['position'][0])
        incoming = {key:station_value(node,section,key)+(station_value(leaf,section,key)-station_value(node,section,key))*fraction
                    for key in ('width','floor_width','depth')}
        center = [q[0]-distance,q[1]]
        dimensions = [(center,incoming['depth'])]
        rings = [(incoming['floor_width']-section['floor_collar'],incoming['depth']),
                 (incoming['floor_width'],incoming['depth']),(incoming['width'],0),
                 (incoming['width']+section['shoulder_collar'],0)]
        rings += [(incoming['floor_width']+k['offset']/(section['width']-section['floor_width'])*(incoming['width']-incoming['floor_width']),
                   incoming['depth']*k['depth']/section['depth']) for k in section['wall_profile']]
        for offset,amount in rings:
            dimensions += [([center[0],center[1]+sign*offset],amount) for sign in (-1,1)]
        report['junction'] = dict(authored_radius=radius,support_spacing=blend['support_spacing'],
            preserved_incoming_variable_section=chart_witnesses(mesh,dimensions,lift),
            exact_two_branch_support_rows=match_positions([mesh['vertices'][key] for key in selected],
                [lift(point,amount) for point,amount in support],exact=True),
            physical_tangent_circle_samples=chart_witnesses(mesh,arcs,lift),
            authored_pole=match_positions([mesh['vertices'][key] for key in poles],[target_pole],exact=True))
    if finished['interior']:
        fill = finished['interior']
        selected = refs(client,stage+'.vertices.interior_stations')
        outer = []
        for i in range(len(selected)):
            key, = refs(client,stage+f'.vertices.interior_station_{i}')
            outer.append(mesh['vertices'][key][:2])
        pole = fill['pole'][:2]
        controls = {guide['boundary_station']:guide['control'][:2] for guide in fill['guides']}
        expected = []
        for row in range(1,fill['rows']+1):
            t = row/(2*(fill['rows']+1))
            ring = []
            for i,point in enumerate(outer):
                control = controls.get(i,[(point[k]+pole[k])/2 for k in range(2)])
                ring.append([(1-t)**2*point[k]+2*t*(1-t)*control[k]+t*t*pole[k] for k in range(2)])
            for i,point in enumerate(ring):
                expected += [lift(point,0),lift([(point[k]+ring[(i+1)%len(ring)][k])/2 for k in range(2)],0)]
        rows = refs(client,stage+'.vertices.interior_rows')
        poles = refs(client,stage+'.vertices.interior_poles')
        report['structured_interior'] = dict(rows=fill['rows'],boundary_stations=len(outer),
            guide_station_indices=list(controls),
            quadratic_guide_samples=match_positions([mesh['vertices'][key] for key in rows],expected,exact=True),
            authored_pole=match_positions([mesh['vertices'][key] for key in poles],[lift(pole,0)],exact=True),
            pole_valence=[sum(int(key) in edge['vertices'] for edge in mesh['edges'].values()) for key in poles],
            limitation='guided radial rows retain one high-valence terminal pole')
    if finished['outlets']:
        outlet, = finished['outlets']
        node = params['nodes'][outlet['node']]
        q = node['position'][:2]
        section = params['section']
        width = station_value(node,section,'width')
        floor = station_value(node,section,'floor_width')
        depth = station_value(node,section,'depth')
        half = width+section['shoulder_collar']
        mouth = refs(client,stage+'.vertices.outlet_mouth')
        edges = refs(client,stage+'.edges.outlet_mouth')
        outlet_report = shared_boundary_outlet(mesh,mouth,edges)
        joins = refs(client,stage+'.vertices.outlet_joins')
        expected_joins = [[q[0],q[1]+sign*half] for sign in (-1,1)]
        outlet_report['zero_depth_joins'] = match_positions([mesh['vertices'][key] for key in joins],
            [lift(point,0) for point in expected_joins],exact=True)
        assert len(joins) == 2
        for key in joins:
            if preserve_source_ids:
                assert key in source['vertices'] and mesh['vertices'][key] == source['vertices'][key]
            else:
                assert tuple(mesh['vertices'][key]) in set(map(tuple,source['vertices'].values()))

        chart = [(q,depth)]
        bands = [(floor-section['floor_collar'],depth),(floor,depth),(width,0),(half,0)]
        bands += [(floor+k['offset']/(section['width']-section['floor_width'])*(width-floor),
                   depth*k['depth']/section['depth']) for k in section['wall_profile']]
        for offset,amount in bands:
            chart += [([q[0],q[1]+sign*offset],amount) for sign in (-1,1)]
        outlet_report['authored_complete_mouth_section'] = chart_witnesses(mesh,chart,lift)
        # This fixture has zero source Y-normal component. Every mouth vertex
        # must project to exactly the authored source-boundary interval.
        projected = []
        residuals = []
        for key in mouth:
            point = mesh['vertices'][key]
            chart_point = [q[0],point[1]]
            base,unit = lift(chart_point,0),lift(chart_point,1)
            normal = [unit[i]-base[i] for i in range(3)]
            assert abs(normal[1]) < 1e-12
            amount = sum((point[i]-base[i])*normal[i] for i in range(3))
            residuals.append(max(abs(point[i]-base[i]-amount*normal[i]) for i in range(3)))
            projected.append(point[1])
        assert max(residuals) <= 4e-6
        assert abs(min(projected)-(q[1]-half)) < 4e-6 and abs(max(projected)-(q[1]+half)) < 4e-6
        outlet_report.update(expected_chart_span=[q[1]-half,q[1]+half],
            measured_chart_span=[min(projected),max(projected)],maximum_source_boundary_projection_error=max(residuals),
            exact_original_join_ids=joins if preserve_source_ids else None,
            same_revision_source_join_ids_checked=preserve_source_ids)
        report['outlet'] = outlet_report
    if stage == 'border':
        section = params['section']
        a,b = [params['nodes'][index]['position'] for index in params['paths'][0]['nodes'][:2]]
        assert a[1] == b[1]
        center = [(a[i]+b[i])/2 for i in range(2)]
        chart = [(center,section['depth'])]
        bands = [(section['floor_width'],section['depth']), (section['width'],0),
                 (section['width']+section['shoulder_collar'],0)]
        bands += [(section['floor_width']+k['offset'],k['depth']) for k in section['wall_profile']]
        for width,depth in bands:
            chart += [([center[0],center[1]+sign*width],depth) for sign in (-1,1)]
        report['unchanged_incoming_section'] = chart_witnesses(mesh,chart,lift)
    return report


def inspect_stage(client,mesh,closed):
    result = inspect_quad_mesh(mesh,closed)
    result['attributes'] = attributes(mesh)
    assert client.call(dict(command='intersections'))['intersections'] == []
    result['intersections'] = dict(executor='CPU represented-triangle spatial query',count=0)
    return result


def export_mesh(client,folder,name,mesh):
    save(folder/(name+'.mesh.json'),mesh)
    path = folder/(name+'.glb')
    client.call(dict(command='export_glb',path=str(path)))
    data = path.read_bytes()
    save(folder/(name+'-glb-geometry-check.json'),glb_matches_mesh(data,mesh))
    return data


def build(client,program,stage,request_id='build'):
    client.call(dict(command='apply',request_id=request_id,expected_revision=0,
        commands=[dict(command='define_program',program=prefix(program,stage))]))
    return client.call(dict(command='get_mesh'))['mesh']


def capabilities(client,reference):
    result = client.call(dict(command='capabilities'))
    assert (result['backend'] == 'explicit-reference') == reference
    assert reference or result['adapter']
    return dict(backend=result['backend'],adapter=result['adapter'])


def downstream_probe(binary,output,reference,program):
    """Probe both full recipes early; keep failures in fresh disposable output."""
    output.mkdir()
    report = {}
    for label,recipe in [('baseline',program),('changed',changed_program(program))]:
        folder = output/label
        folder.mkdir()
        client = Client(binary,folder,reference,response_timeout=600)
        try:
            executor = capabilities(client,reference)
            mesh = build(client,recipe,'smooth')
            report[label] = inspect_stage(client,mesh,True)
            report[label]['executor'] = executor
            save(folder/'full-recipe.json',recipe)
        finally:
            client.close()
    save(output/'summary.json',dict(status='passed',variants=report))
    return report


def quality(binary,folder,reference,program,cage,regions,target_mesh,source,target_program):
    from profile_transition_metrics import height_at,triangles
    folder.mkdir()
    client = Client(binary,folder,reference,response_timeout=600)
    try:
        executor = capabilities(client,reference)
        recipe = prefix(program,'cage')
        step = copy.deepcopy(next(step for step in program['steps'] if step['name'] == 'subdivision'))
        step['action']['target'].update(min_count=len(cage['faces']),max_count=len(cage['faces']))
        recipe['steps'].append(step)
        mesh = build(client,recipe,'subdivision')
        report = inspect_stage(client,mesh,False)
        data = export_mesh(client,folder,'finite-subdivision',mesh)
        client.call(dict(command='view',path=str(folder/'viewer.html')))
        target_triangles = triangles(target_mesh)
        target = lambda x,y:height_at(target_triangles,x,y)
        rows = [dict(region=region,metrics=metrics_with_means(mesh,region,target)) for region in regions]
        # Independent authored target: a straight incoming rib section and the
        # original curved source inside the border, with no fitted alignment.
        base = base_view(target_program)
        section = resolved_params(base,'border')['section']
        lift = source_sampler(source,source_bounds(program,'border'))
        profile_target = independent_polyline_target(lift,[0,-4.5],[1,0],section['width'],
            section['floor_width'],section['depth'],section['wall_profile'][0]['offset'],section['wall_profile'][0]['depth'])
        profile_region = dict(name='independent_incoming_profile',x_min=-.5,x_max=.5,y_min=-5.5,y_max=-3.5,nx=17,ny=17)
        source_target = lambda x,y:lift([x,y],0)[2]
        inside_region = dict(name='independent_zero_depth_interior',x_min=-.5,x_max=.5,y_min=-1,y_max=1,nx=17,ny=17)
        target_blend_radius = resolved_params(target_program,'border')['junction']['radius']
        blend_target = independent_junction_target(lift,[-3.5,0],target_blend_radius,section['width'],section['floor_width'],
            section['depth'],section['wall_profile'][0]['offset'],section['wall_profile'][0]['depth'])
        blend_region = next(region for region in regions if region['name'] == 'shared_branch_junction')
        independent = [dict(region=profile_region,metrics=metrics_with_means(mesh,profile_region,profile_target)),
                       dict(region=inside_region,metrics=metrics_with_means(mesh,inside_region,source_target)),
                       dict(region=blend_region,metrics=metrics_with_means(mesh,blend_region,blend_target))]
        ending_params = resolved_params(target_program,'cage')
        ending_lift = source_sampler(source,source_bounds(target_program,'cage'))
        for ending in ending_params['endings']:
            target = independent_ending_target(ending_lift,ending_params['base'],ending)
            node = ending_params['base']['nodes'][ending['node']]
            previous = ending_params['base']['nodes'][1-ending['node']]
            sign = 1 if previous['position'][0] > node['position'][0] else -1
            pad = ending['tip_width']+ending_params['base']['section']['shoulder_collar']
            low = node['position'][0]-sign*(ending['length']+.1875)
            high = node['position'][0]+sign*ending['length']*.875
            region = dict(name='independent_'+ending['style']+'_ending',x_min=min(low,high),x_max=max(low,high),
                y_min=node['position'][1]-pad,y_max=node['position'][1]+pad,nx=17,ny=17)
            independent.append(dict(region=region,metrics=metrics_with_means(mesh,region,target)))
        report.update(executor=executor,regions=rows,independent_authored_targets=independent,
            independent_target_definitions=dict(
                incoming_profile='original straight section, original represented source normal lift',
                interior='original represented source at zero profile depth',
                endings='frozen baseline section fade and nested half-ellipse profile contours; independent of represented cage',
                junction=dict(kind='analytic local constant-section T with equal quarter-circle contour radii',
                    radius=target_blend_radius,section=section,center=[-3.5,0],
                    limitation='local ideal section; excludes the incoming branch longitudinal width/depth gradient')),
            target='same baseline legacy represented cage on frozen physical XY grids; no alignment or sample removal',
            subdivision='one actual finite Catmull-Clark pass on the open authoring cage',
            limitation='finite heights and equal four-point normal stencils; no continuous extrema, tangent continuity, limit-surface or generic improvement claim')
        save(folder/'report.json',report)
        return mesh,data,report
    finally:
        client.close()


def recover(client,folder,program,baseline,source):
    """Full native payload recovery, then cage reopen and full recipe derivation."""
    original = folder/'authoring.native.json'
    client.call(dict(command='save',path=str(original)))
    changed = changed_program(program)
    request = dict(command='apply',request_id='change-finishing-controls',expected_revision=1,
                   commands=[dict(command='set_parameters',values=CHANGED)])
    prepared = client.call(dict(request,command='prepare'))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='discard',token=prepared['token']))
    client.call(request)
    assert client.call(request)['receipt']['replayed']
    result = client.call(dict(command='get_mesh'))['mesh']
    report = dict(change=control_change(baseline,result),changed=inspect_stage(client,result,False))
    report['changed']['border'] = feature_witnesses(client,source,result,changed,'border',preserve_source_ids=False)
    report['changed']['cage'] = feature_witnesses(client,source,result,changed,'cage',preserve_source_ids=False)
    report['changed']['preservation'] = outside_preservation(source,result,changed,('border','cage'),preserve_ids=False,require_retained=False)
    changed_export = export_mesh(client,folder,'changed-authoring',result)
    modified = folder/'changed-authoring.native.json'
    client.call(dict(command='save',path=str(modified)))
    invalid = prefix(changed,'cage')
    params = next(s for s in invalid['steps'] if s['name'] == 'border')['action']['operation']['params']
    params['base']['nodes'][3]['radius'] = 100
    failure = client.call(dict(command='apply',request_id='reject-finishing-invalid-base',expected_revision=2,
        commands=[dict(command='replace_program',program=invalid)]),ok=False)
    assert failure['revision'] == 2 and failure['diagnostic']['step'] == 'border'
    after = folder/'after-rejection.native.json'
    client.call(dict(command='save',path=str(after)))
    a,allocator_a = native_payload(modified)
    b,allocator_b = native_payload(after)
    assert a == b and allocator_b >= allocator_a
    invalid_control = prefix(changed,'cage')
    finishing = next(s for s in invalid_control['steps'] if s['name'] == 'cage')['action']['operation']['params']
    finishing['endings'][0]['tip_width'] = -1
    control_failure = client.call(dict(command='apply',request_id='reject-negative-ending-tip',expected_revision=2,
        commands=[dict(command='replace_program',program=invalid_control)]),ok=False)
    assert control_failure['revision'] == 2 and control_failure['diagnostic']['step'] == 'cage'
    control_after = folder/'after-control-rejection.native.json'
    client.call(dict(command='save',path=str(control_after)))
    c,allocator_c = native_payload(control_after)
    assert a == c and allocator_c >= allocator_b
    client.call(dict(command='undo',expected_revision=2))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='redo',expected_revision=3))
    assert client.call(dict(command='get_mesh'))['mesh'] == result
    derived,exported = {},{}
    for label,path,cage,recipe in [('baseline',original,baseline,program),('changed',modified,result,changed)]:
        save(folder/(label+'-full-recipe.json'),recipe)
        revision = client.call(dict(command='inspect'))['revision']
        client.call(dict(command='load',path=str(path),expected_revision=revision))
        assert canonical_mesh(client.call(dict(command='get_mesh'))['mesh']) == canonical_mesh(cage)
        restored = client.call(dict(command='inspect'))
        assert restored['program']['parameters'] == recipe['parameters']
        client.call(dict(command='apply',request_id='derive-'+label,expected_revision=restored['revision'],
            commands=[dict(command='replace_program',program=full_with_parameters(program,restored['program']['parameters']))]))
        derived[label] = client.call(dict(command='get_mesh'))['mesh']
        report['derived_'+label] = inspect_stage(client,derived[label],True)
        exported[label] = export_mesh(client,folder,label+'-derived',derived[label])
    report.update(preview_discard=True,replay=True,undo_redo=True,
        rejection_full_payload_except_allocator=True,rejection=failure['diagnostic'],
        new_finishing_rejection=control_failure['diagnostic'],new_finishing_rejection_full_payload_except_allocator=True,
        cage_plus_full_recipe_reopened_and_derived=True,
        native_bytes={p.name:p.stat().st_size for p in (original,modified)})
    return result,derived,exported,report,changed_export


def control_probes(binary,output,reference,program,baseline,source):
    """Change one control family at a time on the same source and inspect geometry."""
    groups = {key:[key] for key in CHANGED}
    report,meshes,exports = {},{},{}
    output.mkdir()
    for label,names in groups.items():
        folder = output/label
        folder.mkdir()
        client = Client(binary,folder,reference,response_timeout=600)
        try:
            capabilities(client,reference)
            recipe = changed_program(program,{key:CHANGED[key] for key in names})
            mesh = build(client,recipe,'cage')
            report[label] = dict(control_change=control_change(baseline,mesh),mesh=inspect_stage(client,mesh,False),
                border=feature_witnesses(client,source,mesh,recipe,'border',preserve_source_ids=False),
                endings=feature_witnesses(client,source,mesh,recipe,'cage',preserve_source_ids=False))
            save(folder/'recipe.json',recipe)
            meshes[label] = mesh
            exports[label] = export_mesh(client,folder,'model',mesh)
        finally:
            client.close()
    save(output/'report.json',report)
    return report,meshes,exports


def run(binary,output,reference,program,legacy):
    output.mkdir()
    meshes,exports,reports = {},{},{}
    stages = ['base','border','cage','shell','smooth']
    for stage in stages:
        folder = output/stage
        folder.mkdir()
        client = Client(binary,folder,reference,response_timeout=600)
        try:
            executor = capabilities(client,reference)
            if stage == 'base':
                description = client.call(dict(command='describe_operation',operation=OPERATION))
                assert description['operation'] == OPERATION
            mesh = build(client,program,stage)
            meshes[stage] = mesh
            reports[stage] = inspect_stage(client,mesh,stage in ('shell','smooth'))
            if stage == 'base':
                reports[stage]['curvature'] = check_curvature(mesh,program['parameters']['curvature']['value'])
                assert sorted(set(point[1] for point in mesh['vertices'].values())) == list(range(-8,17))
                assert all(sum(point[1] == y for point in mesh['vertices'].values()) == 17 for y in range(-8,17))
                reports[stage]['authored_source_rows'] = dict(exact_integer_y_rows=25,vertices_per_row=17,
                    method='count-checked row transforms before curvature; no outlet weld tolerance change')
            if stage in ('border','cage'):
                before = meshes['base' if stage == 'border' else 'border']
                reports[stage]['preservation'] = outside_preservation(before,mesh,program,(stage,))
                reports[stage]['features'] = feature_witnesses(client,meshes['base'],mesh,program,stage)
            if stage == 'shell':
                assert len(mesh['faces']) == 2*len(meshes['cage']['faces'])+reports['cage']['boundary_edges']
                cage = meshes['cage']
                projected_area = sum(sum(cage['vertices'][str(a)][0]*cage['vertices'][str(b)][1]
                    -cage['vertices'][str(b)][0]*cage['vertices'][str(a)][1]
                    for a,b in zip(face['vertices'],face['vertices'][1:]+face['vertices'][:1]))/2
                    for face in cage['faces'].values())
                expected = projected_area*program['parameters']['thickness']['value']
                measured = signed_volume(mesh)
                assert abs(expected-measured) < 2e-4,(expected,measured)
                reports[stage]['signed_volume'] = dict(expected=expected,measured=measured)
            if stage == 'smooth':
                inspect_subdivision(meshes['shell'],mesh)
                assert canonical_mesh(mesh) == canonical_mesh(meshes['derived_baseline'])
            exports[stage] = export_mesh(client,folder,'model',mesh)
            if stage == 'smooth':
                assert exports[stage] == exports['derived_baseline']
            client.call(dict(command='view',path=str(folder/'viewer.html')))
            if stage == 'cage':
                assert len(mesh['faces']) <= 1024
                changed,derived,exported,recovery,changed_export = recover(client,folder,program,mesh,meshes['base'])
                reports[stage]['recovery'] = recovery
                meshes['changed_cage'] = changed
                exports['changed_cage'] = changed_export
                meshes.update({'derived_'+key:value for key,value in derived.items()})
                exports.update({'derived_'+key:value for key,value in exported.items()})
            print(f'{output.name}: {stage} verified',flush=True)
        finally:
            client.close()
    reports['controls'],control_meshes,control_exports = control_probes(binary,output/'controls',reference,program,meshes['cage'],meshes['base'])
    meshes.update({'control_'+key:value for key,value in control_meshes.items()})
    exports.update({'control_'+key:value for key,value in control_exports.items()})
    legacy_folder = output/'legacy-cage'
    legacy_folder.mkdir()
    client = Client(binary,legacy_folder,reference,response_timeout=600)
    try:
        capabilities(client,reference)
        meshes['legacy_cage'] = build(client,legacy,'cage')
        reports['legacy_cage'] = inspect_stage(client,meshes['legacy_cage'],False)
        assert [len(meshes['legacy_cage'][key]) for key in ('vertices','edges','faces')] == [719,1396,678]
        exports['legacy_cage'] = export_mesh(client,legacy_folder,'model',meshes['legacy_cage'])
    finally:
        client.close()
    regions = quality_regions(legacy) # Frozen before either mesh is evaluated.
    for label,recipe,cage in [('before',legacy,meshes['legacy_cage']),('after',program,meshes['cage']),
                             ('changed',changed_program(program),meshes['changed_cage'])]:
        key = 'quality_'+label
        meshes[key],exports[key],reports[key] = quality(binary,output/key,reference,recipe,cage,regions,meshes['legacy_cage'],meshes['base'],program)
    reports['quality_comparison'] = paired_quality(reports['quality_before'],reports['quality_after'])
    reports['changed_quality_comparison'] = paired_quality(reports['quality_before'],reports['quality_changed'])
    for label in ('after','changed'):
        reports['independent_quality_'+label+'_comparison'] = paired_quality(
            dict(regions=reports['quality_before']['independent_authored_targets']),
            dict(regions=reports['quality_'+label]['independent_authored_targets']))
    report = dict(status='passed',executor=executor,stages=reports)
    save(output/'report.json',report)
    return meshes,exports,report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    parser.add_argument('--probe',action='store_true',help='only baseline+changed full downstream builds')
    args = parser.parse_args()
    if not args.out.resolve().is_relative_to(ROOT/'artifacts/local'):
        parser.error('--out must be a new directory under artifacts/local')
    output = fresh_output(args.out)
    example = ROOT/'docs/examples/authored-path-finishing.jsonl'
    legacy_path = ROOT/'docs/examples/authored-surface-paths.jsonl'
    sources = [p for p in (ROOT/'scripts').glob('*.py') if p.name.startswith(('authored_path','verify_','profile_transition','curved_profile'))]
    sources.append(ROOT/'scripts/check.py')
    inputs = [args.binary.resolve(),example,legacy_path,*sources]
    hashes = {str(path):hashlib.sha256(path.read_bytes()).hexdigest() for path in inputs}
    (output/'program.jsonl').write_bytes(example.read_bytes())
    source_folder = output/'driver-sources'
    source_folder.mkdir()
    for path in sources:
        (source_folder/path.name).write_bytes(path.read_bytes())
    program,legacy = load_program(example),load_program(legacy_path)
    modes = ['reference','gpu'] if args.mode == 'both' else [args.mode]
    if args.probe:
        reports = {mode:downstream_probe(args.binary.resolve(),output/mode,mode=='reference',program) for mode in modes}
        save(output/'summary.json',dict(status='passed',probe_only=True,input_sha256=hashes,reports=reports))
    else:
        results = {mode:run(args.binary.resolve(),output/mode,mode=='reference',program,legacy) for mode in modes}
        if args.mode == 'both':
            assert results['reference'][:2] == results['gpu'][:2], 'complete published meshes or GLB bytes differ'
            compared = {}
            meshes,exports,_ = results['reference']
            assert meshes.keys() == exports.keys()
            for name,mesh in meshes.items():
                encoded = json.dumps(mesh,sort_keys=True,separators=(',',':')).encode()
                compared[name] = dict(vertices=len(mesh['vertices']),edges=len(mesh['edges']),faces=len(mesh['faces']),
                    exact_complete_mesh=True,exact_glb_bytes=True,
                    complete_mesh_canonical_json_sha256=hashlib.sha256(encoded).hexdigest(),
                    glb_sha256=hashlib.sha256(exports[name]).hexdigest())
            save(output/'comparison.json',dict(status='passed',pairs=compared,
                reference_executor=results['reference'][2]['executor'],gpu_executor=results['gpu'][2]['executor']))
        assert hashes == {str(path):hashlib.sha256(path.read_bytes()).hexdigest() for path in inputs}, 'inputs changed during acceptance'
        save(output/'summary.json',dict(status='passed',exact_complete_mesh_and_glb_agreement=args.mode=='both',
            input_sha256=hashes,reports={mode:value[2] for mode,value in results.items()}))
    print(output/'summary.json')


if __name__ == '__main__':
    main()
