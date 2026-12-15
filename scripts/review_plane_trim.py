#!/usr/bin/env python3
"""Untimed attributed ordinary plane trim and source-preserving recovery proof.

Rational targets are independently intersected from the fixture's declared
physical triangles. Published f32 coordinates are decoded as f32 for exact
L-infinity comparison; authored plane/error controls are never narrowed.
"""
import argparse
import collections
import copy
from fractions import Fraction as Q
import json
import math
from pathlib import Path
import struct

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from review_edge_path_sweep import TrackedClient, refs, scalar
from mesh_kernel import Client, KernelError

FIXTURE=ROOT/'docs/examples/plane-trim/program.json'


def f32(value):
    """Decode a published binary32 leaf; never apply this to a control/target."""
    return struct.unpack('<f',struct.pack('<f',value))[0]


def point(value):
    return tuple(Q(f32(x)) for x in value)


def source_data(source_height):
    program=json.loads(FIXTURE.read_text())
    source=program['steps'][0]['action']['params']
    controls={name:p['value'] for name,p in program['parameters'].items()}
    controls['height']=source_height
    points=[tuple(Q(scalar(v,controls)) for v in p) for p in source['positions']]
    assert set(source['face_groups']['quads'])=={i for i,f in enumerate(source['faces']) if len(f)==4}
    triangles=[]
    for face in source['faces']:
        triangles.extend([[face[0],face[1],face[2]],[face[0],face[2],face[3]]] if len(face)==4 else [face])
    assert len(triangles)==68
    return source,points,triangles


def expected(source_height,H,sx=.125,sy=.0625):
    source,points,triangles=source_data(source_height);H=Q(H);sx=Q(sx);sy=Q(sy)
    signed=[p[2]-H-sx*p[0]-sy*p[1] for p in points]
    assert all(s!=0 for s in signed)
    targets=set()
    for triangle in triangles:
        for a,b in zip(triangle,triangle[1:]+triangle[:1]):
            if signed[a]*signed[b]<0:
                t=signed[a]/(signed[a]-signed[b])
                targets.add(tuple(points[a][k]+t*(points[b][k]-points[a][k]) for k in range(3)))
    assert len(targets)==34
    area=mx=my=Q(0)
    for face in source['faces']:
        if not all(points[i][2]==0 for i in face):continue
        for a,b in zip(face,face[1:]+face[:1]):
            x,y,_=points[a];u,v,_=points[b];cross=x*v-u*y
            area-=cross/2;mx-=(x+u)*cross/6;my-=(y+v)*cross/6
    assert (area,mx,my)==(Q(59,8),Q(-11,48),Q(5,48))
    return targets,{p for p,s in zip(points,signed) if s<0},area*H+mx*sx+my*sy


def physical_volume(mesh):
    total=Q(0)
    for face in mesh['faces'].values():
        vs=[point(mesh['vertices'][str(v)]) for v in face['vertices']]
        assert len(vs) in (3,4) and not face.get('hole_starts')
        if len(vs)==3:ts=[(0,1,2)]
        elif face.get('quad_diagonal')=='one_three':ts=[(0,1,3),(1,2,3)]
        else:
            assert face.get('quad_diagonal')=='zero_two'
            ts=[(0,1,2),(0,2,3)]
        for t in ts:
            a,b,c=[vs[i] for i in t]
            total+=sum(a[k]*(b[(k+1)%3]*c[(k+2)%3]-b[(k+2)%3]*c[(k+1)%3]) for k in range(3))/6
    return total


