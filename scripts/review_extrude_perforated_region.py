#!/usr/bin/env python3
"""Untimed warped annular bezel: actual Scalar source, fields and recovery.

Independent target coordinates use the authored frame equations and frozen
source connectivity. Source controls are never changed to fit an accepted result.
"""
import argparse
import collections
import copy
from fractions import Fraction as F
import hashlib
import json
import math
from pathlib import Path
import struct
from review_attribute_quality import ROOT,assert_polymesh_f32_exact,digest,write_json
from review_edge_path_sweep import TrackedClient,refs,scalar
from mesh_kernel import Client,KernelError

FOLDER=ROOT/'docs/examples/extrude-perforated-region'
FIXTURE=FOLDER/'program.json'
RAW=FOLDER/'frozen-source.program.json'
FROZEN=FOLDER/'frozen-source.mesh.json'
COLOR=[.125,.375,.625,.875]
def f32(x):return struct.unpack('>f',struct.pack('>f',x))[0]
def point(mesh,v):return tuple(f32(x) for x in mesh['vertices'][str(v)])
def bits(rows):return [[struct.pack('>f',x).hex() for x in p] for p in rows]
def canonical(v):return json.dumps(v,sort_keys=True,separators=(',',':'),allow_nan=False)
def hashed(v):return hashlib.sha256(canonical(v).encode()).hexdigest()
def role(c,name,kind,count):
    # Empty roles are inspectable stored outputs, not resolvable targets.
    if count==0:
        assert c.inspect()['outputs'][name]['entities']==[]
        return []
    return refs(c,name,kind,count)
def target(step='patch',name='faces',count=4):
    return dict(source=dict(kind='output',step=step,role=name),entity_kind='face',min_count=count,max_count=count)
def program():return json.loads(FIXTURE.read_text())
def source_program():
    p=program();p['steps'].pop();return p
def controls(lift=.5,sx=1.,sy=1.,twist=0.,segments=1):
    return dict(direction=[0.,0.,1.],offset=[0.,0.,lift],scale=[sx,sy],twist_degrees=twist,segments=segments,pivot=[0.,0.,0.],tangent=[1.,0.,0.])
def source_oracle(warp):
    raw=json.loads(RAW.read_text());recipe=raw['steps'][0]['action']['params']
    frozen=json.loads(FROZEN.read_text())
    initial=[tuple(scalar(v,dict(warp=1.)) for v in q) for q in recipe['positions']]
    by_point={q:i for i,q in enumerate(initial)};assert len(by_point)==16
    vertex_index={int(v):by_point[point(frozen,v)] for v in frozen['vertices']}
    positions=[tuple(f32(scalar(v,dict(warp=warp))) for v in q) for q in recipe['positions']]
    faces=[dict(indices=[vertex_index[v] for v in f['vertices']],diagonal=f.get('quad_diagonal')) for f in frozen['faces'].values()]
    cap=[f for f in faces if all(i<8 for i in f['indices'])]
    protected=[f for f in faces if f not in cap];assert len(cap)==4 and len(protected)==12
    incidence=collections.Counter(tuple(sorted((a,b))) for f in cap for a,b in zip(f['indices'],f['indices'][1:]+f['indices'][:1]))
    boundary=[(a,b) for f in cap for a,b in zip(f['indices'],f['indices'][1:]+f['indices'][:1]) if incidence[tuple(sorted((a,b)))]==1]
    assert len(boundary)==8
    return positions,cap,protected,boundary
def unit(v):
    d=math.sqrt(sum(x*x for x in v));assert d>0;return [x/d for x in v]
