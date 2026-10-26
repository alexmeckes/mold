#!/usr/bin/env python3
"""Independent frozen planar-offset region, topology, field and recovery verifier."""
import argparse
import copy
import json
import math
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from verify_core_primitive_composition import build, sha256
from verify_connected_bevels import canonical_mesh

FIXTURES = ROOT/'docs/examples/planar-offset-modeling'


def loops(face):
    starts = [0] + face.get('hole_starts', []) + [len(face['vertices'])]
    return [face['vertices'][a:b] for a, b in zip(starts, starts[1:])]


def signed_area(points):
    return sum(a[0]*b[1]-b[0]*a[1] for a,b in zip(points, points[1:]+points[:1]))/2


def audit(mesh):
    """Integrate every oriented loop; holed faces contribute Euler weight 1-h."""
    vertices, faces, edges = (mesh[k] for k in ('vertices','faces','edges'))
    incidence, graph, volume, area = {}, {v:set() for v in vertices}, 0., 0.
    for face in faces.values():
        assert len(face['corner_uvs']) == len(face['vertices'])
        # A polygonal region connects its hole rings through its interior.
        anchor = str(face['vertices'][0])
        for ring in loops(face)[1:]:
            other = str(ring[0]); graph[anchor].add(other); graph[other].add(anchor)
        for ring in loops(face):
            ids = [str(v) for v in ring]
            assert len(ids) >= 3 and len(set(ids)) == len(ids)
            points = [vertices[v] for v in ids]
            assert all(math.isfinite(x) for p in points for x in p)
            area += signed_area(points)
            for a,b in zip(ids,ids[1:]+ids[:1]):
                incidence.setdefault(tuple(sorted((a,b))),[]).append((a,b))
                graph[a].add(b); graph[b].add(a)
            a=points[0]
            for b,c in zip(points[1:-1],points[2:]):
                volume += (a[0]*(b[1]*c[2]-b[2]*c[1])+a[1]*(b[2]*c[0]-b[0]*c[2])+a[2]*(b[0]*c[1]-b[1]*c[0]))/6
    assert set(incidence) == {tuple(sorted(str(v) for v in e['vertices'])) for e in edges.values()}
    assert all(len(uses) in (1,2) for uses in incidence.values())
    assert all(u[0] == u[1][::-1] for u in incidence.values() if len(u)==2)
    components, seen = 0,set()
    for v in graph:
        if v in seen: continue
        components += 1; todo=[v]
        while todo:
            k=todo.pop()
            if k not in seen: seen.add(k);todo.extend(graph[k]-seen)
    boundary = [u[0] for u in incidence.values() if len(u)==1]
    outgoing={}
    for a,b in boundary:
        assert a not in outgoing
        outgoing[a]=b
    assert set(outgoing)==set(outgoing.values())
    boundary_loops,seen=0,set()
    for a in outgoing:
        if a in seen:continue
        boundary_loops+=1;k=a
        while k not in seen:seen.add(k);k=outgoing[k]
        assert k==a
    return dict(counts=[len(vertices),len(edges),len(faces)],components=components,
                boundary_loops=boundary_loops,boundary_edges=len(boundary),
                euler_characteristic=len(vertices)-len(edges)+sum(1-len(f.get('hole_starts',[])) for f in faces.values()),
                projected_signed_area=area,signed_volume=volume)


def compare_points(mesh, expected, tolerance=2e-6):
    remaining=list(mesh['vertices'].values());worst=0.
    assert len(remaining)==len(expected),(len(remaining),len(expected))
    for p in expected:
        error,index=min((max(abs(a-b) for a,b in zip(p,q)),i) for i,q in enumerate(remaining))
        assert error<=tolerance,(p,error,tolerance)
        worst=max(worst,error);remaining.pop(index)
    return worst


def square_points(join,d=.5,segments=4):
    """Authored 4x4 square: explicit circular corner samples, no engine planner."""
    if join=='miter':return [[x,y,0.] for x,y in [(-d,-d),(4+d,-d),(4+d,4+d),(-d,4+d)]]
    points=[]
    for x,y,start in [(0,0,math.pi),(4,0,1.5*math.pi),(4,4,0),(0,4,.5*math.pi)]:
        n=segments if join=='round' else 1
        for k in range(n+1):
            angle=start+k*math.pi/(2*n)
            points.append([x+d*math.cos(angle),y+d*math.sin(angle),0.])
    return points


def armor_points(width):
    outer=[[0,0],[8,0],[8,4],[6,4],[6,6],[0,6]]
    inner=[[width,width],[8-width,width],[8-width,4-width],[6-width,4-width],[6-width,6-width],[width,6-width]]
    slot=[[2,2],[2,3],[4,3],[4,2]]
    expanded=[[2-width,2-width],[2-width,3+width],[4+width,3+width],[4+width,2-width]]
    return [[x,y,0.] for ring in (outer,inner,slot,expanded) for x,y in ring]


