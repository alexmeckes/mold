#!/usr/bin/env python3
"""Independent f64 solid-detail geometry and editable-stack acceptance workflow.

Original enclosure fixture coordinates/parameters and 2e-6 gates remain frozen.
CPU/GPU equality is separate from analytic volumes, coordinates and topology.
"""
import argparse
import copy
from concurrent.futures import ThreadPoolExecutor
import subprocess
import sys
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from verify_core_primitive_composition import sha256
from verify_planar_offset_modeling import audit, compare_points, fields, loops, signed_area
from verify_precise_feature_stack import (
    canonical_mesh, edge_record, encoded, face_record, float_bits, mesh_bits,
    native_snapshot, published_unchanged, request_sequence, without_allocator,
)
from verify_precise_profile_solids import (
    CHANGED_STATIONS, export_correspondence, frozen_fixtures, parameters, profile_source,
)
from verify_precise_surface_solids import glb_triangles
from verify_profile_solid_construction import TOLERANCE, expected_points, gate as original_gate, integral, rings, STATIONS

CASES = ('triangle-pocket', 'triangle-through', 'triangle-pad', 'quad-pocket', 'enclosure')
CHECKPOINT_BUDGET = 64*1024*1024


def target(step, role, count):
    return dict(source=dict(kind='output', step=step, role=role), entity_kind='face',
                min_count=count, max_count=count)


def rectangle(name, origin, u, v, width, length, kind, amount, chamfer,
              role, count=1, exit_role=None, exit_count=1, changed_amount=None,
              changed_chamfer=None):
    return dict(name=name, origin=origin, u=u, v=v, width=width, length=length,
                kind=kind, amount=amount, chamfer=chamfer, role=role, count=count,
                exit_role=exit_role, exit_count=exit_count,
                changed_amount=amount if changed_amount is None else changed_amount,
                changed_chamfer=chamfer if changed_chamfer is None else changed_chamfer)


def effective_spec(spec, changed=False):
    if not changed:
        return spec
    result = dict(spec)
    result['origin'] = [a+.025*b for a,b in zip(spec['origin'],spec['u'])]
    result['width'] += .05
    return result


def normal(spec):
    a, b = spec['u'], spec['v']
    return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]


def ring(spec, inset=0., height=0., changed=False):
    spec = effective_spec(spec, changed)
    n = normal(spec)
    return [[spec['origin'][i]+x*spec['u'][i]+y*spec['v'][i]+height*n[i]
             for i in range(3)] for x,y in
            [(inset,inset),(spec['width']-inset,inset),
             (spec['width']-inset,spec['length']-inset),(inset,spec['length']-inset)]]


def detail_params(spec, changed=False):
    c = spec['changed_chamfer'] if changed else spec['chamfer']
    amount = spec['changed_amount'] if changed else spec['amount']
    result = dict(kind=spec['kind'], chamfer=c)
    if spec['kind'] != 'through':
        result['height' if spec['kind'] == 'pad' else 'depth'] = amount
    return result


def detail_points(spec, changed=False):
    """Physical 45 degree bevel rings, independent of production planner."""
    p = detail_params(spec, changed)
    spec = effective_spec(spec, changed)
    c = p['chamfer']
    amount = spec['changed_amount'] if changed else spec['amount']
    if spec['kind'] == 'pad':
        result = ring(spec)
        if c:
            result += ring(spec, height=amount-c)
        result += ring(spec, inset=c, height=amount)
    else:
        result = ring(spec, inset=-c)
        if c:
            result += ring(spec, height=-c)
        result += ring(spec, height=-amount)
    return result


def volume_delta(spec, changed=False):
    """Integrate rectangular sections of one exact prism and 45 degree frustum."""
    p = detail_params(spec, changed)
    spec = effective_spec(spec, changed)
    w, h, c = spec['width'], spec['length'], p['chamfer']
    d = spec['changed_amount'] if changed else spec['amount']
    if spec['kind'] == 'pad':
        return w*h*d-(w+h)*c*c+4*c*c*c/3
    return -(w*h*d+(w+h)*c*c+4*c*c*c/3)


def source_profile(case):
    if case == 'enclosure':
        profile=profile_source()
        profile['detail_roles']=True
        return profile, parameters('hollow-controls')
    return dict(detail_roles=True,outer=[[0,0],[10,0],[10,10],[0,10]], holes=[], material=3,
                shading='flat', colors=[[.25,.5,.75,1.]]*4, uv1=True), dict(
                    kind='draft', height=4., top_offset=0.)