def measure(client,source_height,H):
    mesh=client.call(dict(command='get_mesh'))['mesh'];stats=client.inspect()['mesh']
    assert (len(mesh['vertices']),len(mesh['edges']),len(mesh['faces']))==(51,146,95)
    assert stats['triangles']==102 and stats['boundary_edges']==0 and stats['components']==1 and stats['euler_characteristic']==0
    incidence=collections.Counter()
    for face in mesh['faces'].values():
        ring=face['vertices'];incidence.update(tuple(sorted((a,b))) for a,b in zip(ring,ring[1:]+ring[:1]))
    assert set(incidence.values())=={2}
    targets,kept,expected_volume=expected(source_height,H)
    created=refs(client,'trim.vertices.created','vertex',34);bound=Q(1e-7);remaining=set(targets);errors=[]
    for v in created:
        actual=point(mesh['vertices'][str(v)])
        matching=[target for target in remaining if max(abs(a-b) for a,b in zip(actual,target))<=bound]
        assert len(matching)==1,(v,actual,matching)
        target=matching[0];remaining.remove(target)
        errors.append(max(abs(a-b) for a,b in zip(actual,target)))
    assert not remaining and max(errors)<=bound
    assert {point(p) for v,p in mesh['vertices'].items() if int(v) not in set(created)}==kept
    actual_volume=physical_volume(mesh);assert abs(actual_volume-expected_volume)<Q(2e-6)
    caps=set(refs(client,'trim.caps','face',34))
    for role in ('faces', 'negative'):
        refs(client, 'trim.' + role, 'face', 95)
    outputs = client.inspect()['outputs']
    for role in ('positive', 'walls', 'untouched'):
        assert outputs['trim.' + role]['entities'] == [], role
    attrs=mesh['game_attributes'];assert len(attrs['uv1'])==len(attrs['colors'])==95
    assert sum(f.get('quad_diagonal') is not None for f in mesh['faces'].values())==7
    for fid,face in mesh['faces'].items():
        assert attrs['colors'][fid]==[[.25,.5,.75,1]]*len(face['vertices'])
        if int(fid) in caps:
            assert face['material']==9 and face.get('shading','flat')=='flat' and len(face['vertices'])==3
            assert sorted(face['corner_uvs'])==[[0,0],[0,1],[1,0]]
            assert attrs['uv1'][fid]==face['corner_uvs']
        else:
            assert face['material']==3 and face['corner_uvs']==[[0,0]]*len(face['vertices'])
            for v,uv in zip(face['vertices'],attrs['uv1'][fid]):
                p=mesh['vertices'][str(v)]
                assert [struct.pack('<f',x) for x in uv]==[struct.pack('<f',x) for x in p[:2]]
    return mesh,dict(source_height=source_height,plane_height=H,vertices=51,edges=146,faces=95,
        physical_triangles=102,cap_triangles=34,created_vertices=34,euler_characteristic=0,
        exact_expected_volume=str(expected_volume),actual_physical_f32_volume=float(actual_volume),
        volume_error=float(abs(actual_volume-expected_volume)),volume_error_bound=2e-6,
        authored_linf_error=1e-7,max_actual_linf_error=float(max(errors)),
        exact_error_fraction=str(max(errors)),rational_target_bijection=True,
        varying_uv1_interpolated=True,rgba_and_cap_charts_checked=True)


def reject_old(binary,path,command):
    if binary is None:return None
    with Client(binary,reference=True) as client:
        try:client.call(dict(command=command,expected_revision=0,path=str(path)))
        except KernelError as error:
            text=str(error.response.get('error',''))
            if 'unknown variant `plane_trim`' in text:reason='unknown plane_trim operation'
            else:
                assert 'plane_trim_v1' in text,error.response
                reason='unsupported plane_trim_v1 capability'
            assert error.response['revision']==0,error.response
            return dict(reason=reason,revision=0)
        raise AssertionError('old reader accepted ordinary f64 trim history')


