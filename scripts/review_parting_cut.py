#!/usr/bin/env python3
"""Untimed two-piece attributed kerf, Scalar source edit and recovery proof.

Frozen manual two-trim geometry and independent rational footprint integration
are separate controls. No timings or geometry target narrowing is performed.
"""
import argparse
import copy
from fractions import Fraction as F
import hashlib
import json
from pathlib import Path
import struct
from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from review_edge_path_sweep import TrackedClient, refs
from mesh_kernel import Client, KernelError

FOLDER=ROOT/'docs/examples/parting-cut'
FIXTURE=FOLDER/'program.json'
SLOPE=F(3,4)
UNIT=(-F(3,5),F(0),F(4,5))
POSES=[(F(1),F(5,8)),(F(5,4),F(5,16))]
def target(step='port',count=16,role='faces',kind='face'):
    return dict(source=dict(kind='output',step=step,role=role),entity_kind=kind,min_count=count,max_count=count)
def hashed(v):return hashlib.sha256(json.dumps(v,sort_keys=True,separators=(',',':')).encode()).hexdigest()
def f32(x):return struct.unpack('>f',struct.pack('>f',x))[0]
def point(mesh,v):return tuple(F(f32(x)) for x in mesh['vertices'][str(v)])
def h(p):return p[2]-SLOPE*p[0]
def minus(a,b):return tuple(x-y for x,y in zip(a,b))
def cross(a,b):return(a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0])
def dot(a,b):return sum(x*y for x,y in zip(a,b))
def triangles(mesh,ids):
    out=[]
    for fid in ids:
        f=mesh['faces'][str(fid)];v=f['vertices']
        if len(v)==3:trips=[(0,1,2)]
        else:
            assert len(v)==4 and not f.get('hole_starts')
            trips=[(0,1,3),(1,2,3)] if f.get('quad_diagonal')=='one_three' else [(0,1,2),(0,2,3)]
        out.extend([[point(mesh,v[i]) for i in t] for t in trips])
    return out
def volume(mesh,ids):return sum(dot(a,cross(b,c)) for a,b,c in triangles(mesh,ids))/6
def footprint(t):return 4*((2-t)*(1-t/4)-(F(5,8)-t/4)*(F(3,8)-t/8))
def integral(a,b,H=F(2)):return (b-a)*(footprint(a/H)+4*footprint((a+b)/(2*H))+footprint(b/H))/6
def bounds(center,width):return center-F(5,8)*width,center+F(5,8)*width
def params(center,width,reverse=False,error=0):
    return dict(plane=dict(origin=[0,0,float(center)],normal=[.75,0,-1] if reverse else [-.75,0,1]),
                kerf_width=float(width),negative_material=81,positive_material=82,max_rounding_error=error)
def program(reverse=False):
    p=json.loads(FIXTURE.read_text())
    if reverse:p['steps'][3]['action']['operation']['params']['plane']['normal']=[.75,0,-1]
    return p
def source_program():
    p=program();p['steps']=p['steps'][:3];return p
def old_control(center,width,reverse):
    raw=json.loads((FOLDER/('legacy-reversed-normal.json' if reverse else 'legacy-two-trims.json')).read_text())
    suffix='/'+str(center)+'/'+str(width)
    rows=[v for k,v in raw.items() if k.endswith(suffix)];assert len(rows)==2 and rows[0]==rows[1]
    return rows[0]
def characteristic(mesh,ids,caps):
    ts=triangles(mesh,ids);cs=triangles(mesh,caps)
    return dict(volume=str(sum(dot(a,cross(b,c)) for a,b,c in ts)/6),
                signed_projected_cap_area=str(sum(cross(minus(b,a),minus(c,a))[2] for a,b,c in cs)/2),
                faces=len(ids),triangles=len(ts),cut_vertices=len({p for t in cs for p in t}),
                physical_triangles_sha256=hashed(sorted(sorted([list(map(str,p)) for p in t]) for t in ts)))