def fields(mesh):
    assert all(f['material']==3 for f in mesh['faces'].values())
    for channel in ('colors','uv1'):
        assert set(mesh['game_attributes'][channel])==set(mesh['faces'])
        for key,samples in mesh['game_attributes'][channel].items():
            assert len(samples)==len(mesh['faces'][key]['vertices'])
            assert all(math.isfinite(x) for sample in samples for x in sample)
            if channel=='colors':assert all(p==[.25,.5,.75,1.] for p in samples)


def armor_gate(mesh,width,height=None):
    report=audit(mesh);assert report['components']==2,report
    points=armor_points(width)
    if height is None:
        assert report['boundary_loops']==4 and report['euler_characteristic']==0,report
        assert abs(report['projected_signed_area']-34*width)<2e-6,report
        report['maximum_position_error']=compare_points(mesh,points)
        # Generated planar charts are audited before extrusion's sidewall charts.
        for key,face in mesh['faces'].items():
            for channel in (face['corner_uvs'],mesh['game_attributes']['uv1'][key]):
                assert all(max(abs(a-b) for a,b in zip(uv,mesh['vertices'][str(v)][:2]))<2e-6 for v,uv in zip(face['vertices'],channel))
    else:
        assert report['boundary_edges']==0 and report['euler_characteristic']==0,report
        assert abs(report['signed_volume']-34*width*height)<2e-6,report
        report['maximum_position_error']=compare_points(mesh,points+[[x,y,height] for x,y,_ in points])
    fields(mesh)
    return report


def program_for(outer,params,kind='profile_offset_joined'):
    return dict(version=1,parameters={},steps=[dict(name='base',action=dict(kind='profile',outer=dict(kind='polygon',points=outer),holes=[])),dict(name='offset',action=dict(kind='edit',target=dict(source=dict(kind='output',step='base',role='faces'),entity_kind='face',min_count=1,max_count=1),operation=dict(kind=kind,params=params)))])


def recovery(client,folder,fixture,baseline):
    path=folder/'editable.native.json';client.call(dict(command='save',path=str(path)))
    change=dict(command='apply',request_id='regenerate',expected_revision=1,commands=[dict(command='set_parameters',values=fixture['changed_parameters'])])
    preview=client.call(dict(change,command='prepare'))
    assert client.call(dict(command='get_mesh'))['mesh']==baseline
    client.call(dict(command='discard',token=preview['token']))
    client.call(change);changed=client.call(dict(command='get_mesh'))['mesh']
    armor_gate(changed,.375,.5)
    assert client.call(change)['receipt']['replayed']
    rejected=client.call(dict(command='apply',request_id='bad',expected_revision=2,commands=[dict(command='set_parameters',values=dict(inner_distance=-999))]),ok=False)
    assert rejected['revision']==2 and client.call(dict(command='get_mesh'))['mesh']==changed
    client.call(dict(command='undo',expected_revision=2));assert client.call(dict(command='get_mesh'))['mesh']==baseline
    client.call(dict(command='redo',expected_revision=3));assert client.call(dict(command='get_mesh'))['mesh']==changed
    client.call(dict(command='load',expected_revision=4,path=str(path)));client.call(change)
    assert canonical_mesh(client.call(dict(command='get_mesh'))['mesh'])==canonical_mesh(changed)
    save(folder/'regenerated.mesh.json',changed)
    return changed,dict(preview_discard=True,replay=True,invalid_parameter_atomic=True,undo_redo=True,native_continuation=True)