def dot(a,b):return sum(x*y for x,y in zip(a,b))
def cross(a,b):return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
def frame(p,params,t):
    # Controls are the established represented f32 curved interface.
    n=unit([f32(x) for x in params['direction']]);x=[f32(v) for v in params['tangent']]
    d=dot(x,n);x=unit([v-d*w for v,w in zip(x,n)]);y=cross(n,x)
    pivot=[f32(v) for v in params['pivot']];delta=[a-b for a,b in zip(p,pivot)]
    u=dot(delta,x)*(1+t*(f32(params['scale'][0])-1))
    v=dot(delta,y)*(1+t*(f32(params['scale'][1])-1));w=dot(delta,n)
    theta=math.radians(t*f32(params['twist_degrees']));sn,cs=math.sin(theta),math.cos(theta)
    return tuple(pivot[k]+x[k]*(u*cs-v*sn)+y[k]*(u*sn+v*cs)+n[k]*w+t*f32(params['offset'][k]) for k in range(3))
def physical(face,points):
    if len(points)==3:return [points]
    assert len(points)==4
    trips=[(0,1,3),(1,2,3)] if face.get('diagonal',face.get('quad_diagonal'))=='one_three' else [(0,1,2),(0,2,3)]
    return [[points[i] for i in tri] for tri in trips]
def integrated(faces):
    return sum(dot(a,cross(b,c)) for a,b,c in faces)/6
def exact_volume(mesh):
    triangles=[]
    for face in mesh['faces'].values():
        p=[tuple(F(f32(x)) for x in mesh['vertices'][str(v)]) for v in face['vertices']]
        triangles+=physical(face,p)
    return integrated(triangles)
def rotation_match(actual,wanted,tolerance=5e-7):
    if len(actual)!=len(wanted):return None
    for shift in range(len(wanted)):
        q=wanted[shift:]+wanted[:shift]
        if all(math.dist(a,b)<=tolerance for a,b in zip(actual,q)):return shift
    return None
def vertical_height(tris,x,y):
    matches=[]
    for a,b,c in tris:
        det=(b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])
        if det==0:continue
        u=((x-a[0])*(c[1]-a[1])-(y-a[1])*(c[0]-a[0]))/det
        v=((b[0]-a[0])*(y-a[1])-(b[1]-a[1])*(x-a[0]))/det
        if min(u,v)>=-1e-12 and u+v<=1+1e-12:matches.append(a[2]+u*(b[2]-a[2])+v*(c[2]-a[2]))
    assert matches and max(matches)-min(matches)<1e-9
    return matches[0]