def measure(c,center,width,H=F(2),reverse=False):
    mesh=c.call(dict(command='get_mesh'))['mesh'];inspection=c.inspect();stats=inspection['mesh'];lo,hi=bounds(center,width)
    assert tuple(len(mesh[k]) for k in ['vertices','edges','faces'])==(48,136,88)
    assert stats['triangles']==96 and stats['components']==2 and stats['boundary_edges']==0 and stats['euler_characteristic']==0
    roles={role:set(refs(c,'part.'+role,'face',n)) for role,n in [('faces',88),('negative',44),('positive',44),('negative_caps',16),('positive_caps',16),('caps',32)]}
    assert inspection['outputs']['part.untouched']['entities']==[]
    assert roles['negative'].isdisjoint(roles['positive']) and roles['faces']==roles['negative']|roles['positive']
    assert roles['caps']==roles['negative_caps']|roles['positive_caps']
    source=set(refs(c,'port.faces','face',56));assert source==roles['faces']-roles['caps']
    wall=set(refs(c,'port.group_wall_a','face',6));assert wall<=source
    results={};physical_halves={}
    for side in ['negative','positive']:
        physical=('positive' if side=='negative' else 'negative') if reverse else side
        ids=roles[side];caps=roles[side+'_caps'];cut=lo if physical=='negative' else hi
        wanted=integral(0,lo,H) if physical=='negative' else integral(hi,H,H)
        assert volume(mesh,ids)==wanted
        assert all(h(point(mesh,v))==cut for fid in caps for v in mesh['faces'][str(fid)]['vertices'])
        for fid in ids:
            f=mesh['faces'][str(fid)];uv1=mesh['game_attributes']['uv1'][str(fid)];colors=mesh['game_attributes']['colors'][str(fid)]
            assert colors==[[.25,.5,.75,1.]]*len(f['vertices'])
            if fid in caps:
                assert f['material']==(81 if side=='negative' else 82) and f.get('shading','flat')=='flat' and len(f['vertices'])==3
                assert uv1==f['corner_uvs']
            else:
                assert f['material']==13 and f['corner_uvs']==[[0,0]]*len(f['vertices'])
                assert all(tuple(F(f32(x)) for x in uv)==point(mesh,v)[:2] for uv,v in zip(uv1,f['vertices']))
        row=characteristic(mesh,ids,caps);row['constructed_h']=str(cut)
        physical_halves[physical]=(ids,caps,side);results[side]=row
        if H==2:
            manual=old_control(center,width,reverse)[physical]
            for key in ['volume','signed_projected_cap_area','faces','triangles','cut_vertices','physical_triangles_sha256']:assert row[key]==manual[key],(side,key,row[key],manual[key])
    # Global projected gap is physical along the original unit normal.
    low_points={point(mesh,v) for fid in physical_halves['negative'][0] for v in mesh['faces'][str(fid)]['vertices']}
    high_points={point(mesh,v) for fid in physical_halves['positive'][0] for v in mesh['faces'][str(fid)]['vertices']}
    gap=min(dot(UNIT,p) for p in high_points)-max(dot(UNIT,p) for p in low_points);assert gap==width
    assert volume(mesh,roles['faces'])+integral(lo,hi,H)==integral(0,H,H)
    rays=[]
    for up,physical,cut in [(False,'negative',lo),(True,'positive',hi)]:
        ids,caps,side=physical_halves[physical]
        for x in [F(0),F(7,8),F(1,2)]:
            hit=c.call(dict(command='ray_cast',origin=[float(x),1/16,float(center+SLOPE*x)],direction=[0,0,1 if up else -1]))['hit']
            cap_hit= x!=0 and (x==F(7,8) or (hi if up else lo)>H/2)
            wall_hit=up and x==F(1,2) and hi<H/2
            if cap_hit or wall_hit:
                wanted=cut if cap_hit else H/2
                assert hit is not None and abs(float(h(tuple(map(F,hit['point'])))-wanted))<1e-12
                if cap_hit:assert hit['face'] in caps
                else:assert hit['face'] in source
                material=(81 if side=='negative' else 82) if cap_hit else 13
                assert mesh['faces'][str(hit['face'])]['material']==material
            else:assert hit is None
            rays.append(dict(physical_half=physical,x=str(x),cap_hit=cap_hit,source_inner_wall_hit=wall_hit))
    total=integral(0,lo,H)+integral(hi,H,H)
    assert abs(stats['signed_volume']-float(total))<1e-12
    return mesh,dict(center=str(center),physical_width=str(width),source_height=str(H),halves=results,physical_gap=str(gap),
        retained_volume=str(total),discarded_volume=str(integral(lo,hi,H)),source_volume=str(integral(0,H,H)),
        original_surface_names_exclude_caps=True,varying_uv1_and_rgba=True,rays=rays)

