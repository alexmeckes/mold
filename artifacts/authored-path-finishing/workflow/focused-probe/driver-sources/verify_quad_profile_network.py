#!/usr/bin/env python3
"""Verify connected explicit profile receiver on CPU and actual GPU in fresh output."""
import argparse
import copy
import hashlib
import json
import math
from pathlib import Path

from check import ROOT, Client, fresh_output, save
from verify_connected_bevels import canonical_mesh, refs
from verify_curved_modeling import connectivity
from verify_quad_bevel_routes import inspect_mesh, inspect_subdivision
from verify_quad_profile_graph import prefix


def connected_floor(mesh, selected):
    """Check actual shared edges and winding, independently of planner diagnostics."""
    assert selected
    owners = {}
    area = 0.
    for key in selected:
        vertices = list(map(str, mesh['faces'][key]['vertices']))
        points = [mesh['vertices'][v] for v in vertices]
        assert len(points) == 4
        signed = sum(a[0]*b[1]-b[0]*a[1] for a,b in zip(points,points[1:]+points[:1])) / 2
        assert signed > 1e-10, ('nonpositive projected floor area', key, signed)
        turns = []
        for i in range(4):
            a,b,c = points[i],points[(i+1)%4],points[(i+2)%4]
            turns.append((b[0]-a[0])*(c[1]-b[1])-(b[1]-a[1])*(c[0]-b[0]))
        assert min(turns) >= -1e-9, ('concave floor quad',key,turns)
        area += signed
        for a,b in zip(vertices,vertices[1:]+vertices[:1]):
            owners.setdefault(tuple(sorted((a,b))), []).append(key)
    graph = {key:set() for key in selected}
    for uses in owners.values():
        assert len(uses) <= 2
        for key in uses:
            graph[key].update(set(uses)-{key})
    seen, pending = set(), [selected[0]]
    while pending:
        key = pending.pop()
        if key not in seen:
            seen.add(key)
            pending.extend(graph[key]-seen)
    assert len(seen) == len(selected), ('disconnected floor', len(seen), len(selected))
    return dict(shared_floor_components=1, positive_projected_floor_area=area)