def source_preservation(binary,folder,reference,program):
    folder.mkdir();client=TrackedClient(binary,folder,reference)
    try:
        source=copy.deepcopy(program);source['steps']=source['steps'][:4]
        client.apply([dict(command='define_program',program=source),dict(command='bake_program')],request_id='source')
        before=client.call(dict(command='get_mesh'))['mesh'];faces=refs(client,'housing.faces','face',37)
        def coordinates(face):return [before['vertices'][str(v)] for v in face['vertices']]
        wall=next(int(f) for f,row in before['faces'].items() if len(row['vertices'])==4 and all(p[0]==-2 for p in coordinates(row)) and {p[1] for p in coordinates(row)}=={-1,-.25})
        bottom=next(int(f) for f,row in before['faces'].items() if len(row['vertices'])==4 and all(p[2]==0 for p in coordinates(row)))
        edge=next(int(e) for e,row in before['edges'].items() if all(before['vertices'][str(v)][:2]==[-2,-1] for v in row['vertices']) and {before['vertices'][str(v)][2] for v in row['vertices']}=={0,2})
        kept=next(v for v in before['edges'][str(edge)]['vertices'] if before['vertices'][str(v)][2]==0)
        commands=[dict(command='set_selection',name='housing',selection=dict(entities=[dict(kind='face',id=f) for f in faces]))]
        for name,kind,entity in [('wall','face',wall),('bottom','face',bottom),('marked_edge','edge',edge)]:
            commands.append(dict(command='set_selection',name=name,selection=dict(entities=[dict(kind=kind,id=entity)])))
        commands.append(dict(command='operation',operation=dict(kind='set_edge_attributes',parameters=dict(edges=[edge],seam=True,crease=.375))))
        commands.append(dict(command='apply_to_selection',name='housing',operation=dict(kind='plane_trim',params=dict(plane=dict(origin=[0,0,1],normal=[-.125,-.0625,1]),keep='negative',cap=True,material=9,max_rounding_error=1e-7)),output_prefix='trim'))
        client.apply(commands,request_id='selected-trim')
        after,_=measure(client,2,1)
        vertices={v for v,p in before['vertices'].items() if p[2]==0}
        fids={f for f,row in before['faces'].items() if all(str(v) in vertices for v in row['vertices'])}
        eids={e for e,row in before['edges'].items() if all(str(v) in vertices for v in row['vertices'])}
        def subset(mesh):
            result=dict(vertices={v:mesh['vertices'][v] for v in vertices},faces={f:mesh['faces'][f] for f in fids},
                edges={e:mesh['edges'][e] for e in eids},next_id=before['next_id'])
            result['game_attributes']={channel:{f:rows[f] for f in fids if f in rows}
                for channel,rows in mesh['game_attributes'].items()}
            return result
        # Preserve endpoint order exactly, as well as face records and f32 bits.
        assert_polymesh_f32_exact(subset(before),subset(after))
        assert refs(client,'bottom','face',1)==[bottom]
        children=refs(client,'wall','face',3);cap_ids=set(refs(client,'trim.caps','face',34))
        assert not cap_ids.intersection(children)
        assert len(refs(client,'housing.faces','face',61))==61
        child,=refs(client,'marked_edge','edge',1);record=after['edges'][str(child)]
        assert kept in record['vertices'] and record['seam'] and record['crease']==.375
        tip=next(v for v in record['vertices'] if v!=kept)
        assert after['vertices'][str(tip)]==[-2,-1,.6875]
        return dict(whole_uncut_vertex_face_edge_ids_and_records_exact=True,
            retained_quad_diagonals_and_optional_fields_exact=True,cut_face_names_fan_out_without_caps=True,annotated_edge_kept_portion=True)
    finally:
        (folder/'stderr.log').write_text(client.stderr_tail());client.close();client.trace.close()


def asset_recovery(binary,folder,reference,program,old_reader):
    with Client(binary,reference=reference) as client:
        client.call(dict(command='asset_begin',expected_revision=0))
        client.call(dict(command='asset_apply',expected_revision=0,request_id='part',commands=[dict(command='define_part',name='housing',program=program)]))
        client.call(dict(command='asset_apply',expected_revision=1,request_id='raise',commands=[dict(command='edit_part',part='housing',commands=[dict(command='set_parameters',values=dict(height=2.5,plane_height=1.25))])]))
        before=client.call(dict(command='asset_get_mesh',part='housing'))['mesh']
        assert abs(physical_volume(before)-Q(7063,768))<Q(2e-6)
        path=folder/'housing.asset.native.json';client.call(dict(command='asset_save',path=str(path)))
    with Client(binary,reference=reference) as client:
        client.call(dict(command='asset_load',expected_revision=0,path=str(path)))
        assert_polymesh_f32_exact(before,client.call(dict(command='asset_get_mesh',part='housing'))['mesh'])
    return dict(native_reopen_exact=True,old_reader_rejected=reject_old(old_reader,path,'asset_load'))