def run(binary,folder,reference,manifest):
    folder.mkdir();meshes={};reports={};fixture=json.loads((FIXTURES/'armor-trim.json').read_text())
    # Exact band prefix, regenerated band and complete editable assembly.
    for stage,width,count in [('band',.25,5),('changed-band',.375,5),('solid',.25,7)]:
        out=folder/stage;out.mkdir();client=Client(binary,out,reference,response_timeout=120)
        try:
            caps=client.call(dict(command='capabilities'))
            assert (caps['backend']=='explicit-reference')==reference
            if not reference:assert caps['adapter']
            for name in ('profile_offset_joined','profile_offset_band','extrude_profile'):
                client.call(dict(command='describe_operation',operation=name))
            program=copy.deepcopy(fixture['program']);program['steps']=program['steps'][:count]
            program['parameters']['inner_distance']['value']=-width
            request=build(program);preview=client.call(dict(request,command='prepare'))
            assert not client.call(dict(command='get_mesh'))['mesh']['faces']
            client.call(dict(command='commit',token=preview['token']))
            assert client.call(request)['receipt']['replayed']
            mesh=client.call(dict(command='get_mesh'))['mesh'];save(out/'mesh.json',mesh)
            reports[stage]=armor_gate(mesh,width,.5 if stage=='solid' else None);meshes[stage]=mesh
            if stage=='solid':
                changed,report=recovery(client,out,fixture,mesh);meshes['regenerated']=changed;reports['recovery']=report
                client.call(dict(command='view',path=str(out/'viewer.html')))
                client.call(dict(command='export_glb',path=str(out/'model.glb')))
                glb=(out/'model.glb').read_bytes()
        finally:client.close()
    for width in (.25,.375):
        name='joined-'+str(width);out=folder/name;out.mkdir();client=Client(binary,out,reference)
        try:
            program=copy.deepcopy(fixture['program']);program['steps']=program['steps'][:5]
            program['parameters']['inner_distance']['value']=-width
            program['steps'][-1]['action']['operation']=dict(kind='profile_offset_joined',params=dict(distance=dict(parameter='inner_distance'),join=dict(kind='miter',limit=4)))
            client.call(build(program));mesh=client.call(dict(command='get_mesh'))['mesh']
            save(out/'mesh.json',mesh);report=audit(mesh);fields(mesh)
            assert report['components']==1 and report['boundary_loops']==2 and report['euler_characteristic']==0,report
            assert abs(report['projected_signed_area']-(42-34*width))<2e-6,report
            p=armor_points(width)
            report['maximum_position_error']=compare_points(mesh,p[6:12]+p[16:20])
            reports[name]=report;meshes[name]=mesh
        finally:client.close()
    for join in ('miter','bevel','round'):
        name='square-'+join;out=folder/name;out.mkdir();client=Client(binary,out,reference)
        try:
            join_params=dict(kind=join)
            if join=='miter':join_params['limit']=4
            if join=='round':join_params['segments']=4
            client.call(build(program_for(manifest['controls']['square']['outer'],dict(distance=.5,join=join_params))))
            mesh=client.call(dict(command='get_mesh'))['mesh'];save(out/'mesh.json',mesh)
            report=audit(mesh);assert report['components']==1 and report['boundary_loops']==1
            expected_area={'miter':25.,'bevel':24.5,'round':24+2*4*.5**2*math.sin(math.pi/8)}[join]
            assert abs(report['projected_signed_area']-expected_area)<2e-6,report
            report['maximum_position_error']=compare_points(mesh,square_points(join))
            reports[name]=report;meshes[name]=mesh
        finally:client.close()
    for name in ('split','vanished'):
        control=manifest['controls'][name];out=folder/name;out.mkdir();client=Client(binary,out,reference)
        try:
            client.call(build(program_for(control['outer'],dict(distance=control['distance'],join=dict(kind='miter',limit=4)))))
            mesh=client.call(dict(command='get_mesh'))['mesh'];save(out/'mesh.json',mesh)
            if name=='split':
                report=audit(mesh);assert report['components']==2 and report['boundary_loops']==2
                assert abs(report['projected_signed_area']-4.5)<2e-6
                report['maximum_position_error']=compare_points(mesh,[[x,y,0.] for ring in control['regions'] for x,y in ring])
            else:
                assert not mesh['vertices'] and not mesh['faces'] and not mesh['edges']
                report=dict(vanished=True)
            reports[name]=report;meshes[name]=mesh
        finally:client.close()
    return dict(status='passed',backend=caps['backend'],adapter=caps['adapter'],stages=reports),meshes,glb


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    parser.add_argument('--baseline',action='store_true');args=parser.parse_args()
    output=fresh_output(args.out);binary=args.binary.resolve();binary_hash=sha256(binary)
    manifest=json.loads((FIXTURES/'manifest.json').read_text())
    for name,expected in manifest['fixtures'].items():assert sha256(FIXTURES/(name+'.json'))==expected['sha256']
    save(output/'frozen-manifest.json',manifest);results={};reports={}
    for mode in (['reference','gpu'] if args.mode=='both' else [args.mode]):
        try:reports[mode],meshes,glb=run(binary,output/mode,mode=='reference',manifest);results[mode]=(meshes,glb)
        except (AssertionError,RuntimeError,TimeoutError) as error:
            reports[mode]=dict(status='failed',error=str(error))
            save(output/'failure.json',dict(mode=mode,error=str(error)))
            if not args.baseline:raise
        print(mode+': '+reports[mode]['status'],flush=True)
    equality=args.mode=='both' and not args.baseline
    if equality:assert results['reference']==results['gpu']
    assert sha256(binary)==binary_hash
    for name,expected in manifest['fixtures'].items():assert sha256(FIXTURES/(name+'.json'))==expected['sha256']
    save(output/'summary.json',dict(status='baseline-recorded' if args.baseline else 'passed',acceptance_complete=not args.baseline,binary_sha256=binary_hash,driver_sha256=sha256(Path(__file__)),exact_stage_mesh_and_glb_equality=equality,reports=reports))


if __name__=='__main__':main()
