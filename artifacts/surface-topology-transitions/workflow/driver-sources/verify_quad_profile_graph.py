#!/usr/bin/env python3
"""Independent bounded profile-graph acceptance on explicit CPU and actual GPU.

Writes only fresh output. Exact executor agreement is separate from topology,
profile cross-section and locality checks; no analytic surface/performance claim.
"""
import argparse
import copy
import hashlib
import json
from pathlib import Path

from check import ROOT, Client, fresh_output, save
from verify_connected_bevels import canonical_mesh, refs
from verify_curved_modeling import connectivity
from verify_quad_bevel_routes import inspect_mesh, inspect_shell, inspect_subdivision


def prefix(program, name):
    value = copy.deepcopy(program)
    index = next(i for i, step in enumerate(value['steps']) if step['name'] == name)
    value['steps'] = value['steps'][:index+1]
    return value


def locality(source, result):
    """Audit every original face outside the explicitly authored replacement patches."""
    retained, retained_edges = [], set()
    for key, face in source['faces'].items():
        positions = [source['vertices'][str(v)] for v in face['vertices']]
        selected_patch = any(all(-3.001 <= p[0] <= 1.001 and
                            center-2.001 <= p[1] <= center+2.001 for p in positions)
                             for center in (-2,2))
        selected_patch = selected_patch or all(.999 <= p[0] <= 4.001 and -2.001 <= p[1] <= 2.001 for p in positions)
        outside = not selected_patch
        if outside:
            assert key in result['faces'], ('outside face retired', key)
            assert result['faces'][key] == face
            assert all(result['vertices'][str(v)] == source['vertices'][str(v)] for v in face['vertices'])
            for channel in ('uv1', 'colors'):
                values = source.get('game_attributes', {}).get(channel, {})
                if key in values:
                    assert result['game_attributes'][channel][key] == values[key]
            pairs = {tuple(sorted((str(a),str(b)))) for a,b in
                     zip(face['vertices'],face['vertices'][1:]+face['vertices'][:1])}
            for edge_id, edge in source['edges'].items():
                if tuple(sorted(map(str,edge['vertices']))) in pairs:
                    assert result['edges'][edge_id] == edge
                    retained_edges.add(edge_id)
            retained.append(key)
    assert retained, 'expected at least one exact retained source face'
    return dict(exact_retained_source_faces=len(retained),
                exact_retained_source_edges=len(retained_edges))


def profile_geometry(mesh, center_y, depth, degree, floor_width, center_x=-1):
    """Classify actual quads by independent coordinates, not claimed output roles."""
    groups = dict(floor=[], wall=[], shoulder=[])
    for key, face in mesh['faces'].items():
        points = [mesh['vertices'][str(v)] for v in face['vertices']]
        if not all(center_x-2.001 <= p[0] <= center_x+2.001 and center_y-2.001 <= p[1] <= center_y+2.001 for p in points):
            continue
        zs = [p[2] for p in points]
        if all(abs(z-depth)<1e-6 for z in zs):
            groups['floor'].append(key)
        elif all(abs(z)<1e-6 for z in zs):
            groups['shoulder'].append(key)
        else:
            assert min(zs) >= min(0,depth)-1e-6 and max(zs) <= max(0,depth)+1e-6
            assert max(zs)-min(zs)>1e-6
            groups['wall'].append(key)
    assert all(groups.values()), {k:len(v) for k,v in groups.items()}
    # A shared floor is one connected patch; independent overlaid branch strips
    # would leave multiple components or duplicate internal faces.
    owners = {}
    for key in groups['floor']:
        vertices = list(map(str,mesh['faces'][key]['vertices']))
        for a,b in zip(vertices,vertices[1:]+vertices[:1]):
            owners.setdefault(tuple(sorted((a,b))),[]).append(key)
    graph = {key:set() for key in groups['floor']}
    for uses in owners.values():
        assert len(uses) <= 2
        for key in uses:
            graph[key].update(set(uses)-{key})
    seen, pending = set(), [groups['floor'][0]]
    while pending:
        key=pending.pop()
        if key not in seen:
            seen.add(key)
            pending.extend(graph[key]-seen)
    assert len(seen) == len(groups['floor'])
    floor_area = 0.
    for key in groups['floor']:
        points = [mesh['vertices'][str(v)] for v in mesh['faces'][key]['vertices']]
        floor_area += abs(sum(a[0]*b[1]-a[1]*b[0] for a,b in zip(points,points[1:]+points[:1])))/2
        turns = []
        for i in range(4):
            a,b,c = points[i],points[(i+1)%4],points[(i+2)%4]
            turns.append((b[0]-a[0])*(c[1]-b[1])-(b[1]-a[1])*(c[0]-b[0]))
        assert min(turns) >= -1e-9, ('closed floor quad is concave',key,turns)

    # Unit arms with square caps: union of degree strips plus the central square.
    expected_area = degree*2*floor_width + 4*floor_width**2
    assert abs(floor_area-expected_area)<2e-6, (floor_area,expected_area)
    return dict(convex_floor_quads=True,floor_area=floor_area,expected_floor_area=expected_area,independent_coordinate_face_counts={k:len(v) for k,v in groups.items()},
                shared_floor_components=1,represented_depth=depth)