def flat_checks(client, source, mesh):
    report = {}
    network = refs(client, 'network.floor')
    report['network'] = connected_floor(mesh, network)
    points = list(mesh['vertices'].values())
    # Cross-sections use authored physical coordinates, independently of role IDs.
    witnesses = [(-1.5,-.15625,-.015625),(-1.5,.15625,-.015625),
                 (0.,-.1875,-.03125),(0.,.1875,-.03125),
                 (0.,-.2421875,0.),(0.,.2421875,0.)]
    for expected in witnesses:
        assert any(max(abs(p[k]-expected[k]) for k in range(3)) < 1e-6 for p in points), ('missing physical cross-section',expected)
    report['network']['independent_cross_section_witnesses'] = witnesses
    for expected in [(-.75,0.,-.03125),(.75,0.,-.03125),(1.5,0.,-.03125),
                     (-.25,-3.125,0.),(.25,-3.125,0.),
                     (-.25,-1.625,0.),(.25,-1.625,0.),
                     (-.25,-2.375,.25),(.25,-2.375,.25)]:
        assert any(max(abs(p[k]-expected[k]) for k in range(3)) < 1e-6 for p in points), ('missing junction, turn or taper geometry',expected)
    junctions = refs(client,'network.vertices.junctions')
    turns = refs(client,'network.vertices.turns')
    assert len(junctions) == 2 and len(turns) == 1
    assert {tuple(mesh['vertices'][v]) for v in junctions} == {(-.75,0.,-.03125),(.75,0.,-.03125)}
    assert mesh['vertices'][turns[0]] == [1.5,0.,-.03125]
    report['network']['represented_junctions'] = 2
    report['network']['represented_right_angle_turns'] = 1
    report['rib'] = connected_floor(mesh,refs(client,'rib.floor'))
    assert abs(report['rib']['positive_projected_floor_area']-.75) < 1e-6
    report['rib']['expected_projected_floor_area'] = .75
    assert refs(client,'rib.tapers')
    report['taper_endings'] = dict(authored_length=.25, represented_tip_depth=0.)
    # A true outlet must be on an actual singly owned mesh boundary edge.
    owners = {}
    for face in mesh['faces'].values():
        vertices = list(map(str,face['vertices']))
        for a,b in zip(vertices,vertices[1:]+vertices[:1]):
            pair = tuple(sorted((a,b)))
            owners[pair] = owners.get(pair,0)+1
    boundary = {v for pair,n in owners.items() if n == 1 for v in pair}
    mouth = refs(client,'network.vertices.mouths')
    assert mouth and set(mouth) <= boundary
    assert any(abs(mesh['vertices'][v][2]) > 1e-6 for v in mouth)
    source_top = max(p[1] for p in source['vertices'].values())
    assert all(abs(mesh['vertices'][v][1]-source_top)<1e-6 for v in mouth)
    source_owners = {}
    for face in source['faces'].values():
        vertices = list(map(str,face['vertices']))
        for a,b in zip(vertices,vertices[1:]+vertices[:1]):
            pair = tuple(sorted((a,b)))
            source_owners[pair] = source_owners.get(pair,0)+1
    mouth_source = {v for v,p in source['vertices'].items()
                    if abs(p[0]-1.5)<1e-6 and abs(p[1]-source_top)<1e-6}
    assert len(mouth_source) == 1
    exact_boundary_edges = 0
    for edge_id,edge in source['edges'].items():
        pair = tuple(sorted(map(str,edge['vertices'])))
        if source_owners[pair] != 1 or set(pair)&mouth_source:
            continue
        assert mesh['edges'].get(edge_id) == edge
        for v in pair:
            assert mesh['vertices'].get(v) == source['vertices'][v]
        exact_boundary_edges += 1
    report['true_boundary_outlet'] = dict(vertices=len(mouth), boundary_incidence_verified=True,
                                         exact_nonmouth_source_boundary_edges=exact_boundary_edges)
    # Derive all unaffected faces from the authored two disjoint patch bounds.
    def replaced(face):
        positions = [source['vertices'][str(v)] for v in face['vertices']]
        return any(all(lo[0]-.001 <= p[0] <= hi[0]+.001 and
                           lo[1]-.001 <= p[1] <= hi[1]+.001 for p in positions)
                   for lo,hi in [((-4,-1.1875),(4.25,1.5)),((-1.5,-4.875),(1.5,-1.1875))])
    retained = [key for key,face in source['faces'].items() if not replaced(face)]
    assert retained
    retained_edges = set()
    for key in retained:
        assert mesh['faces'].get(key) == source['faces'][key]
        vertices = source['faces'][key]['vertices']
        pairs = {tuple(sorted(map(str,(a,b)))) for a,b in zip(vertices,vertices[1:]+vertices[:1])}
        for edge_id,edge in source['edges'].items():
            if tuple(sorted(map(str,edge['vertices']))) in pairs:
                assert mesh['edges'].get(edge_id) == edge
                retained_edges.add(edge_id)
        for v in source['faces'][key]['vertices']:
            assert source['vertices'][str(v)] == mesh['vertices'][str(v)]
        for channel in ('uv1','colors'):
            if key in source.get('game_attributes',{}).get(channel,{}):
                assert source['game_attributes'][channel][key] == mesh['game_attributes'][channel][key]
    for key,face in mesh['faces'].items():
        assert face['material'] == 3
        for i,v in enumerate(face['vertices']):
            point = mesh['vertices'][str(v)]
            uv = mesh['game_attributes']['uv1'][key][i]
            assert max(abs(uv[k]-point[k]) for k in range(2)) < 1e-5
            color = mesh['game_attributes']['colors'][key][i]
            assert max(abs(a-b) for a,b in zip(color,[.18,.26,.32,1.])) < 1e-6
    report['planar_uv1_and_constant_color_transfer'] = True
    report['exact_retained_source_faces'] = len(retained)
    report['exact_retained_source_edges'] = len(retained_edges)
    return report