def measure(c,warp,lift,sx=1.,sy=1.,twist=0.,segments=1):
    p=controls(lift,sx,sy,twist,segments);old,cap,protected,boundary=source_oracle(warp)
    mesh=c.call(dict(command='get_mesh'))['mesh'];stats=c.inspect()['mesh'];n=16+8*segments
    assert tuple(len(mesh[k]) for k in ['vertices','edges','faces'])==(n,2*n,n)
    assert stats['triangles']==2*n and stats['boundary_edges']==0 and stats['components']==1 and stats['euler_characteristic']==0
    roles={r:set(role(c,'bezel.'+r,'face',count)) for r,count in [('faces',4+8*segments),('cap',4),('top',4),('sides',8*segments),('side_faces',8*segments),('outer_walls',4*segments),('hole_walls.vent',4*segments),('untouched',12)]}
    assert roles['cap']==roles['top']==set(role(c,'patch.faces','face',4))
    assert roles['sides']==roles['side_faces']==roles['outer_walls']|roles['hole_walls.vent']
    assert roles['outer_walls'].isdisjoint(roles['hole_walls.vent']) and roles['faces']==roles['cap']|roles['sides']
    roots=set(role(c,'bezel.edges.root','edge',8));tops=set(role(c,'bezel.edges.top','edge',8))
    inner_root=set(role(c,'bezel.edges.root.vent','edge',4));inner_top=set(role(c,'bezel.edges.top.vent','edge',4))
    assert inner_root<=roots and inner_top<=tops
    source_points={point(mesh,v) for v in mesh['vertices']}
    assert set(old)<=source_points
    expected_layers=[[frame(old[i],p,k/segments) for i in range(8)] for k in range(1,segments+1)]
    errors=[]
    for k,wanted in enumerate(expected_layers,1):
        actual=[point(mesh,v) for v in role(c,f'bezel.vertices.ring_{k}','vertex',8)]
        assert len(set(actual))==8
        error=max(max(min(math.dist(a,b) for b in wanted) for a in actual),max(min(math.dist(a,b) for a in actual) for b in wanted))
        assert error<5e-7;errors.append(error)
    final=[frame(q,p,1.) for q in old[:8]]
    assert set(role(c,'bezel.vertices.top','vertex',8))==set(role(c,f'bezel.vertices.ring_{segments}','vertex',8))
    wanted_cap=[[final[i] for i in f['indices']] for f in cap]
    unused=set(range(4));cap_tris=[]
    for fid in roles['cap']:
        face=mesh['faces'][str(fid)];actual=[point(mesh,v) for v in face['vertices']]
        matches=[(i,rotation_match(actual,wanted_cap[i])) for i in unused];matches=[r for r in matches if r[1] is not None];assert len(matches)==1
        i,shift=matches[0];unused.remove(i);assert shift==0;idx=cap[i]['indices']
        assert face.get('quad_diagonal')=='zero_two' and face['material']==5 and face.get('shading','flat')=='flat'
        uv=[[old[j][0],old[j][1]] for j in idx]
        assert bits(face['corner_uvs'])==bits(uv) and bits(mesh['game_attributes']['uv1'][str(fid)])==bits(uv)
        assert mesh['game_attributes']['colors'][str(fid)]==[COLOR]*4
        cap_tris+=physical(face,wanted_cap[i])
    assert not unused
    # Every protected face keeps original order/winding, channels and material
    # under a coordinate bijection; regeneration may rekey integer entities.
    expected={tuple(old[i] for i in f['indices']):f for f in protected}
    for fid in roles['untouched']:
        face=mesh['faces'][str(fid)];points=tuple(point(mesh,v) for v in face['vertices']);assert points in expected;expected.pop(points)
        assert face['corner_uvs']==[[0,0]]*4 and face['material']==5 and face.get('shading','flat')=='flat'
        assert bits(mesh['game_attributes']['uv1'][str(fid)])==bits([[q[0],q[1]] for q in points])
        assert mesh['game_attributes']['colors'][str(fid)]==[COLOR]*4
    assert not expected
    # Independent discrete ruled-wall cells from source boundary incidence.
    ideal_triangles=[tri for f in protected for tri in physical(f,[old[i] for i in f['indices']])]+cap_tris
    cells=[]
    for k in range(1,segments+1):
        prev=old[:8] if k==1 else expected_layers[k-2];current=expected_layers[k-1]
        for a,b in boundary:cells.append([prev[a],prev[b],current[b],current[a]])
    remaining=set(range(len(cells)))
    for fid in roles['sides']:
        face=mesh['faces'][str(fid)];actual=[point(mesh,v) for v in face['vertices']]
        match=[i for i in remaining if all(math.dist(a,b)<5e-7 for a,b in zip(actual,cells[i]))];assert len(match)==1
        i=match[0];remaining.remove(i)
        assert len(actual)==4 and face.get('quad_diagonal') in ['zero_two','one_three']
        assert face['corner_uvs']==[[0,0],[1,0],[1,1],[0,1]] and mesh['game_attributes']['uv1'][str(fid)]==face['corner_uvs']
        assert face['material']==5 and mesh['game_attributes']['colors'][str(fid)]==[COLOR]*4
        # Audit actual physical diagonal against independently placed targets.
        ideal_triangles+=physical(face,cells[i])
    assert not remaining
    actual_volume=exact_volume(mesh);ideal_volume=integrated(ideal_triangles)
    assert abs(float(actual_volume)-ideal_volume)<2e-5
    if sx==sy==1 and twist==0:
        assert actual_volume==F(24)+12*F(lift) and abs(ideal_volume-(24+12*lift))<1e-12
    assert abs(stats['signed_volume']-float(actual_volume))<1e-10
    edge_by_pair={tuple(sorted(e['vertices'])):e for e in mesh['edges'].values()}
    for fid in roles['sides']:
        v=mesh['faces'][str(fid)]['vertices']
        assert all(edge_by_pair[tuple(sorted((a,b)))]['seam'] for a,b in zip(v,v[1:]+v[:1]))
    uv=c.call(dict(command='assess_uv_quality',expected_revision=c.revision,selection='bezel.faces',options=dict(channel=0,texture_size=[512,512],limits=dict(maximum_degenerate_triangles=0,maximum_mirrored_triangles=0),hotspot_limit=0)))
    assert uv['read_only'] is True and uv['report']['passed'] is True
    assert c.call(dict(command='ray_cast',origin=[0,0,4],direction=[0,0,-1]))['hit'] is None
    hit=c.call(dict(command='ray_cast',origin=[1.5,.125,4],direction=[0,0,-1]))['hit']
    wanted_z=vertical_height(cap_tris,1.5,.125)
    assert hit is not None and hit['face'] in roles['cap'] and abs(hit['point'][2]-wanted_z)<5e-7
    for origin,direction,key in [([0,0,lift/2],[1,0,0],'hole_walls.vent'),([3,0,lift/2],[-1,0,0],'outer_walls')]:
        hit=c.call(dict(command='ray_cast',origin=origin,direction=direction))['hit']
        assert hit is not None and hit['face'] in roles[key]
    return mesh,dict(warp=warp,lift=lift,scale=[sx,sy],twist=twist,segments=segments,vertices=n,faces=n,physical_triangles=2*n,
        max_independent_frame_error=max(errors),intended_discrete_volume=ideal_volume,published_exact_volume=str(actual_volume),
        protected_topology_winding_and_fields=True,named_vent=True,bore_clear=True,rim_rays=True,uv_quality_new_bezel_only=True)