def mouth_geometry(source, mesh, client, depth, support):
    owners = {}
    for face in mesh['faces'].values():
        ids=list(map(str,face['vertices']))
        for a,b in zip(ids,ids[1:]+ids[:1]):
            owners[tuple(sorted((a,b)))] = owners.get(tuple(sorted((a,b))),0)+1
    boundary = {v for edge,n in owners.items() if n==1 for v in edge}
    represented = [mesh['vertices'][v] for v in boundary if abs(mesh['vertices'][v][0]-4)<1e-6]
    stations = [depth*(1-t) for t in [0.]+support+[1.]]
    for station in stations:
        assert any(abs(p[2]-station)<1e-6 for p in represented)
    for key,position in source['vertices'].items():
        if (abs(position[0])==4 or abs(position[1])==5) and not (position[0]==4 and position[1]==0):
            assert mesh['vertices'][key] == position
    source_owners = {}
    for face in source['faces'].values():
        ids=list(map(str,face['vertices']))
        for a,b in zip(ids,ids[1:]+ids[:1]):
            edge=tuple(sorted((a,b)))
            source_owners[edge]=source_owners.get(edge,0)+1
    retained_boundary_edges=0
    for key,edge in source['edges'].items():
        ids=list(map(str,edge['vertices']))
        if source_owners[tuple(sorted(ids))] != 1:
            continue
        if any(source['vertices'][v] == [4.,0.,0.] for v in ids):
            continue
        assert mesh['edges'][key] == edge
        retained_boundary_edges += 1
    mouths=refs(client,'network.mouths')
    caps=refs(client,'network.caps')
    assert mouths and caps
    return dict(actual_outer_boundary=True,authored_wall_station_depths=stations,
                nonmouth_boundary_positions_exact=True,exact_nonmouth_boundary_edges=retained_boundary_edges,mouth_faces=len(mouths),closed_cap_faces=len(caps))


def recovery(client, out, program, baseline):
    """Program regeneration, transactional rejection, history and native continuation."""
    values = {k:v['value'] for k,v in program['parameters'].items()}
    assert values
    name = next(iter(values))
    parameter = program['parameters'][name]
    changed_value = (values[name] + parameter['max']) / 2
    assert changed_value != values[name]
    client.call(dict(command='apply',request_id='regenerate',expected_revision=1,
        commands=[dict(command='set_parameters',values={name:changed_value})]))
    changed = client.call(dict(command='get_mesh'))['mesh']
    assert connectivity(changed) == connectivity(baseline)
    assert sorted(changed['vertices'].values()) != sorted(baseline['vertices'].values())
    failure = client.call(dict(command='apply',request_id='reject',expected_revision=2,
        commands=[dict(command='set_parameters',values={name:parameter['max']+1})]),ok=False)
    assert failure['revision'] == 2
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    invalid = copy.deepcopy(program)
    invalid['parameters'][name]['value'] = changed_value
    graph_step = next(step for step in invalid['steps'] if step['name'] == 'network')
    graph_step['action']['operation']['params']['floor_width'] = 100.
    failure = client.call(dict(command='apply',request_id='reject-geometry',expected_revision=2,
        commands=[dict(command='replace_program',program=invalid)]),ok=False)
    assert failure['revision'] == 2 and failure['diagnostic']['step'] == 'network'
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    client.call(dict(command='undo',expected_revision=2))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='redo',expected_revision=3))
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    path = out/'editable.native.json'
    client.call(dict(command='save',path=str(path)))
    client.call(dict(command='load',expected_revision=4,path=str(path)))
    client.call(dict(command='apply',request_id='continue',expected_revision=4,
        commands=[dict(command='set_parameters',values=values)]))
    assert canonical_mesh(client.call(dict(command='get_mesh'))['mesh']) == canonical_mesh(baseline)
    return dict(regeneration=True,rejected_edit_atomic=True,rejected_geometry_atomic=True,undo_redo=True,native_continuation=True),changed


