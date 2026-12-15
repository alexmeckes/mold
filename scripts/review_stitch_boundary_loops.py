#!/usr/bin/env python3
"""Untimed anchored fine-collar attachment and editable ordinary recovery proof.

Physical pairing/corner motion, source preservation, closed incidence and volume
are checked independently of kernel planners. The frozen primary is the later
published duct. No inferred correspondence, tolerance adjustment or fallback.
"""
import argparse
import collections
import copy
from fractions import Fraction
import json
import math
from pathlib import Path
import struct

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from review_edge_path_sweep import TrackedClient, refs, scalar
from review_cap_boundary_region import volume
from mesh_kernel import Client, KernelError

FIXTURE=ROOT/'docs/examples/stitch-boundary-loops/program.json'
PROFILE=[[-1,-.5],[.75,-.5],[1,.125],[.25,.75],[-.75,.5]]


def expected_volume(collar,swell):
    c=Fraction(collar);s=Fraction(swell)
    return float(Fraction(15,8)*(Fraction(9,8)+c+(Fraction(3,4)-c)*(1+s+s*s)/3+Fraction(3,8)))


def measure(client,collar,swell):
    mesh=client.call(dict(command='get_mesh'))['mesh'];stats=client.inspect()['mesh']
    assert (len(mesh['vertices']),len(mesh['edges']),len(mesh['faces']))==(30,55,27)
    assert stats['triangles']==56 and stats['components']==1 and stats['boundary_edges']==0 and stats['euler_characteristic']==2
    incidence=collections.Counter()
    for f in mesh['faces'].values():
        ring=f['vertices'];incidence.update(tuple(sorted((a,b))) for a,b in zip(ring,ring[1:]+ring[:1]))
    assert set(incidence.values())=={2}
    actual_volume=volume(mesh);expected=expected_volume(collar,swell)
    assert abs(actual_volume-expected)<1e-12
    seam=refs(client,'joined.vertices.seam','vertex',5)
    assert [mesh['vertices'][str(v)] for v in seam]==[[*PROFILE[i],1] for i in [0,4,3,2,1]]
    assert seam[0]==refs(client,'duct.vertices.group_start','vertex',1)[0]
    assert set(seam)==set(refs(client,'duct.vertices.group_seam','vertex',5))
    edges=refs(client,'joined.edges.seam','edge',5)
    assert [mesh['edges'][str(e)]['vertices'] for e in edges]==[sorted([a,b]) for a,b in zip(seam,seam[1:]+seam[:1])]
    for role,n in [('primary',5),('moving',5),('faces',10)]:refs(client,'joined.'+role,'face',n)
    controls=dict(collar_length=collar,bellows_scale=swell,max_displacement=.125)
    source=json.loads(FIXTURE.read_text());survivors=[];motions=[]
    for step in source['steps'][:2]:
        params=step['action']['params'];points=[[scalar(v,controls) for v in p] for p in params['positions']]
        survivors.extend(points[5:] if step['name']=='bellows' else points)
        for face_id,indices in zip(refs(client,step['name']+'.faces','face',len(params['faces'])),params['faces']):
            face=mesh['faces'][str(face_id)];expected_points=[]
            for i in indices:
                point=points[i][:]
                if step['name']=='bellows' and i<5:
                    point[2]=1;motions.append(math.dist(points[i],point))
                expected_points.append(point)
            assert [mesh['vertices'][str(v)] for v in face['vertices']]==expected_points
            assert face['corner_uvs']==[[0,0]]*len(indices) and face['material']==params['material'] and face.get('shading','flat')=='flat'
    assert collections.Counter(map(tuple,mesh['vertices'].values()))==collections.Counter(map(tuple,survivors))
    assert len(motions)==10 and set(motions)=={.125}
    return mesh,dict(collar_length=collar,bellows_scale=swell,vertices=30,edges=55,faces=27,physical_triangles=56,
        components=1,boundary_edges=0,euler_characteristic=2,independent_volume=actual_volume,expected_volume=expected,
        moved_corner_occurrences=10,retired_moving_vertices=5,actual_corner_displacement=.125,
        primary_coordinate_seam_exact=True,source_winding_and_corner_fields_preserved=True)


def selected(client,target):
    result=client.resolve_target(target)
    return [row['entity'] for row in result['candidates']]