def reject(c,q):
    before=c.call(dict(command='get_mesh'))['mesh'];revision=c.revision
    try:c.call(q)
    except KernelError as error:
        assert c.revision==revision;assert_polymesh_f32_exact(before,c.call(dict(command='get_mesh'))['mesh']);return error.response
    raise AssertionError('unsupported perforated-region request accepted')
def old_rejection(binary,path,command):
    if binary is None:return None
    with Client(binary,reference=True) as c:
        try:c.call(dict(command=command,expected_revision=0,path=str(path),detail='compact'))
        except KernelError as error:
            text=str(error);assert 'extrude_perforated_region_v1' in text or 'unknown variant '+chr(96)+'extrude_perforated_region'+chr(96) in text,text
            assert error.response['revision']==0;return dict(rejected=True,diagnostic=text)
    raise AssertionError('old reader accepted retained perforated edit')

def run(binary,folder,reference,old_reader):
    folder.mkdir();c=TrackedClient(binary,folder,reference);meshes=[];rows=[]
    try:
        caps=c.call(dict(command='capabilities'));assert (caps['backend']=='explicit-reference')==reference
        if not reference:assert caps.get('adapter') is not None
        for detail in ['compact','full']:c.describe_operation('extrude_perforated_region',detail=detail)
        # Deterministic first transaction; never replace an absent program.
        c.apply([dict(command='define_program',program=json.loads(RAW.read_text()))],request_id='frozen-source')
        assert_polymesh_f32_exact(json.loads(FROZEN.read_text()),c.call(dict(command='get_mesh'))['mesh'])
        c.apply([dict(command='replace_program',program=program())],request_id='bezel')
        mesh,row=measure(c,1.,.5);meshes.append(mesh);rows.append(row)
        changes=[dict(command='set_parameters',values=dict(lift=.75,warp=.5))]
        before=mesh
        with c.prepare(changes,request_id='source-and-lift',detail='compact') as pending:
            assert pending.result['preview']==dict(vertices=24,edges=48,faces=24)
            assert_polymesh_f32_exact(before,c.call(dict(command='get_mesh'))['mesh']);pending.commit()
        replay=c.call(dict(command='apply',expected_revision=pending.result['base_revision'],request_id='source-and-lift',commands=changes,detail='compact'));assert replay['receipt']['replayed'] is True
        mesh,row=measure(c,.5,.75);meshes.append(mesh);rows.append(row)
        framed=program()
        for name,value in dict(warp=.5,lift=.75,scale_x=1.0625,scale_y=.9375,twist=6.).items():framed['parameters'][name]['value']=value
        framed['steps'][-1]['action']['operation']['params']['segments']=3
        c.apply([dict(command='replace_program',program=framed)],request_id='framed')
        mesh,row=measure(c,.5,.75,1.0625,.9375,6.,3);meshes.append(mesh);rows.append(row)
        for label in ['missing','duplicate','range','wrong-cycle','wrong-kind','outer']:
            bad=copy.deepcopy(framed);op=bad['steps'][-1]['action']['operation']
            if label=='missing':op['holes']=[]
            elif label=='duplicate':op['holes'].append(copy.deepcopy(op['holes'][0]))
            elif label=='range':op['holes'][0]['target']['min_count']=3
            elif label=='wrong-kind':op['holes'][0]['target']['entity_kind']='face'
            elif label=='outer':
                op['holes'][0]['target']['source']['targets'][1]['source']['target']=target('source','group_outer_walls')
            else:
                op['holes'][0]['target']=dict(source=dict(kind='edges',target=target('source','group_bottom')),entity_kind='edge',min_count=12,max_count=12)
            reject(c,dict(command='apply',expected_revision=c.revision,request_id=label,commands=[dict(command='replace_program',program=bad)]))
        path=folder/'bezel.native.json';c.call(dict(command='save_compact',path=str(path)))
        result=dict(backend=caps['backend'],adapter=caps.get('adapter'),poses=rows,replay=True,rollback=True,
                    frozen_first_source_exact=True,old_reader=old_rejection(old_reader,path,'load'))
    finally:(folder/'stderr.log').write_text(c.stderr_tail());c.close();c.trace.close()
    with Client(binary,reference=reference) as c:
        c.call(dict(command='load',expected_revision=0,path=str(path),detail='compact'));assert_polymesh_f32_exact(mesh,c.call(dict(command='get_mesh'))['mesh'])
    result['native_reopen_exact']=True
    return result,meshes