def specs_for(case):
    if case == 'enclosure':
        # Authored against the original unchanged upper vertical wall and floor.
        # The floor triangle names are bound once from a checked source preview.
        return [
            rectangle('connector',[9.,-.625,3.1],[1.,0,0],[0,0,1.],1.,.15,
                      'through',.5,.025,'outer_walls.station_3.segment_0',
                      exit_role='inner_walls.station_3.segment_0', changed_chamfer=.04),
            rectangle('label',[3.,10.625,3.1],[-1.,0,0],[0,0,1.],2.,.15,
                      'pocket',.1,.025,'outer_walls.station_3.segment_4',
                      changed_amount=.15,changed_chamfer=.04),
            rectangle('boss_a',[.9,2.,.5],[1.,0,0],[0,1.,0],.4,.4,
                      'pad',.5,.0625,None,changed_amount=.75,changed_chamfer=.1),
            rectangle('boss_b',[9.8,5.,.5],[1.,0,0],[0,1.,0],.4,.4,
                      'pad',.5,.0625,None,changed_amount=.75,changed_chamfer=.1),
        ]
    if case == 'quad-pocket':
        return [rectangle('detail',[4.,0.,1.],[1.,0,0],[0,0,1.],2.,1.,
                          'pocket',.5,.125,'outer_walls.station_1.segment_0',
                          changed_amount=.75,changed_chamfer=.2)]
    kind = case.split('-')[1]
    return [rectangle('detail',[4.,4.,4.],[1.,0,0],[0,1.,0],2.,2.,kind,
                      4. if kind=='through' else .75,.125,'top',count=2,
                      exit_role='bottom' if kind=='through' else None, exit_count=2,
                      changed_amount=4. if kind=='through' else 1.,changed_chamfer=.2)]


def source_feature(case):
    profile, params = source_profile(case)
    return dict(name='solid', operation=dict(operation='profile_solid',profile=profile,params=params))


def feature(spec, changed=False):
    operation = dict(operation='solid_detail',profile=dict(points=ring(spec,changed=changed)),params=detail_params(spec,changed))
    if spec['exit_role']:
        operation['exit'] = target('solid',spec['exit_role'],spec['exit_count'])
    return dict(name=spec['name'],target=target('solid',spec['role'],spec['count']),operation=operation)


def define(case, specs):
    return dict(command='precise_feature_stack',action=dict(action='define',
        features=[source_feature(case)]+rim_features(case)+[feature(spec) for spec in specs]))


def rim_features(case, changed=False):
    if case!='enclosure':
        return []
    return [dict(name='rim',target=target('solid','rim.ring_0',6),
                 operation=dict(operation='rim_chamfer',params=dict(width=.075 if changed else .0625,boundary='outer')))]


def edits(case, specs, changed):
    source_edit = ([dict(command='precise_feature_stack',action=dict(action='edit_profile_solid',
        name='solid',params=parameters('hollow-controls',changed)))] if case=='enclosure' else [])
    rim_edit=([dict(command='precise_feature_stack',action=dict(action='edit_rim_chamfer',
        name='rim',params=dict(width=.075 if changed else .0625,boundary='outer')))] if case=='enclosure' else [])
    return source_edit + [dict(command='precise_feature_stack',action=dict(action='edit_solid_detail',
                 name=s['name'],profile=dict(points=ring(s,changed=changed)),params=detail_params(s,changed))) for s in specs]+rim_edit


def edit_commands(case, specs, changed):
    authored=edits(case,specs,changed)
    if len(authored)==1:
        return authored
    return [dict(command='precise_feature_stack',action=dict(action='edit_batch',
                 edits=[command['action'] for command in authored]))]


def base_points(case, changed=False):
    if case == 'enclosure':
        return expected_points('hollow-controls',wall=.625 if changed else .5,
                               stations=CHANGED_STATIONS if changed else STATIONS)
    return [[x,y,z] for z in (0.,4.) for x,y in ((0.,0.),(10.,0.),(10.,10.),(0.,10.))]


def base_volume(case, changed=False):
    stations = CHANGED_STATIONS if changed else STATIONS
    wall = .625 if changed else .5
    return integral(stations)-integral([(z,d-wall) for z,d in stations],.5) if case=='enclosure' else 400.