def selection_proof(binary,folder,reference,program):
    folder.mkdir();client=TrackedClient(binary,folder,reference)
    try:
        source=copy.deepcopy(program);source['steps']=source['steps'][:2]
        client.apply([dict(command='define_program',program=source),dict(command='bake_program')],request_id='published-components')
        before=client.call(dict(command='get_mesh'))['mesh'];assert (len(before['vertices']),len(before['edges']),len(before['faces']))==(35,60,27)
        edit=program['steps'][2]['action'];op=edit['operation'];primary_edges=selected(client,edit['target']);moving_edges=selected(client,op['moving'])
        primary=refs(client,'duct.vertices.group_seam','vertex',5);moving=refs(client,'bellows.vertices.group_seam','vertex',5)
        # Existing global weld rejects this actual narrow-collar source atomically.
        both=dict(source=dict(kind='union',targets=[dict(source=dict(kind='output',step=step,role='faces'),entity_kind='face',min_count=n,max_count=n) for step,n in [('bellows',21),('duct',6)]]),entity_kind='face',min_count=27,max_count=27)
        revision=client.revision
        try:client.apply([dict(command='apply_to_target',target=both,operation=dict(kind='game',edit=dict(kind='weld',tolerance=.125)))],request_id='legacy-global-weld')
        except KernelError as error:assert 'weld only joins boundary vertices' in json.dumps(error.response)
        else:raise AssertionError('legacy collar limitation changed')
        assert client.revision==revision;assert_polymesh_f32_exact(before,client.call(dict(command='get_mesh'))['mesh'])
        commands=[]
        for name,target in [('moving',op['moving']),('primary_start',op['params']['primary_start']),('moving_start',op['params']['moving_start'])]:
            commands.append(dict(command='set_selection',name=name,selection=dict(entities=selected(client,target))))
        commands.append(dict(command='apply_to_target',target=edit['target'],operation=dict(kind='stitch_boundary_loops',moving='moving',params=dict(primary_start='primary_start',moving_start='moving_start',max_displacement=.125)),output_prefix='joined'))
        pending=client.prepare(commands,request_id='stitch-existing',detail='compact')
        assert pending.result['preview']==dict(vertices=30,edges=55,faces=27)
        assert_polymesh_f32_exact(before,client.call(dict(command='get_mesh'))['mesh']);pending.commit()
        after,_=measure(client,.0625,1.125)
        mapping={v:next(q for q in primary if before['vertices'][str(q)][:2]==before['vertices'][str(v)][:2]) for v in moving}
        expected=copy.deepcopy(before)
        for v in moving:del expected['vertices'][str(v)]
        for row in moving_edges:del expected['edges'][str(row['id'])]
        for f in expected['faces'].values():f['vertices']=[mapping.get(v,v) for v in f['vertices']]
        for edge in expected['edges'].values():
            edge['vertices'] = [mapping.get(v, v) for v in edge['vertices']]
        assert_polymesh_f32_exact(expected,after)
        assert set(refs(client,'joined.edges.seam','edge',5))=={r['id'] for r in primary_edges}
        return dict(retained_primary_ids_and_bits=True,only_five_moving_vertices_and_edges_retired=True,
            every_face_corner_and_edge_policy_preserved=True,next_id_unchanged=True,legacy_rejection_atomic=True,private_preview=True)
    finally:
        (folder/'stderr.log').write_text(client.stderr_tail());client.close();client.trace.close()


def reject_old(binary,path,command):
    if binary is None:return None
    with Client(binary,reference=True) as client:
        try:client.call(dict(command=command,expected_revision=0,path=str(path)))
        except KernelError as error:
            diagnostic=str(error.response.get('error',''))
            if 'unknown variant `stitch_boundary_loops`' in diagnostic:
                reason='unknown stitch_boundary_loops operation'
            else:
                assert 'stitch_boundary_loops_v1' in diagnostic,error.response
                reason='unsupported stitch_boundary_loops_v1 capability'
            assert error.response['revision']==0,error.response
            return dict(reason=reason,revision=0)
        raise AssertionError('old reader accepted anchored stitch history')


def asset_recovery(binary,folder,reference,program,old_reader):
    with Client(binary,reference=reference) as client:
        client.call(dict(command='asset_begin',expected_revision=0))
        client.call(dict(command='asset_apply',expected_revision=0,request_id='part',commands=[dict(command='define_part',name='collar',program=program)]))
        client.call(dict(command='asset_apply',expected_revision=1,request_id='shape',commands=[dict(command='edit_part',part='collar',commands=[dict(command='set_parameters',values=dict(collar_length=.03125,bellows_scale=1.1875))])]))
        before=client.call(dict(command='asset_get_mesh',part='collar'))['mesh'];assert abs(volume(before)-expected_volume(.03125,1.1875))<1e-12
        path=folder/'collar.asset.native.json';client.call(dict(command='asset_save',path=str(path)))
    with Client(binary,reference=reference) as client:
        client.call(dict(command='asset_load',expected_revision=0,path=str(path)))
        assert_polymesh_f32_exact(before,client.call(dict(command='asset_get_mesh',part='collar'))['mesh'])
    return dict(native_reopen_exact=True,old_reader_rejected=reject_old(old_reader,path,'asset_load'))