def routes(binary,folder,reference):
    folder.mkdir();rows=[];meshes=[]
    for direct in [False,True]:
        out=folder/('direct' if direct else 'selected');out.mkdir();c=TrackedClient(binary,out,reference)
        try:
            c.apply([dict(command='define_program',program=source_program()),dict(command='bake_program')],request_id='source')
            hole=program()['steps'][-1]['action']['operation']['holes'][0]['target']
            patch_edges=dict(source=dict(kind='edges',target=target()),entity_kind='edge',min_count=12,max_count=12)
            c.apply([dict(command='select_target',name='vent_edges',target=hole),dict(command='apply_to_target',target=patch_edges,operation=dict(kind='set_edge_attributes',seam=True,crease=.375))],request_id='annotate')
            before=c.call(dict(command='get_mesh'))['mesh'];caps=set(role(c,'patch.faces','face',4));vent=role(c,'vent_edges','edge',4)
            for count in [3,5]:
                reject(c,dict(command='apply',expected_revision=c.revision,request_id='count-'+str(count),commands=[dict(command='apply_to_target',target=target(),operation=dict(kind='extrude_perforated_region',holes=[dict(name='vent',selection='vent_edges',expected_count=count)],params=controls()),output_prefix='bezel')]))
            if direct:
                q=dict(command='operation',operation=dict(kind='extrude_perforated_region',parameters=dict(faces=sorted(caps),holes=[dict(name='vent',edges=vent)],params=controls())),output_prefix='bezel')
            else:q=dict(command='apply_to_target',target=target(),operation=dict(kind='extrude_perforated_region',holes=[dict(name='vent',selection='vent_edges',expected_count=4)],params=controls()),output_prefix='bezel')
            c.apply([q],request_id='bezel');after,row=measure(c,1.,.5)
            assert set(role(c,'bezel.cap','face',4))==caps and role(c,'vent_edges','edge',4)==vent
            for v,p in before['vertices'].items():assert bits([p])==bits([after['vertices'][v]])
            for fid,f in before['faces'].items():
                a=after['faces'][fid];expected=copy.deepcopy(f)
                if int(fid) in caps:expected['vertices']=a['vertices']
                assert a==expected
                for channel in ['uv1','colors']:assert bits(before['game_attributes'][channel][fid])==bits(after['game_attributes'][channel][fid])
            kept=0
            for eid,e in before['edges'].items():
                if eid in after['edges']:
                    assert after['edges'][eid]==e;kept+=1
            assert kept==28
            rows.append(dict(direct=direct,source_coordinates_all16_bit_exact=True,protected_face_ids_fields12_exact=True,cap_ids_fields4_exact=True,surviving_edge_records28_exact=True,measurement=row));meshes.append(after)
        finally:(out/'stderr.log').write_text(c.stderr_tail());c.close();c.trace.close()
    return rows,meshes