def closed_vertex_fans(mesh):
    links = {v:{} for v in mesh['vertices']}
    for face in mesh['faces'].values():
        for polygon in loops(face):
            ids = [str(v) for v in polygon]
            for i,v in enumerate(ids):
                a,b = ids[i-1],ids[(i+1)%len(ids)]
                links[v].setdefault(a,[]).append(b)
                links[v].setdefault(b,[]).append(a)
    for v, link in links.items():
        assert link and all(len(n)==2 for n in link.values()), (v,'invalid vertex link')
        seen, todo = set(), [next(iter(link))]
        while todo:
            key = todo.pop()
            if key not in seen:
                seen.add(key)
                todo.extend(set(link[key])-seen)
        assert seen == set(link), (v,'pinched vertex fan')


def geometry_gate(mesh, case, specs, changed=False, export=False):
    report = audit(mesh)
    closed_vertex_fans(mesh)
    assert report['components']==1 and report['boundary_edges']==0, report
    expected_euler = (0 if case=='enclosure' else 2)-2*sum(s['kind']=='through' for s in specs)
    assert report['euler_characteristic']==expected_euler, report
    effective_specs=copy.deepcopy(specs)
    if case=='enclosure' and changed:
        effective_specs[0]['changed_amount']=.625
    expected = base_volume(case,changed)+sum(volume_delta(s,changed) for s in effective_specs)
    if case=='enclosure':
        width=.075 if changed else .0625
        expected-=49*width*width/2-4*width**3/3
    error = abs(report['signed_volume']-expected)
    points = base_points(case,changed)+[p for s in effective_specs for p in detail_points(s,changed)]
    if case=='enclosure':
        top=4. if changed else 3.5
        outer,_=rings(.625,top)
        for p in outer:
            points.remove(p)
        points += [[x,y,top-width] for x,y,_ in outer]+rings(.625-width,top)[0]
    worst = compare_points(mesh,points,TOLERANCE)
    report.update(expected_signed_volume=expected,absolute_volume_error=error,
                  volume_gate_passed=error<TOLERANCE,maximum_position_error=worst,
                  position_gate_passed=True,exported_volume_is_diagnostic=export)
    if not export:
        assert report['volume_gate_passed'],report
        fields(mesh)
        assert all(f.get('shading','flat')=='flat' for f in mesh['faces'].values())
        assert all(e.get('seam',False) and e.get('crease',0)==0 for e in mesh['edges'].values())
        for key, f in mesh['faces'].items():
            for chart in (f['corner_uvs'],mesh['game_attributes']['uv1'][key]):
                starts=[0]+f.get('hole_starts',[])+[len(chart)]
                assert abs(sum(signed_area(chart[a:b]) for a,b in zip(starts,starts[1:])))>1e-12
    return report


def output_records(mesh, outputs):
    result = {}
    for name, selection in outputs.items():
        entities=[]
        for entity in selection['entities']:
            kind, key = entity['kind'], str(entity['id'])
            value = (float_bits(mesh['vertices'][key],64) if kind=='vertex' else
                     edge_record(mesh,key) if kind=='edge' else face_record(mesh,key))
            entities.append(dict(kind=kind,value=value))
        result[name]=sorted(entities,key=encoded)
    return result