def reject(c,q):
    before=c.call(dict(command='get_mesh'))['mesh'];revision=c.revision
    try:c.call(q)
    except KernelError as e:
        assert c.revision==revision;assert_polymesh_f32_exact(before,c.call(dict(command='get_mesh'))['mesh']);return e.response
    raise AssertionError('unsupported parting cut accepted')
def old_rejection(binary,path,command):
    if binary is None:return None
    with Client(binary,reference=True) as c:
        try:c.call(dict(command=command,expected_revision=0,path=str(path),detail='compact'))
        except KernelError as e:
            text=str(e);assert 'parting_cut_v1' in text or 'unknown variant '+chr(96)+'parting_cut'+chr(96) in text,text
            assert e.response['revision']==0;return dict(rejected=True,diagnostic=text)
    raise AssertionError('old reader accepted retained new cut')
def run(binary,folder,reference,reverse,old_reader):
    folder.mkdir();c=TrackedClient(binary,folder,reference);rows=[];meshes=[]
    try:
        caps=c.call(dict(command='capabilities'));assert (caps['backend']=='explicit-reference')==reference
        if not reference:assert caps.get('adapter') is not None
        assert caps['parting_cut']['native_capability']=='parting_cut_v1'
        for detail in ['compact','full']:c.describe_operation('parting_cut',detail=detail)
        c.apply([dict(command='define_program',program=program(reverse))],request_id='housing')
        for center,width in POSES:
            if center!=1:
                changes=[dict(command='set_parameters',values=dict(center=float(center),kerf_width=float(width)))]
                before=c.call(dict(command='get_mesh'))['mesh']
                with c.prepare(changes,request_id='pose',detail='compact') as pending:
                    assert pending.result['preview']==dict(vertices=48,edges=136,faces=88)
                    assert_polymesh_f32_exact(before,c.call(dict(command='get_mesh'))['mesh']);pending.commit()
                replay=c.call(dict(command='apply',expected_revision=pending.result['base_revision'],request_id='pose',commands=changes,detail='compact'));assert replay['receipt']['replayed'] is True
            mesh,row=measure(c,center,width,reverse=reverse);rows.append(row);meshes.append(mesh)
        c.apply([dict(command='set_parameters',values=dict(source_height=4))],request_id='source-edit')
        mesh,row=measure(c,*POSES[-1],H=F(4),reverse=reverse);rows.append(row);meshes.append(mesh)
        for name,values in [('zero',dict(kerf_width=0)),('negative',dict(kerf_width=-1))]:
            reject(c,dict(command='apply',expected_revision=c.revision,request_id=name,commands=[dict(command='set_parameters',values=values)]))
        for kind in ['partial','missed','joint','asymmetric-offset']:
            p=program(reverse)
            if kind=='partial':p['steps'][3]['action']['target']=target(count=15,role='group_partial')
            elif kind=='missed':p['steps'][3]['action']['operation']['params']['kerf_width']=8.
            elif kind=='joint':
                a=F(1)+F(5,2**28);b=F(2)-F(1,2**12)
                p['steps'][3]['action']['operation']['params']=params((a+b)/2,(b-a)*F(4,5),reverse,1e-5)
            else:
                width=struct.unpack('>d',(0x3f10000000003000).to_bytes(8,'big'))[0]
                p['steps'][3]['action']['operation']['params']=params(F(1),F(width),False)
                p['steps'][3]['action']['operation']['params']['plane']['normal']=[0,0,1]
            reject(c,dict(command='apply',expected_revision=c.revision,request_id=kind,commands=[dict(command='replace_program',program=p)]))
        path=folder/'parting.native.json';c.call(dict(command='save_compact',path=str(path)))
        result=dict(backend=caps['backend'],adapter=caps.get('adapter'),reversed_normal=reverse,poses=rows,
                    replay=True,source_edit=True,invalid_cases_atomic=True,old_reader=old_rejection(old_reader,path,'load'))
    finally:(folder/'stderr.log').write_text(c.stderr_tail());c.close();c.trace.close()
    with Client(binary,reference=reference) as c:
        c.call(dict(command='load',expected_revision=0,path=str(path),detail='compact'));assert_polymesh_f32_exact(mesh,c.call(dict(command='get_mesh'))['mesh'])
    result['native_reopen_exact']=True
    return result,meshes