def asset(binary,folder,reference,old_reader):
    with Client(binary,reference=reference) as c:
        c.call(dict(command='asset_begin',expected_revision=0))
        c.call(dict(command='asset_apply',expected_revision=0,request_id='armor',commands=[dict(command='define_part',name='housing',program=program())]))
        c.call(dict(command='asset_apply',expected_revision=1,request_id='source-edit',commands=[dict(command='edit_part',part='housing',commands=[dict(command='set_parameters',values=dict(lift=.75,warp=.5))])]))
        mesh=c.call(dict(command='asset_get_mesh',part='housing'))['mesh'];assert exact_volume(mesh)==33
        path=folder/'bezel.asset.native.json';c.call(dict(command='asset_save_compact',path=str(path)))
    with Client(binary,reference=reference) as c:
        c.call(dict(command='asset_load',expected_revision=0,path=str(path),detail='compact'));assert_polymesh_f32_exact(mesh,c.call(dict(command='asset_get_mesh',part='housing'))['mesh'])
    return dict(native_reopen_exact=True,old_reader=old_rejection(old_reader,path,'asset_load'))

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    p.add_argument('--mode',choices=['reference','gpu','both'],default='both');p.add_argument('--old-reader',type=Path);p.add_argument('--out',type=Path,required=True)
    a=p.parse_args();binary=a.binary.resolve();out=a.out.resolve();out.mkdir(parents=True,exist_ok=False)
    report=dict(status='running',timings=False,binary_sha256=digest(binary),fixture_sha256=digest(FIXTURE),source_sha256=digest(RAW),executors={});meshes={}
    try:
        for ref in ([True,False] if a.mode=='both' else [a.mode=='reference']):
            name='reference' if ref else 'gpu';folder=out/name;result,meshes[name]=run(binary,folder,ref,a.old_reader)
            result['routes'],extra=routes(binary,folder/'routes',ref);meshes[name]+=extra
            result['asset']=asset(binary,folder,ref,a.old_reader);report['executors'][name]=result
        if a.mode=='both':
            assert len(meshes['reference'])==len(meshes['gpu'])
            report['cpu_gpu_pairs']=[assert_polymesh_f32_exact(x,y) for x,y in zip(meshes['reference'],meshes['gpu'])]
        report['status']='passed'
    except BaseException as error:report.update(status='failed',error=repr(error));raise
    finally:write_json(out/'report.json',report)
    print(out/'report.json')

if __name__=='__main__':main()