def roles_gate(mesh, outputs, specs, changed=False):
    face_coverage=set()
    for selection in outputs.values():
        members=[(e['kind'],str(e['id'])) for e in selection['entities']]
        assert len(members)==len(set(members)), 'duplicate named output member'
        for e in selection['entities']:
            assert e['kind'] in ('face','edge','vertex')
            assert str(e['id']) in mesh[{'face':'faces','edge':'edges','vertex':'vertices'}[e['kind']]]
            if e['kind']=='face':
                face_coverage.add(str(e['id']))
    assert face_coverage==set(mesh['faces'])
    for spec in specs:
        name=spec['name']
        assert outputs[name+'.faces']['entities']
        assert outputs[name+'.surface']['entities']
        assert outputs[name+'.walls']['entities']
        cap='top' if spec['kind']=='pad' else 'exit_surface' if spec['kind']=='through' else 'floor'
        assert outputs[name+'.'+cap]['entities']
        if detail_params(spec,changed)['chamfer']:
            assert len(outputs[name+'.chamfer']['entities'])==4
        assert len(outputs[name+'.walls']['entities'])==4
        if spec['kind']!='through':
            assert len(outputs[name+'.'+cap]['entities'])==2
        rings=detail_points(spec,changed)
        partitions=[]
        for role in ('surface','exit_surface','walls','floor','top','chamfer'):
            members=outputs[name+'.'+role]['entities']
            assert all(e['kind']=='face' for e in members)
            partitions.extend(str(e['id']) for e in members)
        members=outputs[name+'.faces']['entities']
        assert all(e['kind']=='face' for e in members)
        assert len(partitions)==len(set(partitions))
        assert set(partitions)=={str(e['id']) for e in members}
        c=detail_params(spec,changed)['chamfer']
        wall_rows=(rings[:4],rings[4:8]) if spec['kind']=='pad' or not c else (rings[4:8],rings[-4:])
        role_rows=[('walls',wall_rows)]
        if c:
            role_rows.append(('chamfer',(rings[4:8],rings[-4:]) if spec['kind']=='pad' else (rings[:4],rings[4:8])))
        else:
            assert not outputs[name+'.chamfer']['entities']
        for role,(a,b) in role_rows:
            expected=[[a[i],a[(i+1)%4],b[(i+1)%4],b[i]] for i in range(4)]
            remaining=list(expected)
            for entity in outputs[name+'.'+role]['entities']:
                points=[mesh['vertices'][str(v)] for v in mesh['faces'][str(entity['id'])]['vertices']]
                matches=[i for i,quad in enumerate(remaining) if len(points)==4 and
                         all(any(max(abs(x-y) for x,y in zip(p,q))<=TOLERANCE for q in quad) for p in points)]
                assert len(matches)==1, (name,role,points)
                remaining.pop(matches[0])
            assert not remaining
        for role,points in [('vertices.opening',rings[:4]),('vertices.terminal',rings[-4:])]:
            members=outputs[name+'.'+role]['entities']
            assert len(members)==4 and all(e['kind']=='vertex' for e in members)
            actual=dict(vertices={str(e['id']):mesh['vertices'][str(e['id'])] for e in members})
            compare_points(actual,points,TOLERANCE)
            edge_members=outputs[name+'.edges.'+role.removeprefix('vertices.')]['entities']
            assert len(edge_members)==4 and all(e['kind']=='edge' for e in edge_members)
            edges=[mesh['edges'][str(e['id'])]['vertices'] for e in edge_members]
            vertex_ids={str(e['id']) for e in members}
            assert all(str(v) in vertex_ids for edge in edges for v in edge)
            assert all(sum(str(v) in [str(x) for x in edge] for edge in edges)==2 for v in vertex_ids)
        # Floor/top role must describe the terminal cap plane, independently of IDs.
        if spec['kind']!='through':
            n=normal(spec)
            terminal=rings[-1]
            for entity in outputs[name+'.'+cap]['entities']:
                assert entity['kind']=='face'
                for v in mesh['faces'][str(entity['id'])]['vertices']:
                    p=mesh['vertices'][str(v)]
                    assert abs(sum((a-b)*c for a,b,c in zip(p,terminal,n)))<=TOLERANCE
    return output_records(mesh,outputs)


def export_gate(path, mesh, case, specs, changed):
    triangles=glb_triangles(path)
    result=export_correspondence(triangles,mesh)
    # Index by corresponding canonical vertex: do not weld unrelated f32 positions.
    vertices, faces, pairs = {}, {}, set()
    for i,tri in enumerate(triangles):
        ids=[]
        for p in tri:
            matches=[key for key,q in mesh['vertices'].items() if max(abs(a-b) for a,b in zip(p,q))<=TOLERANCE]
            assert len(matches)==1
            key=matches[0]
            if key in vertices:
                assert vertices[key]==p
            vertices[key]=p
            ids.append(key)
        faces[str(i)]=dict(vertices=ids,corner_uvs=[[0,0],[1,0],[0,1]])
        pairs.update(tuple(sorted(pair)) for pair in zip(ids,ids[1:]+ids[:1]))
    decoded=dict(vertices=vertices,faces=faces,edges={str(i):dict(vertices=list(pair)) for i,pair in enumerate(sorted(pairs))})
    result.update(geometry_gate(decoded,case,specs,changed,export=True))
    result['decoded_triangle_count']=len(triangles)
    return result