def edge_target():
    targets=[dict(source=dict(kind='edges',target=target(count=1,role=role)),entity_kind='edge',min_count=4,max_count=4) for role in ['group_wall_a','group_wall_b']]
    return dict(source=dict(kind='intersection',targets=targets),entity_kind='edge',min_count=1,max_count=1)
def pair(a,b):return tuple(sorted((a,b)))
def source_preservation(before,after,lo,hi):
    old={int(k):point(before,k) for k in before['vertices']}
    keep={k for k,p in old.items() if h(p)<lo or h(p)>hi}
    for k in keep:assert point(after,k)==old[k]
    faces={k:f for k,f in before['faces'].items() if all(h(old[v])<lo for v in f['vertices']) or all(h(old[v])>hi for v in f['vertices'])}
    for k,f in faces.items():
        assert after['faces'][k]==f
        for field in ['uv1','colors']:assert after['game_attributes'][field][k]==before['game_attributes'][field][k]
    edges={pair(*e['vertices']):(k,e) for k,e in after['edges'].items()}
    whole=0
    for k,e in before['edges'].items():
        if set(e['vertices'])<=keep:
            # Fully spanning edges have both original endpoints but lose their
            # middle, so only an uncut-side pair must retain the complete record.
            a,b=map(old.get,e['vertices'])
            if (h(a)<lo and h(b)<lo) or (h(a)>hi and h(b)>hi):
                assert edges[pair(*e['vertices'])]==(k,e);whole+=1
    assert len(keep)==16 and len(faces)==8 and whole==24
    return dict(original_vertex_ids=16,whole_face_ids_fields=8,whole_edge_records_endpoint_order=24)

def routes(binary,folder,reference):
    folder.mkdir();rows=[];meshes=[]
    for direct in [False,True]:
        out=folder/('direct' if direct else 'selected');out.mkdir();c=TrackedClient(binary,out,reference)
        try:
            c.apply([dict(command='define_program',program=source_program()),dict(command='bake_program')],request_id='source')
            c.apply([dict(command='select_target',name='old_edge',target=edge_target()),
                     dict(command='select_target',name='old_wall',target=target(count=1,role='group_wall_a')),
                     dict(command='apply_to_selection',name='old_edge',operation=dict(kind='set_edge_attributes',seam=True,crease=.375))],request_id='annotate')
            before=c.call(dict(command='get_mesh'))['mesh']
            # Resolve IDs at this revision only for the direct envelope.
            old=refs(c,'port.faces','face',16)
            command=dict(command='operation',operation=dict(kind='parting_cut',parameters=dict(faces=old,params=params(*POSES[0]))),output_prefix='part') if direct else dict(command='apply_to_target',target=target(),operation=dict(kind='parting_cut',params=params(*POSES[0])),output_prefix='part')
            c.apply([command],request_id='part');after,row=measure(c,*POSES[0]);kept=source_preservation(before,after,*bounds(*POSES[0]))
            fragments=set(refs(c,'old_wall','face',6));assert not fragments & set(refs(c,'part.caps','face',32))
            children=refs(c,'old_edge','edge',2);sides=set()
            original=before['edges'][str(refs_before(before))]
            for child in children:
                e=after['edges'][str(child)];assert e['seam'] is True and e['crease']==.375
                points=[point(after,v) for v in e['vertices']]
                side='negative' if all(h(p)<=F(39,64) for p in points) else 'positive'
                assert all(h(p)<=F(39,64) for p in points) if side=='negative' else all(h(p)>=F(89,64) for p in points)
                assert len(set(e['vertices'])&set(original['vertices']))==1;sides.add(side)
            assert sides=={'negative','positive'}
            c.apply([dict(command='apply_to_target',target=dict(source=dict(kind='named',name='old_edge'),entity_kind='edge',min_count=2,max_count=2),
                          operation=dict(kind='set_edge_attributes',seam=True,crease=.5))],request_id='both-descendants')
            assert all(c.call(dict(command='get_mesh'))['mesh']['edges'][str(i)]['crease']==.5 for i in children)
            rows.append(dict(direct=direct,preservation=kept,two_piece_reference=True,caps_excluded=True,measurement=row));meshes.append(after)
        finally:(out/'stderr.log').write_text(c.stderr_tail());c.close();c.trace.close()
    return rows,meshes