def run(binary, out, reference, program):
    out.mkdir()
    meshes, reports, exports = {}, {}, {}
    capabilities = None
    graph_params = {step['name']:step['action']['operation']['params'] for step in program['steps']
                    if step['action'].get('operation',{}).get('kind') == 'quad_profile_graph'}
    thickness = next(step['action']['operation']['thickness'] for step in program['steps'] if step['name'] == 'armor')
    for stage, last in [('source','colors'),('flat_cage','network'),('cage','curvature'),
                        ('shell','armor'),('subdivision','finish')]:
        folder = out/stage
        folder.mkdir()
        client = Client(binary,folder,reference,response_timeout=600)
        try:
            capabilities = client.call(dict(command='capabilities'))
            assert (capabilities['backend'] == 'explicit-reference') == reference
            if not reference:
                assert capabilities['adapter']
            control = prefix(program,last)
            request = dict(command='apply',request_id='build',expected_revision=0,
                commands=[dict(command='define_program',program=control)])
            preview = client.call(dict(request,command='prepare'))
            assert not client.call(dict(command='get_mesh'))['mesh']['faces']
            client.call(dict(command='commit',token=preview['token']))
            assert client.call(request)['receipt']['replayed']
            mesh = client.call(dict(command='get_mesh'))['mesh']
            meshes[stage] = mesh
            reports[stage] = inspect_mesh(mesh,stage in ('shell','subdivision'))
            if stage == 'source':
                raised = [p for p in mesh['vertices'].values() if abs(p[2]-.25)<1e-6]
                assert len(raised) == 31
                assert all(abs(p[0])==4 or abs(p[1])==5 for p in raised)
                reports[stage]['raised_perimeter_rim'] = dict(height=.25,raised_vertices=31,
                    planar_mouth_gap='x=4, -2<=y<=2',method='existing perimeter shaping with explicit corner diagonals')

            if stage == 'flat_cage':
                reports[stage].update(locality(meshes['source'],mesh))
                reports[stage]['profiles'] = dict(recessed_x=profile_geometry(mesh,-2,graph_params['groove']['depth'],4,graph_params['groove']['floor_width']),
                    raised_t=profile_geometry(mesh,2,graph_params['rib']['depth'],3,graph_params['rib']['floor_width']))
                reports[stage]['outer_mouth'] = mouth_geometry(meshes['source'],mesh,client,graph_params['network']['depth'],graph_params['network']['support'])
                reports[stage]['semantic_roles'] = {}
                for step,params in graph_params.items():
                    depth = params['depth']
                    roles = {role:refs(client,step+'.'+role) for role in ('floor','walls','shoulders','junctions','faces')}
                    assert all(roles.values())
                    assert set(roles['floor']) <= set(roles['junctions'])
                    assert set(roles['floor']) | set(roles['walls']) | set(roles['shoulders']) == set(roles['faces'])
                    assert all(all(abs(mesh['vertices'][str(v)][2]-depth)<1e-6 for v in mesh['faces'][key]['vertices']) for key in roles['floor'])
                    reports[stage]['semantic_roles'][step] = {k:len(v) for k,v in roles.items()}

            if stage == 'cage':
                assert sum(edge['crease'] == 1 for edge in mesh['edges'].values()) == 90
                reports[stage]['authored_sharp_profile_rails'] = 90
                assert connectivity(mesh) == connectivity(meshes['flat_cage'])
            if stage == 'shell':
                assert sum(edge['crease'] == 1 for edge in mesh['edges'].values()) == 180
                reports[stage]['propagated_front_back_sharp_rails'] = 180
                reports[stage].update(inspect_shell(meshes['cage'],mesh,reports['cage'],thickness))
            if stage == 'subdivision':
                inspect_subdivision(meshes['shell'],mesh)
            save(folder/'mesh.json',mesh)
            client.call(dict(command='view',path=str(folder/'viewer.html')))
            client.call(dict(command='export_glb',path=str(folder/'model.glb')))
            exports[stage] = (folder/'model.glb').read_bytes()
            if stage in ('flat_cage','subdivision'):
                recovery_report, regenerated = recovery(client,folder,control,mesh)
                reports[stage]['recovery'] = recovery_report
                meshes[stage+'_regenerated'] = regenerated
                save(folder/'regenerated.mesh.json',regenerated)
        finally:
            client.close()
    report = dict(backend=capabilities['backend'],adapter=capabilities['adapter'],stages=reports,
        bend=dict(authored_angle_degrees=100,length=16,covered_source_axis=8,represented_span_degrees=50),
        limitations='Bounded planar source templates; finite mesh subdivision; no analytic fillet, limit surface, visual-quality or performance guarantee. Optimization paused.')
    save(out/'report.json',report)
    return meshes,exports,report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out',required=True,type=Path)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    args = parser.parse_args()
    output = fresh_output(args.out)
    digest = hashlib.sha256(args.binary.read_bytes()).hexdigest()
    requests = [json.loads(line) for line in (ROOT/'docs/examples/profiled-forearm.jsonl').read_text().splitlines() if line.strip()]
    program = next(r['commands'][0]['program'] for r in requests if r.get('command') == 'apply')
    results = {}
    for mode in (['reference','gpu'] if args.mode == 'both' else [args.mode]):
        results[mode] = run(args.binary.resolve(),output/mode,mode == 'reference',program)
    if args.mode == 'both':
        assert results['reference'][0] == results['gpu'][0]
        assert results['reference'][1] == results['gpu'][1]
    assert hashlib.sha256(args.binary.read_bytes()).hexdigest() == digest
    save(output/'summary.json',dict(status='passed',binary_sha256=digest,
        exact_stage_mesh_and_glb_equality=args.mode == 'both',reports={k:v[2] for k,v in results.items()}))
    print(json.dumps(dict(status='passed',output=str(output))))


if __name__ == '__main__':
    main()