def contains_xy(triangle, point):
    signs=[]
    for a,b in zip(triangle,triangle[1:]+triangle[:1]):
        signs.append((b[0]-a[0])*(point[1]-a[1])-(b[1]-a[1])*(point[0]-a[0]))
    return min(signs)>1e-10 or max(signs)<-1e-10


def bind_boss_targets(preview, specs):
    mesh=preview['mesh']
    outputs=preview['outputs']
    chosen=[]
    for spec in specs:
        if spec['role'] is not None:
            continue
        candidates=[]
        for name,selection in outputs.items():
            if not name.startswith('solid.floor.triangle_'):
                continue
            assert len(selection['entities'])==1
            entity=selection['entities'][0]
            assert entity['kind']=='face'
            tri=[mesh['vertices'][str(v)] for v in mesh['faces'][str(entity['id'])]['vertices']]
            assert len(tri)==3 and all(abs(p[2]-.5)<TOLERANCE for p in tri)
            if all(contains_xy(tri,p) for p in ring(spec)):
                candidates.append(name)
        assert len(candidates)==1,(spec['name'],candidates)
        spec['role']=candidates[0].removeprefix('solid.')
        chosen.extend(candidates)
    assert len(set(chosen))==2,'bosses must bind separate original source triangles'


def boss_target_domains(preview, specs, changed=False):
    """Keep the original normalized corner domains, not just a containing triangle."""
    wall=.625 if changed else .5
    draft=.25 if changed else .375
    outer,hole=rings(draft/6-wall,.5)
    triangles=[[outer[5],outer[0],hole[0]],[outer[1],outer[2],outer[3]]]
    bosses=[s for s in specs if s['name'] in ('boss_a','boss_b')]
    assert len(bosses)==2
    result=[]
    for spec,expected in zip(bosses,triangles):
        members=preview['outputs']['solid.'+spec['role']]['entities']
        assert len(members)==1 and members[0]['kind']=='face'
        face=preview['mesh']['faces'][str(members[0]['id'])]
        vertices={str(v):preview['mesh']['vertices'][str(v)] for v in face['vertices']}
        error=compare_points(dict(vertices=vertices),expected,TOLERANCE)
        assert all(contains_xy(expected,p) for p in ring(spec,changed=changed))
        result.append(dict(name=spec['name'],role=spec['role'],expected_source_triangle=expected,
                           maximum_position_error=error))
    return result


def provenance_gate(receipt, case, specs, command_count, backend):
    """Every retained parameter action regenerates the complete stack in order."""
    chain=['$base','solid']+(['rim'] if case=='enclosure' else [])+[s['name'] for s in specs]
    assert command_count>0 and receipt['backend']==backend
    assert [p['program_step'] for p in receipt['provenance']]==chain*command_count
    # Reset entries carry the receipt backend but are document bookkeeping, not dispatches.
    assert all(p['backend']==backend for p in receipt['provenance'] if p['program_step']=='$base')
    assert all(p['backend']==backend for p in receipt['provenance'] if p['program_step']!='$base')