def refs_before(mesh):
    rows=[int(k) for k,e in mesh['edges'].items() if e['seam'] and e['crease']==.375];assert len(rows)==1;return rows[0]

def asset(binary,folder,reference,old_reader):
    with Client(binary,reference=reference) as c:
        c.call(dict(command='asset_begin',expected_revision=0))
        c.call(dict(command='asset_apply',expected_revision=0,request_id='part',commands=[dict(command='define_part',name='housing',program=program())]))
        c.call(dict(command='asset_apply',expected_revision=1,request_id='pose',commands=[dict(command='edit_part',part='housing',commands=[dict(command='set_parameters',values=dict(center=1.25,kerf_width=.3125,source_height=4))])]))
        mesh=c.call(dict(command='asset_get_mesh',part='housing'))['mesh'];lo,hi=bounds(*POSES[-1]);assert volume(mesh,mesh['faces'])==integral(0,lo,F(4))+integral(hi,F(4),F(4))
        path=folder/'parting.asset.native.json';c.call(dict(command='asset_save_compact',path=str(path)))
    with Client(binary,reference=reference) as c:
        c.call(dict(command='asset_load',expected_revision=0,path=str(path),detail='compact'));assert_polymesh_f32_exact(mesh,c.call(dict(command='asset_get_mesh',part='housing'))['mesh'])
    return dict(native_reopen_exact=True,old_reader=old_rejection(old_reader,path,'asset_load'))

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    p.add_argument('--mode',choices=['reference','gpu','both'],default='both');p.add_argument('--old-reader',type=Path);p.add_argument('--out',type=Path,required=True)
    a=p.parse_args();binary=a.binary.resolve();out=a.out.resolve();out.mkdir(parents=True,exist_ok=False)
    report=dict(status='running',timings=False,binary_sha256=digest(binary),fixture_sha256=digest(FIXTURE),executors={});meshes={}
    try:
        for ref in ([True,False] if a.mode=='both' else [a.mode=='reference']):
            name='reference' if ref else 'gpu';folder=out/name;folder.mkdir();rows=[]
            meshes[name]=[]
            for reverse in [False,True]:
                result,extra=run(binary,folder/('reversed' if reverse else 'normal'),ref,reverse,a.old_reader);rows.append(result);meshes[name]+=extra
            routes_report,extra=routes(binary,folder/'routes',ref);meshes[name]+=extra
            report['executors'][name]=dict(poses=rows,routes=routes_report,asset=asset(binary,folder,ref,a.old_reader))
        if a.mode=='both':
            assert len(meshes['reference'])==len(meshes['gpu'])
            report['cpu_gpu_pairs']=[assert_polymesh_f32_exact(x,y) for x,y in zip(meshes['reference'],meshes['gpu'])]
        report['status']='passed'
    except BaseException as error:report.update(status='failed',error=repr(error));raise
    finally:write_json(out/'report.json',report)
    print(out/'report.json')

if __name__=='__main__':main()