def shell_geometry(source, shell, source_report, thickness, placement):
    """Independent area-weighted normal reconstruction for each supported skin placement."""
    assert len(shell['vertices']) == 2*len(source['vertices'])
    assert len(shell['faces']) == 2*len(source['faces'])+source_report['boundary_edges']
    normals = {v:[0.,0.,0.] for v in source['vertices']}
    for face in source['faces'].values():
        ids = list(map(str,face['vertices']))
        triangles = [(0,1,3),(1,2,3)] if face.get('quad_diagonal')=='one_three' else [(0,1,2),(0,2,3)]
        for tri in triangles:
            keys = [ids[i] for i in tri]
            a,b,c = [source['vertices'][v] for v in keys]
            u,v = ([p[k]-a[k] for k in range(3)] for p in (b,c))
            n = [u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]]
            for key in keys:
                normals[key] = [a+b for a,b in zip(normals[key],n)]
    factors = {'inward':[0.,-1.],'outward':[1.,0.],'centered':[.5,-.5]}[placement]
    expected = []
    for key,p in source['vertices'].items():
        n = normals[key]
        length = math.sqrt(sum(x*x for x in n))
        assert length > 0
        expected.extend([[a+factor*thickness*b/length for a,b in zip(p,n)] for factor in factors])
    unused, worst = set(shell['vertices']), 0.
    for p in expected:
        error,key = min((max(abs(a-b) for a,b in zip(p,shell['vertices'][v])),v) for v in unused)
        assert error <= thickness*2e-6, (p,error,thickness*2e-6)
        worst = max(worst,error)
        unused.remove(key)
    assert not unused
    return dict(normal_offset_pairs=len(source['vertices']),thickness=thickness,placement=placement,
                expected_skin_offsets=[factor*thickness for factor in factors],
                maximum_position_error=worst,tolerance=thickness*2e-6)


def bend_geometry(shell, bent, program):
    transform = next(s['action']['operation'] for s in program['steps'] if s['name']=='upright')
    deform = next(s['action']['operation']['deformation'] for s in program['steps'] if s['name']=='curvature')
    angle = math.radians(deform['angle_degrees'])
    radius = deform['length']/angle
    origin = deform['origin']
    maximum = dict(radius=0., angle=0., preserved_y=0., displacement=0.)
    assert set(shell['vertices']) == set(bent['vertices'])
    for key,point in shell['vertices'].items():
        upright = [sum(row[k]*point[k] for k in range(3))+transform['offset'][i]
                   for i,row in enumerate(transform['matrix'])]
        p = [upright[k]-origin[k] for k in range(3)]
        q = [bent['vertices'][key][k]-origin[k] for k in range(3)]
        maximum['radius'] = max(maximum['radius'],abs(math.hypot(q[0]+radius,q[2])-(radius+p[0])))
        maximum['angle'] = max(maximum['angle'],abs(math.atan2(q[2],q[0]+radius)-angle*p[2]/deform['length']))
        maximum['preserved_y'] = max(maximum['preserved_y'],abs(q[1]-p[1]))
        maximum['displacement'] = max(maximum['displacement'],math.dist(p,q))
    assert max(maximum[k] for k in ('radius','angle','preserved_y')) <= 1e-6, maximum
    assert maximum['displacement'] > .1, maximum
    return dict(cylindrical_radius=radius,max_radius_residual=maximum['radius'],
                max_angle_residual_radians=maximum['angle'],max_preserved_y_residual=maximum['preserved_y'],
                max_represented_displacement=maximum['displacement'])


def recovery(client, folder, program, baseline):
    final = folder.name == 'subdivision'
    path = folder/'editable.native.json'
    if final:
        client.call(dict(command='save',path=str(path)))
    parameter, spec = next(iter(program['parameters'].items()))
    changed_value = (spec['value']+spec['max'])/2
    request = dict(command='apply',request_id='regenerate',expected_revision=1,
                   commands=[dict(command='set_parameters',values={parameter:changed_value})])
    preview = client.call(dict(request, command='prepare'))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='discard',token=preview['token']))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(request)
    changed = client.call(dict(command='get_mesh'))['mesh']
    assert connectivity(changed) == connectivity(baseline)
    assert sorted(changed['vertices'].values()) != sorted(baseline['vertices'].values())
    rejected = client.call(dict(command='apply',request_id='reject',expected_revision=2,
        commands=[dict(command='set_parameters',values={parameter:spec['max']+1})]),ok=False)
    assert rejected['revision'] == 2
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    invalid = copy.deepcopy(program)
    step = next(s for s in invalid['steps'] if s['name'] == 'network')
    step['action']['operation']['params']['floor_width'] = 100.
    failure = client.call(dict(command='prepare',request_id='invalid-network',expected_revision=2,
        commands=[dict(command='replace_program',program=invalid)]),ok=False)
    assert failure['revision'] == 2 and failure['diagnostic']['step'] == 'network'
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    client.call(dict(command='undo',expected_revision=2))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='redo',expected_revision=3))
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    if not final:
        client.call(dict(command='save',path=str(path)))
    client.call(dict(command='load',expected_revision=4,path=str(path)))
    revision = 1 if final else 4
    value = changed_value if final else spec['value']
    client.call(dict(command='apply',request_id='continue',expected_revision=revision,
        commands=[dict(command='set_parameters',values={parameter:value})]))
    expected = changed if final else baseline
    assert canonical_mesh(client.call(dict(command='get_mesh'))['mesh']) == canonical_mesh(expected)
    return dict(private_preview_discard=True, regeneration=True, rejection_atomic=True,
                invalid_network_prepare_atomic=True, undo_redo=True, native_continuation=True,
                native_checkpoint_history='baseline only' if final else 'full undo/redo history'), changed