def capture(client, folder, label, case, specs, changed, revision, backend, fixed_source):
    out=folder/label
    out.mkdir()
    state=native_snapshot(client,out/'detail.precise.json')
    checkpoint_bytes=(out/'detail.precise.json').stat().st_size
    assert checkpoint_bytes<=CHECKPOINT_BUDGET
    mesh=client.call(dict(command='precise_get_mesh'))['mesh']
    assert mesh_bits(mesh)==mesh_bits(state['content']['mesh']) and state['revision']==revision
    stack=state['content']['feature_stack']
    expected_source=source_feature(case)
    if case=='enclosure':
        expected_source['operation']['params']=parameters('hollow-controls',changed)
    assert stack['features']==[expected_source]+rim_features(case,changed)+[feature(s,changed) for s in specs]
    if fixed_source is not None:
        assert encoded(stack['source'])==encoded(fixed_source)
    transaction=state['history'][state['cursor']-1]
    commands=[define(case,specs)] if label=='baseline' else edit_commands(case,specs,changed)
    assert transaction['commands']==commands
    provenance_gate(transaction['receipt'],case,specs,len(commands),backend)
    if case=='enclosure' and label!='baseline':
        assert 'precise_feature_batch_edits_v1' in state['required_capabilities']
    inspection=client.call(dict(command='precise_inspect_features',expected_revision=revision))
    assert inspection['executor']=='cpu_inspection' and inspection['published'] is False
    assert inspection['report']['features']==stack['features']
    role_specs=copy.deepcopy(specs)
    if case=='enclosure' and changed:
        role_specs[0]['changed_amount']=.625
    roles=roles_gate(mesh,state['content']['outputs'],role_specs,changed)
    if case=='enclosure':
        width=.075 if changed else .0625
        top=4. if changed else 3.5
        for role,points in [('vertices.lower',[[x,y,top-width] for x,y,_ in rings(.625,top)[0]]),
                            ('vertices.upper',rings(.625-width,top)[0])]:
            members=state['content']['outputs']['rim.'+role]['entities']
            assert len(members)==6 and all(e['kind']=='vertex' for e in members)
            compare_points(dict(vertices={str(e['id']):mesh['vertices'][str(e['id'])] for e in members}),points,TOLERANCE)
        assert len(state['content']['outputs']['rim.chamfer']['entities'])==6
    path=out/'detail.glb'
    export_steps=['solid']+[s['name'] for s in specs]+(['rim'] if case=='enclosure' else [])
    export_targets=[target(step,'faces',len(state['content']['outputs'][step+'.faces']['entities']))
                    for step in export_steps]
    exported=client.call(dict(command='precise_export_glb',expected_revision=revision,
        target=dict(source=dict(kind='union',targets=export_targets),entity_kind='face',
            min_count=len(mesh['faces']),max_count=len(mesh['faces'])),
        path=str(path),placement=[0,0,0],max_world_error=TOLERANCE))
    report=dict(revision=revision,geometry=geometry_gate(mesh,case,specs,changed),
        exported_geometry=export_gate(path,mesh,case,specs,changed),export_report=exported,
        construction_backend=backend,named_roles=list(roles),feature_inspection_executor=inspection['executor'],
        checkpoint_bytes=checkpoint_bytes,checkpoint_budget_bytes=CHECKPOINT_BUDGET,
        batched_parameter_edits=case=='enclosure' and label!='baseline')
    save(out/'mesh.json',mesh)
    save(out/'report.json',report)
    return report,state,roles,path.read_bytes()