def run(binary,folder,reference,old_reader):
    folder.mkdir();client=TrackedClient(binary,folder,reference)
    try:
        caps=client.call(dict(command='capabilities'))
        if reference:assert caps['backend']=='explicit-reference'
        else:assert caps['backend']!='explicit-reference' and caps.get('adapter') is not None
        program=json.loads(FIXTURE.read_text());client.apply([dict(command='define_program',program=program)],request_id='housing')
        first,baseline=measure(client,2,1);write_json(folder/'baseline.mesh.json',first)
        changes=[dict(command='set_parameters',values=dict(height=2.5,plane_height=1.25))]
        with client.prepare(changes,request_id='private-raise',detail='compact') as pending:
            assert pending.result['preview']==dict(vertices=51,edges=146,faces=95) and pending.result['base_revision']==client.revision
            assert_polymesh_f32_exact(first,client.call(dict(command='get_mesh'))['mesh'])
        pending=client.prepare(changes,request_id='raise',detail='compact');pending.commit()
        second,edited=measure(client,2.5,1.25);write_json(folder/'edited.mesh.json',second)
        replay=client.call(dict(command='apply',expected_revision=pending.result['base_revision'],commands=changes,request_id='raise',detail='compact'));assert replay['receipt']['replayed'] is True
        assert_polymesh_f32_exact(second,client.call(dict(command='get_mesh'))['mesh'])
        revision=client.revision
        negatives=[('zero-nondyadic-error',dict(rounding_error=0)),
            ('f64-near-tangent',dict(height=2,plane_height=math.nextafter(4,0),slope_x=-1,slope_y=0))]
        assert struct.pack('<f',negatives[1][1]['plane_height'])==struct.pack('<f',4)
        for name,values in negatives:
            try:client.apply([dict(command='set_parameters',values=values)],request_id=name)
            except KernelError:pass
            else:raise AssertionError(name+' accepted')
            assert client.revision==revision
            assert_polymesh_f32_exact(second,client.call(dict(command='get_mesh'))['mesh'])
        client.call(dict(command='undo',expected_revision=client.revision));measure(client,2,1)
        client.call(dict(command='redo',expected_revision=client.revision));measure(client,2.5,1.25)
        path=folder/'housing.native.json';client.call(dict(command='save',path=str(path)))
        with Client(binary,reference=reference) as reopened:
            reopened.call(dict(command='load',expected_revision=0,path=str(path)));actual,_=measure(reopened,2.5,1.25);assert_polymesh_f32_exact(second,actual)
        report=dict(backend=caps['backend'],adapter=caps.get('adapter'),poses=[baseline,edited],
            preview_discard=True,replay=True,zero_error_and_f64_collapse_atomic=True,undo_redo=True,
            native_reopen_exact=True,old_reader_rejected=reject_old(old_reader,path,'load'))
    finally:
        (folder/'stderr.log').write_text(client.stderr_tail());client.close();client.trace.close()
    report['selection_preservation']=source_preservation(binary,folder/'selected-source',reference,program)
    report['asset']=asset_recovery(binary,folder,reference,program,old_reader)
    return report,[first,second]


def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both');parser.add_argument('--old-reader',type=Path);parser.add_argument('--out',type=Path,required=True)
    args=parser.parse_args();binary=args.binary.resolve();out=args.out.resolve();out.mkdir(parents=True,exist_ok=False)
    report=dict(status='running',binary_sha256=digest(binary),fixture_sha256=digest(FIXTURE),
        scope='ordinary selected attributed physical-triangle trim; CPU exact topology; no performance claim',executors={});meshes={}
    try:
        for reference in ([True,False] if args.mode=='both' else [args.mode=='reference']):
            name='reference' if reference else 'gpu';report['executors'][name],meshes[name]=run(binary,out/name,reference,args.old_reader)
        if args.mode=='both':report['cpu_gpu_pairs']=[assert_polymesh_f32_exact(a,b) for a,b in zip(meshes['reference'],meshes['gpu'])]
        report['status']='passed'
    except BaseException as error:report.update(status='failed',error=repr(error));raise
    finally:write_json(out/'report.json',report)
    print(out/'report.json')

if __name__=='__main__':main()