def run(binary, out, reference, program):
    out.mkdir()
    meshes, exports, reports = {}, {}, {}
    for stage,last in [('source','colors'),('flat_cage','network'),('shell_source','center'),('shell','armor'),('cage','curvature'),('subdivision','finish')]:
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
            reports[stage] = inspect_mesh(mesh,stage in ('shell','cage','subdivision'))
            if stage == 'flat_cage':
                reports[stage].update(flat_checks(client,meshes['source'],mesh))
            if stage == 'shell_source':
                assert sum(e['crease'] == 1 for e in mesh['edges'].values()) == 124
                reports[stage]['binary_creased_profile_rails'] = 124
            if stage in ('shell','cage'):
                assert sum(e['crease'] == 1 for e in mesh['edges'].values()) == 248
                reports[stage]['propagated_front_back_profile_rails'] = 248
            if stage == 'cage':
                assert connectivity(mesh) == connectivity(meshes['shell'])
                reports[stage]['independent_cylindrical_bend'] = bend_geometry(meshes['shell'],mesh,program)
            if stage == 'shell':
                params = next(s['action']['operation'] for s in program['steps'] if s['name']=='armor')
                reports[stage].update(shell_geometry(meshes['shell_source'],mesh,reports['shell_source'],params['thickness'],params['placement']))
            if stage == 'subdivision':
                inspect_subdivision(meshes['cage'],mesh)
            save(folder/'mesh.json',mesh)
            client.call(dict(command='view',path=str(folder/'viewer.html')))
            client.call(dict(command='export_glb',path=str(folder/'model.glb')))
            exports[stage] = (folder/'model.glb').read_bytes()
            if stage in ('flat_cage','subdivision'):
                reports[stage]['recovery'], regenerated = recovery(client,folder,control,mesh)
                meshes[stage+'_regenerated'] = regenerated
                save(folder/'regenerated.mesh.json',regenerated)
        finally:
            client.close()
    deformation = next(s['action']['operation']['deformation'] for s in program['steps'] if s['name']=='curvature')
    span = max(p[0] for p in meshes['source']['vertices'].values())-min(p[0] for p in meshes['source']['vertices'].values())
    report = dict(backend=capabilities['backend'],adapter=capabilities['adapter'],stages=reports,
                  construction_order='planar profiles, creased rails, normal shell, rigid orientation, bend, finite subdivision',
                  bend=dict(authored_angle_degrees=deformation['angle_degrees'], length=deformation['length'],
                            covered_source_axis=span, represented_span_degrees=span/deformation['length']*deformation['angle_degrees']),
                  limitations='Bounded planar tree profiles and finite subdivision; no performance or analytic surface claim.')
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
    program_path = ROOT/'docs/examples/profiled-receiver.jsonl'
    program_text = program_path.read_text()
    (output/'program.jsonl').write_text(program_text)
    program_digest = hashlib.sha256(program_text.encode()).hexdigest()
    requests = [json.loads(line) for line in program_text.splitlines() if line.strip()]
    program = next(r['commands'][0]['program'] for r in requests if r.get('command')=='apply')
    results = {mode:run(args.binary.resolve(),output/mode,mode=='reference',program)
               for mode in (['reference','gpu'] if args.mode=='both' else [args.mode])}
    if args.mode == 'both':
        assert results['reference'][0] == results['gpu'][0]
        assert results['reference'][1] == results['gpu'][1]
    assert hashlib.sha256(args.binary.read_bytes()).hexdigest() == digest
    assert program_path.read_text() == program_text
    save(output/'summary.json',dict(status='passed',binary_sha256=digest,program_sha256=program_digest,
        mesh_snapshots_per_executor=len(next(iter(results.values()))[0]),
        glb_snapshots_per_executor=len(next(iter(results.values()))[1]),
        exact_stage_mesh_and_glb_equality=args.mode=='both',reports={k:v[2] for k,v in results.items()}))
    print(json.dumps(dict(status='passed',output=str(output))))


if __name__ == '__main__':
    main()