def run_case(binary, folder, reference, case):
    folder.mkdir()
    client=Client(binary,folder,reference,recording_mode='jsonl',response_timeout=120)
    report=dict(status='running',stages={})
    states,roles,exports={},{},{}
    specs=specs_for(case)
    try:
        caps=client.call(dict(command='capabilities'))
        backend=caps['backend']
        assert (backend=='explicit-reference')==reference
        if not reference:
            assert caps['adapter'],'actual GPU adapter required'
        report.update(backend=backend,adapter=caps['adapter'])
        for name in ('precise_apply','precise_prepare','precise_inspect_features','precise_export_glb'):
            save(folder/(name+'.discovery.json'),client.call(dict(command='describe_command',command_name=name)))
        client.call(dict(command='precise_begin',expected_revision=0))
        save(folder/'operation.discovery.json',client.call(dict(command='describe_operation',operation='precise_solid_detail')))
        initial=native_snapshot(client,folder/'initial.precise.json')
        if case=='enclosure':
            source=client.call(dict(command='precise_prepare',request_id='source-binding',expected_revision=0,
                commands=[dict(command='precise_feature_stack',action=dict(action='define',features=[source_feature(case)]))]))
            original_gate(source['preview']['mesh'],'hollow-controls')
            bind_boss_targets(source['preview'],specs)
            domains=dict(baseline=boss_target_domains(source['preview'],specs))
            client.call(dict(command='precise_discard',token=source['token']))
            published_unchanged(initial,native_snapshot(client,folder/'source-discard.precise.json'))
            changed_source=source_feature(case)
            changed_source['operation']['params']=parameters('hollow-controls',True)
            source=client.call(dict(command='precise_prepare',request_id='changed-source-binding',expected_revision=0,
                commands=[dict(command='precise_feature_stack',action=dict(action='define',features=[changed_source]))]))
            original_gate(source['preview']['mesh'],'hollow-controls',wall=.625,stations=CHANGED_STATIONS)
            domains['changed']=boss_target_domains(source['preview'],specs,True)
            client.call(dict(command='precise_discard',token=source['token']))
            published_unchanged(initial,native_snapshot(client,folder/'changed-source-discard.precise.json'))
            save(folder/'boss-target-domains.json',domains)
        save(folder/'authored-details.json',specs)
        fixed_source=None
        for label,changed,revision in [('baseline',False,1),('changed',True,2),('returned',False,5)]:
            commands=[define(case,specs)] if label=='baseline' else edit_commands(case,specs,changed)
            request=dict(command='precise_apply',request_id=label,expected_revision=revision-1,commands=commands)
            before=native_snapshot(client,folder/(label+'-before.precise.json'))
            preview=client.call(dict(request,command='precise_prepare'))
            geometry_gate(preview['preview']['mesh'],case,specs,changed)
            published_unchanged(before,native_snapshot(client,folder/(label+'-preview.precise.json')))
            client.call(dict(command='precise_discard',token=preview['token']))
            client.call(dict(command='precise_commit',token=preview['token']),ok=False)
            published_unchanged(before,native_snapshot(client,folder/(label+'-discard.precise.json')))
            preview=client.call(dict(request,command='precise_prepare'))
            committed=client.call(dict(command='precise_commit',token=preview['token']))
            assert committed['current_revision']==revision
            assert mesh_bits(client.call(dict(command='precise_get_mesh'))['mesh'])==mesh_bits(preview['preview']['mesh'])
            replay_before=native_snapshot(client,folder/(label+'-replay-before.precise.json'))
            assert client.call(request)['receipt']['replayed']
            published_unchanged(replay_before,native_snapshot(client,folder/(label+'-replay-after.precise.json')))
            result,state,output,glb=capture(client,folder,label,case,specs,changed,revision,backend,fixed_source)
            report['stages'][label]=result
            states[label],roles[label],exports[label]=state,output,glb
            if label=='baseline':
                fixed_source=state['content']['feature_stack']['source']
                assert not fixed_source['mesh']['faces']
                assert without_allocator(mesh_bits(fixed_source['mesh']))==without_allocator(mesh_bits(initial['content']['mesh']))
                assert fixed_source['outputs']==initial['content']['outputs'] and fixed_source['selections']==initial['content']['selections']
            if label=='changed':
                invalids=[]
                for spec in specs:
                    for field,value in [('chamfer',10.),('height' if spec['kind']=='pad' else 'depth',-1. if spec['kind']=='pad' else 10.)]:
                        if spec['kind']=='through' and field=='depth':
                            continue
                        p=detail_params(spec,True)
                        p[field]=value
                        invalids.append(dict(command='precise_feature_stack',action=dict(
                            action='edit_solid_detail',name=spec['name'],params=p)))
                    for mutation in ('crossing','outside','off_plane'):
                        points=ring(spec)
                        if mutation=='crossing':
                            points[1],points[2]=points[2],points[1]
                        elif mutation=='outside':
                            points=[[a+100*b for a,b in zip(point,spec['u'])] for point in points]
                        else:
                            points[0]=[a+.01*b for a,b in zip(points[0],normal(spec))]
                        invalids.append(dict(command='precise_feature_stack',action=dict(
                            action='edit_solid_detail',name=spec['name'],params=detail_params(spec),
                            profile=dict(points=points))))
                if case=='enclosure':
                    invalids.append(dict(command='precise_feature_stack',action=dict(action='edit_rim_chamfer',
                        name='rim',params=dict(width=1.,boundary='outer'))))
                before=native_snapshot(client,folder/'invalid-before.precise.json')
                for i,command in enumerate(invalids):
                    for mode in ('precise_apply','precise_prepare'):
                        # A valid earlier action cannot publish if a later action fails.
                        client.call(dict(command=mode,request_id=f'invalid-{i}-{mode}',expected_revision=revision,
                            commands=edit_commands(case,specs,False)+[command]),ok=False)
                        published_unchanged(before,native_snapshot(client,folder/f'invalid-{i}-{mode}.precise.json'))
                client.call(dict(command='precise_load',expected_revision=revision,path=str(folder/label/'detail.precise.json')))
                assert encoded(state)==encoded(native_snapshot(client,folder/'reopened.precise.json'))
                client.call(dict(command='precise_undo',expected_revision=2))
                assert without_allocator(mesh_bits(client.call(dict(command='precise_get_mesh'))['mesh']))==without_allocator(mesh_bits(states['baseline']['content']['mesh']))
                client.call(dict(command='precise_redo',expected_revision=3))
                assert without_allocator(mesh_bits(client.call(dict(command='precise_get_mesh'))['mesh']))==without_allocator(mesh_bits(state['content']['mesh']))
            if label=='returned':
                client.call(dict(command='precise_load',expected_revision=revision,path=str(folder/label/'detail.precise.json')))
                reopened=folder/'returned-reopened.precise.json'
                assert encoded(state)==encoded(native_snapshot(client,reopened))
                assert reopened.read_bytes()==(folder/label/'detail.precise.json').read_bytes()
        assert canonical_mesh(states['baseline']['content']['mesh'])==canonical_mesh(states['returned']['content']['mesh'])
        assert roles['baseline']==roles['returned'] and roles['baseline']!=roles['changed']
        sequence=request_sequence(client.records,folder)
        save(folder/'paired-request-sequence.json',sequence)
        report.update(status='passed',preview_discard_commit=True,replay=True,invalid_apply_and_prepare_atomic=True,
            native_reopen_and_continuation=True,undo_redo=True,baseline_return_exact_geometry_attributes_roles=True,
            immutable_source=True,original_constructor_combined_controls=case=='enclosure',detail_footprint_dimensions_and_placement_edited=True,
            returned_native_reopen_exact_bytes=True,all_stage_checkpoints_within_64_mib=True,
            combined_edits_use_single_regeneration_batch=case=='enclosure')
        return report,dict(meshes={k:mesh_bits(v['content']['mesh']) for k,v in states.items()},
                           outputs=roles,exports=exports,source=fixed_source,requests=sequence)
    except BaseException as error:
        report.update(status='failed',error=str(error) or type(error).__name__)
        raise
    finally:
        try:
            client.close()
        except BaseException as error:
            report.update(status='failed',shutdown_error=str(error) or type(error).__name__)
            raise
        finally:
            save(folder/'report.json',report)