def run(binary,folder,reference,old_reader):
    folder.mkdir();client=TrackedClient(binary,folder,reference)
    try:
        caps=client.call(dict(command='capabilities'))
        if reference:assert caps['backend']=='explicit-reference'
        else:assert caps['backend']!='explicit-reference' and caps.get('adapter') is not None
        program=json.loads(FIXTURE.read_text());client.apply([dict(command='define_program',program=program)],request_id='collar')
        first,baseline=measure(client,.0625,1.125);write_json(folder/'baseline.mesh.json',first)
        changes=[dict(command='set_parameters',values=dict(collar_length=.03125,bellows_scale=1.1875))]
        with client.prepare(changes,request_id='private-shape',detail='compact') as pending:
            assert pending.result['preview']==dict(vertices=30,edges=55,faces=27) and pending.result['base_revision']==client.revision
            assert_polymesh_f32_exact(first,client.call(dict(command='get_mesh'))['mesh'])
        pending=client.prepare(changes,request_id='shape',detail='compact');pending.commit()
        second,edited=measure(client,.03125,1.1875);write_json(folder/'edited.mesh.json',second)
        replay=client.call(dict(command='apply',expected_revision=pending.result['base_revision'],commands=changes,request_id='shape',detail='compact'));assert replay['receipt']['replayed'] is True
        assert_polymesh_f32_exact(second,client.call(dict(command='get_mesh'))['mesh'])
        below=math.nextafter(.125,0);assert struct.pack('<f',below)==struct.pack('<f',.125)
        revision=client.revision
        try:client.apply([dict(command='set_parameters',values=dict(max_displacement=below))],request_id='unrounded-bound')
        except KernelError as error:assert 'max_displacement' in json.dumps(error.response)
        else:raise AssertionError('authored f64 bound was rounded to a passing f32')
        assert client.revision==revision;assert_polymesh_f32_exact(second,client.call(dict(command='get_mesh'))['mesh'])
        client.call(dict(command='undo',expected_revision=client.revision));measure(client,.0625,1.125)
        client.call(dict(command='redo',expected_revision=client.revision));measure(client,.03125,1.1875)
        path=folder/'collar.native.json';client.call(dict(command='save',path=str(path)))
        with Client(binary,reference=reference) as reopened:
            reopened.call(dict(command='load',expected_revision=0,path=str(path)));actual,_=measure(reopened,.03125,1.1875);assert_polymesh_f32_exact(second,actual)
        report=dict(backend=caps['backend'],adapter=caps.get('adapter'),poses=[baseline,edited],preview_discard=True,
            replay=True,unrounded_f64_rejection_atomic=True,undo_redo=True,native_reopen_exact=True,old_reader_rejected=reject_old(old_reader,path,'load'))
    finally:
        (folder/'stderr.log').write_text(client.stderr_tail());client.close();client.trace.close()
    report['published_selection']=selection_proof(binary,folder/'published-selection',reference,program)
    report['asset']=asset_recovery(binary,folder,reference,program,old_reader)
    return report,[first,second]


def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both');parser.add_argument('--old-reader',type=Path);parser.add_argument('--out',type=Path,required=True)
    args=parser.parse_args();binary=args.binary.resolve();out=args.out.resolve();out.mkdir(parents=True,exist_ok=False)
    report=dict(status='running',binary_sha256=digest(binary),fixture_sha256=digest(FIXTURE),scope='ordinary anchored retained fine-collar stitch; CPU topology and unchanged validation; no performance claim',executors={});meshes={}
    try:
        for reference in ([True,False] if args.mode=='both' else [args.mode=='reference']):
            name='reference' if reference else 'gpu';report['executors'][name],meshes[name]=run(binary,out/name,reference,args.old_reader)
        if args.mode=='both':report['cpu_gpu_pairs']=[assert_polymesh_f32_exact(a,b) for a,b in zip(meshes['reference'],meshes['gpu'])]
        report['status']='passed'
    except BaseException as error:report.update(status='failed',error=repr(error));raise
    finally:write_json(out/'report.json',report)
    print(out/'report.json')

if __name__=='__main__':main()