def source_hashes():
    paths=subprocess.check_output(['git','ls-files','-co','--exclude-standard'],cwd=ROOT,text=True).splitlines()
    return {name:sha256(ROOT/name) for name in sorted(set(paths))
            if (name.startswith(('crates/','scripts/','docs/')) or name in
                ('Cargo.toml','Cargo.lock','rust-toolchain.toml')) and (ROOT/name).is_file()}


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    parser.add_argument('--case',choices=CASES,action='append',dest='cases')
    args=parser.parse_args()
    out=fresh_output(args.out)
    binary=args.binary.resolve()
    binary_hash=sha256(binary)
    manifests=frozen_fixtures()
    sources=source_hashes()
    save(out/'metadata.json',dict(binary_path=str(binary),binary_sha256=binary_hash,
        git_revision=subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip(),
        git_status=subprocess.check_output(['git','status','--short'],cwd=ROOT,text=True),
        invocation=sys.argv,mode=args.mode,cases=args.cases or list(CASES),
        source_sha256=sources,frozen_manifests=manifests,
        tolerance=TOLERANCE,optimization='paused',scope='bounded planar-disk precise solid details; original enclosure combined controls and detail footprints'))
    reports,results={},{}
    try:
        modes=['reference','gpu'] if args.mode=='both' else [args.mode]
        for mode in modes:
            reports[mode],results[mode]={},{}
            (out/mode).mkdir()
        with ThreadPoolExecutor(max_workers=len(modes)) as pool:
            for case in args.cases or CASES:
                pending={mode:pool.submit(run_case,binary,out/mode/case,mode=='reference',case) for mode in modes}
                errors=[]
                for mode,job in pending.items():
                    try:
                        reports[mode][case],results[mode][case]=job.result()
                        print(mode+' '+case+': passed',flush=True)
                    except BaseException as error:
                        errors.append(error)
                if errors:
                    raise errors[0]
        paired=args.mode=='both'
        if paired:
            assert results['reference']==results['gpu'],'CPU/GPU meshes/attributes/roles/source/GLBs/requests differ'
        assert sha256(binary)==binary_hash and source_hashes()==sources
        assert frozen_fixtures()==manifests
        save(out/'summary.json',dict(status='passed',acceptance_complete=True,
            exact_cpu_gpu_mesh_outputs_source_glb_requests=paired,frozen_hashes_verified=True,reports=reports))
    except BaseException as error:
        save(out/'summary.json',dict(status='failed',acceptance_complete=False,error=str(error) or type(error).__name__,completed=reports))
        raise


if __name__=='__main__':
    main()
