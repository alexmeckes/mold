#!/usr/bin/env python3
"""Untimed associative world spacer, UV, guard and native workflow proof."""
import argparse
import copy
from fractions import Fraction as F
import hashlib
import json
import math
from pathlib import Path
from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from review_edge_path_sweep import TrackedClient, refs
from review_cap_boundary_region import volume
from mesh_kernel import Client, KernelError

FOLDER=ROOT/'docs/examples/extrude-section'
FIXTURE=FOLDER/'program.json'
RAW=FOLDER/'frozen-source.program.json'
RIM=((F(2),F(1)),(F(1),F(3,4)))
BORE=((F(5,8),F(3,8)),(F(3,8),F(1,4)))
NORMAL=(-F(3,5),F(0),F(4,5))
THICK=F(5,16)
OFFSET=F(25,4)

def canonical(v):return json.dumps(v,sort_keys=True,separators=(',',':'),allow_nan=False)
def hashed(v):return hashlib.sha256(canonical(v).encode()).hexdigest()
def target(step='port',count=16,role='faces'):
    return dict(source=dict(kind='output',step=step,role=role),entity_kind='face',min_count=count,max_count=count)
def rings(domain,t):
    (x,y),(u,v)=domain;x=x+(u-x)*t;y=y+(v-y)*t
    return [(-x,-y),(x,-y),(x,y),(-x,y)]
def footprint(t):
    x,y=rings(RIM,t)[2];u,v=rings(BORE,t)[2];return 4*(x*y-u*v)
def source_volume(h):return F(h)/6*(footprint(F(0))+4*footprint(F(1,2))+footprint(F(1)))
def area(h,source_height=2,flat=False):return footprint(F(h)/F(source_height))*(1 if flat else F(5,4))
def plane(h,flat=False):return dict(origin=[0.,0.,float(h)],normal=[0.,0.,1.] if flat else [-.75,0.,1.])
def controls(h=.5,offset=OFFSET,flat=False,error=0):
    return dict(plane=plane(h,flat),start_offset=float(offset),thickness=float(THICK),material=71,coordinate_bound=32,max_rounding_error=error)
def point(x,y,h,offset=F(0),flat=False):
    n=(F(0),F(0),F(1)) if flat else NORMAL
    p=(x,y,F(h) if flat else F(h)+F(3,4)*x)
    return [float(a+F(offset)*b) for a,b in zip(p,n)]
def expected_points(h,source_height=2,offset=OFFSET,flat=False):
    return [point(x,y,h,d,flat) for domain in (RIM,BORE) for d in (F(offset),F(offset)+THICK)
            for x,y in rings(domain,F(h)/F(source_height))]
def source_program(h=2,flat=False):
    p=json.loads(RAW.read_text())
    for i,v in enumerate(p['steps'][0]['action']['params']['positions']):
        if i//4%2:v[2]+=float(F(h)-2)
        if flat:v[2]-=.75*v[0]
    return p
def program_case(h=.5,source_height=2,offset=OFFSET,flat=False,error=0):
    p=source_program(source_height,flat)
    p['steps'].append(dict(name='spacer',action=dict(kind='edit',target=target(),operation=dict(kind='extrude_section',params=controls(h,offset,flat,error)))))
    return p
def face_ids(c,name):
    rows=c.call(dict(command='resolve',name=name))['references']
    assert all(r['entity']['kind']=='face' for r in rows)
    return {r['entity']['id'] for r in rows}
def sources(c):return face_ids(c,'port.faces')
def subset(mesh,face_ids):
    f={str(i):mesh['faces'][str(i)] for i in face_ids};v={str(v) for f in f.values() for v in f['vertices']}
    e={i:e for i,e in mesh['edges'].items() if all(str(x) in v for x in e['vertices'])}
    return dict(vertices={i:mesh['vertices'][i] for i in v},faces=f,edges=e,next_id=0,
                game_attributes={name:{i:rows[i] for i in f if i in rows} for name,rows in mesh.get('game_attributes',{}).items()})
def project(points,axis):
    values=[sum(F(x)*F(a) for x,a in zip(p,axis)) for p in points];return min(values),max(values)
def certificates(source,intended,actual,flat):
    axes=[(1,0,0),(0,1,0),(0,0,1),(0,0,1) if flat else NORMAL]
    s=[project(source,a) for a in axes];t=[project(intended,a) for a in axes];q=[project(actual,a) for a in axes]
    cert=[(x[1]<y[0] and x[1]<z[0]) or (y[1]<x[0] and z[1]<x[0]) for x,y,z in zip(s,t,q)]
    assert any(cert)
    return axes,s,q,cert
def triangles(f):
    if len(f['vertices'])==3:return [(0,1,2)]
    assert len(f['vertices'])==4 and f.get('quad_diagonal')=='zero_two'
    return [(0,1,2),(0,2,3)]

def uv_check(c,mesh,new,wall,hole,bottom,top,h,source_height,flat):
    """Readiness of new surfaces; intentional shared tiles, not atlas packing."""
    t=F(h)/F(source_height);x,y=rings(RIM,t)[2];u,v=rings(BORE,t)[2]
    tilt=F(1) if flat else F(5,4);S=float(max(2*x*tilt,2*y))
    perimeter={False:float(4*(x*tilt+y)),True:float(4*(u*tilt+v))}
    corners={};minimum=math.inf;cap_error=strip_error=0.
    for fid in new:
        f=mesh['faces'][str(fid)];uv=f['corner_uvs'];p=[mesh['vertices'][str(v)] for v in f['vertices']]
        assert len(uv)==len(p) and all(all(math.isfinite(x) for x in q) for q in uv)
        for tri in triangles(f):
            a,b,d=[uv[i] for i in tri];det=(b[0]-a[0])*(d[1]-a[1])-(b[1]-a[1])*(d[0]-a[0])
            assert det>0;minimum=min(minimum,det/2)
        if fid in wall:
            assert len(p)==4
            du=math.dist(p[0],p[1])/perimeter[fid in hole]
            expected=[(uv[1][0]-uv[0][0],du),(uv[2][0]-uv[3][0],du),(uv[2][1]-uv[1][1],1.),
                      (uv[3][1]-uv[0][1],1.),(uv[1][1]-uv[0][1],0.),(uv[2][0]-uv[1][0],0.)]
            for a,b in expected:strip_error=max(strip_error,abs(a-b));assert abs(a-b)<2e-7
        else:
            assert fid in bottom|top and len(p)==3
            for a,b in [(0,1),(1,2),(2,0)]:
                error=abs(math.dist(uv[a],uv[b])/math.dist(p[a],p[b])*S-1)
                cap_error=max(cap_error,error);assert error<2e-5
        assert all(-1e-7<=a<=1+1e-7 and -1e-7<=b<=1+1e-7 for a,b in uv)
        for a,b in zip(range(len(p)),list(range(1,len(p)))+[0]):
            pair=tuple(sorted((f['vertices'][a],f['vertices'][b])))
            corners.setdefault(pair,[]).append((fid,{f['vertices'][a]:uv[a],f['vertices'][b]:uv[b]}))
    vertices={v for fid in new for v in mesh['faces'][str(fid)]['vertices']}
    edges=[e for e in mesh['edges'].values() if all(v in vertices for v in e['vertices'])]
    assert len(edges)==40;seams=wraps=0
    for e in edges:
        pair=tuple(sorted(e['vertices']));adj=corners[pair];assert len(adj)==2 and e['crease']==0
        capwall=(adj[0][0] in wall)!=(adj[1][0] in wall)
        discontinuity=any(adj[0][1][v]!=adj[1][1][v] for v in pair)
        assert e['seam'] is (capwall or discontinuity)
        seams+=int(e['seam']);wraps+=int(not capwall and discontinuity)
    assert seams==18 and wraps==2
    options=dict(channel=0,texture_size=[1024,1024],limits=dict(maximum_degenerate_triangles=0,maximum_mirrored_triangles=0),hotspot_limit=0)
    q=c.call(dict(command='assess_uv_quality',expected_revision=c.revision,selection='spacer.faces',options=options))
    assert q['read_only'] is True and q['report']['passed'] is True
    return dict(scope='generated spacer.faces only',positive_uv_triangles=32,seams=seams,wrap_seams=wraps,
                minimum_uv_area=minimum,cap_uniform_metric_relative_error=cap_error,wall_normalized_strip_error=strip_error,
                intentionally_shared_tiles=True,uv_quality_passed=True)

def measure(c,h=.5,source_height=2,offset=OFFSET,flat=False):
    mesh=c.call(dict(command='get_mesh'))['mesh'];st=c.inspect()['mesh']
    assert (len(mesh['vertices']),len(mesh['edges']),len(mesh['faces']))==(32,72,40)
    assert st['triangles']==64 and st['components']==2 and st['boundary_edges']==0 and st['euler_characteristic']==0
    new=face_ids(c,'spacer.faces');bottom=face_ids(c,'spacer.bottom');top=face_ids(c,'spacer.top')
    wall=face_ids(c,'spacer.walls');outer=face_ids(c,'spacer.outer_walls');hole=face_ids(c,'spacer.hole_0')
    assert tuple(map(len,(new,bottom,top,wall,outer,hole)))==(24,8,8,8,4,4)
    assert bottom.isdisjoint(top) and new==bottom|top|wall and wall==outer|hole and outer.isdisjoint(hole)
    source=sources(c);assert face_ids(c,'spacer.untouched')==source and new.isdisjoint(source)
    region,=c.inspect_section(target(),plane(h,flat))['report']['regions']
    assert face_ids(c,'spacer.section_sources')==set(region['source_faces']) and len(region['source_faces'])==8
    new_vertices={v for fid in new for v in mesh['faces'][str(fid)]['vertices']}
    actual=[mesh['vertices'][str(v)] for v in new_vertices];wanted=expected_points(h,source_height,offset,flat)
    assert len(actual)==len(wanted)==16 and sorted(actual)==sorted(wanted)
    old_points=[p for i,p in mesh['vertices'].items() if int(i) not in new_vertices]
    axes,s,q,cert=certificates(old_points,wanted,actual,flat)
    added=area(h,source_height,flat)*THICK;whole=source_volume(source_height)+added;observed=volume(mesh)
    assert abs(observed-float(whole))<1e-12 and abs(st['signed_volume']-observed)<1e-12
    assert all(mesh['faces'][str(fid)]['material']==71 and mesh['faces'][str(fid)].get('shading','flat')=='flat' for fid in new)
    assert all(str(fid) not in mesh.get('game_attributes',{}).get(channel,{}) for fid in new for channel in ['uv1','colors'])
    assert all(len(mesh['faces'][str(fid)]['vertices'])==4 and mesh['faces'][str(fid)].get('quad_diagonal')=='zero_two' for fid in wall)
    uv=uv_check(c,mesh,new,wall,hole,bottom,top,h,source_height,flat)
    # Keep the ray's origin inside a certified gap, including one-f32-ULP gaps.
    n=(F(0),F(0),F(1)) if flat else NORMAL;margin=F(1,8)
    for a,b,valid,axis in zip(s,q,cert,axes):
        if not valid:continue
        dot=sum(F(x)*F(y) for x,y in zip(n,axis))
        if a[1]<b[0] and dot>0:margin=min(margin,(b[0]-a[1])/(2*dot))
        if b[1]<a[0] and dot<0:margin=min(margin,(a[0]-b[1])/(-2*dot))
        break
    t=F(h)/F(source_height);x,_=rings(RIM,t)[2];u,_=rings(BORE,t)[2]
    band=c.call(dict(command='ray_cast',origin=point((x+u)/2,F(0),h,F(offset)-margin,flat),direction=list(map(float,n))))['hit']
    assert band is not None and band['face'] in bottom and abs(band['distance']-float(margin))<1e-10
    bore=c.call(dict(command='ray_cast',origin=point(F(0),F(0),h,F(offset)-margin,flat),direction=list(map(float,n))))['hit']
    assert bore is None or (bore['face'] not in new and bore['distance']>float(margin+THICK))
    return mesh,dict(plane_height=str(F(h)),source_height=str(F(source_height)),start_offset=str(F(offset)),
        source_volume=str(source_volume(source_height)),true_plane_area=str(area(h,source_height,flat)),added_volume=str(added),
        expected_whole_volume=str(whole),actual_whole_volume=observed,world_vertices=hashed(sorted(actual)),
        separating_directions=cert,section_sources=8,material_band_ray=True,bore_ray_clear_through_spacer=True,uv=uv)

def reject(c,request):
    before=c.call(dict(command='get_mesh'))['mesh'];rev=c.revision
    try:c.call(request)
    except KernelError as e:
        assert c.revision==rev;assert_polymesh_f32_exact(before,c.call(dict(command='get_mesh'))['mesh']);return e.response
    raise AssertionError('unsupported geometry accepted')
def old_rejection(binary,path,command):
    if binary is None:return None
    with Client(binary,reference=True) as old:
        try:old.call(dict(command=command,expected_revision=0,path=str(path),detail='compact'))
        except KernelError as e:
            text=str(e);assert 'extrude_section_v1' in text or 'unknown variant '+chr(96)+'extrude_section'+chr(96) in text,text
            assert e.response['revision']==0;return dict(rejected=True,diagnostic=text)
    raise AssertionError('frozen old reader accepted retained new operation')

def run(binary,folder,reference,old_reader):
    folder.mkdir();c=TrackedClient(binary,folder,reference)
    try:
        caps=c.call(dict(command='capabilities'));assert (caps['backend']=='explicit-reference')==reference
        if not reference:assert caps.get('adapter') is not None
        for detail in ['compact','full']:c.describe_operation('extrude_section',detail=detail)
        p=json.loads(FIXTURE.read_text());source=copy.deepcopy(p);source['steps'].pop()
        c.apply([dict(command='define_program',program=source)],request_id='source')
        frozen=c.call(dict(command='get_mesh'))['mesh'];legacy=next(iter(json.loads((FOLDER/'legacy-manual-spacers.json').read_text()).values()))
        assert hashed(frozen)==legacy['source_mesh']
        c.apply([dict(command='replace_program',program=p)],request_id='spacer');meshes=[];poses=[]
        for h in [F(1,2),F(3,2)]:
            if h==F(3,2):
                changes=[dict(command='set_parameters',values=dict(plane_height=float(h)))]
                before=c.call(dict(command='get_mesh'))['mesh']
                with c.prepare(changes,request_id='new-section',detail='compact') as pending:
                    assert pending.result['preview']==dict(vertices=32,edges=72,faces=40)
                    assert_polymesh_f32_exact(before,c.call(dict(command='get_mesh'))['mesh']);pending.commit()
                replay=c.call(dict(command='apply',expected_revision=pending.result['base_revision'],request_id='new-section',commands=changes,detail='compact'))
                assert replay['receipt']['replayed'] is True
            mesh,row=measure(c,h);old=legacy['manual_world_space_spacers'][len(poses)]
            assert row['world_vertices']==old['world_vertices'] and row['added_volume']==old['volume']
            meshes.append(mesh);poses.append(row)
        c.apply([dict(command='set_parameters',values=dict(source_height=4.))],request_id='taller-source')
        mesh,row=measure(c,F(3,2),4);meshes.append(mesh);poses.append(row)
        before=c.call(dict(command='get_mesh'))['mesh']
        revised=copy.deepcopy(p);revised['parameters']['plane_height']['value']=1.5;revised['parameters']['source_height']['value']=4
        revised['steps'][0]['name']='private_port';revised['steps'][1]['action']['target']=target('private_port')
        with c.prepare([dict(command='replace_program',program=revised)],request_id='private-source',detail='compact') as private:
            reject(c,dict(command='inspect_section',expected_revision=c.revision,target=target('private_port'),plane=plane(1.5)))
            region,=private.inspect_section(target('private_port'),plane(1.5))['report']['regions']
            material=dict(source=dict(kind='query',query=dict(kind='material',material=13)),entity_kind='face',min_count=16,max_count=16)
            allowed={r['id'] for r in private.inspect(material)['region']['entities']}
            assert len(region['source_faces'])==8 and set(region['source_faces'])<=allowed
            assert_polymesh_f32_exact(before,c.call(dict(command='get_mesh'))['mesh'])
        for name,values in [('overlap',dict(start_offset=0.)),('thin',dict(thickness=0.)),('bound',dict(coordinate_bound=1.))]:
            reject(c,dict(command='apply',expected_revision=c.revision,request_id=name,commands=[dict(command='set_parameters',values=values)]))
        partial=copy.deepcopy(p);partial['steps'][1]['action']['target']=target(count=15,role='group_partial')
        reject(c,dict(command='apply',expected_revision=c.revision,request_id='partial',commands=[dict(command='replace_program',program=partial)]))
        multi=copy.deepcopy(p);other=copy.deepcopy(multi['steps'][0]);other['name']='other_port'
        for q in other['action']['params']['positions']:q[1]+=8
        multi['steps'].insert(1,other)
        multi['steps'][2]['action']['target']=dict(source=dict(kind='union',targets=[target(),target('other_port')]),entity_kind='face',min_count=32,max_count=32)
        reject(c,dict(command='apply',expected_revision=c.revision,request_id='multi-region',commands=[dict(command='replace_program',program=multi)]))
        path=folder/'spacer.native.json';c.call(dict(command='save_compact',path=str(path)))
        result=dict(backend=caps['backend'],adapter=caps.get('adapter'),poses=poses,source_frozen_hash=hashed(frozen),
                    private_candidate_only_target=True,source_edit_recomputed=True,replay=True,invalid_cases_atomic=True,
                    old_reader=old_rejection(old_reader,path,'load'))
    finally:(folder/'stderr.log').write_text(c.stderr_tail());c.close();c.trace.close()
    with Client(binary,reference=reference) as reopened:
        reopened.call(dict(command='load',expected_revision=0,path=str(path),detail='compact'))
        assert_polymesh_f32_exact(mesh,reopened.call(dict(command='get_mesh'))['mesh'])
    result['native_reopen_exact']=True
    return result,meshes

def routes(binary,folder,reference):
    folder.mkdir();records=[];outputs=[]
    for direct in [False,True]:
        out=folder/('direct' if direct else 'selected');out.mkdir();c=TrackedClient(binary,out,reference)
        try:
            c.apply([dict(command='define_program',program=json.loads(RAW.read_text())),dict(command='bake_program')],request_id='source')
            edge_target=dict(source=dict(kind='edges',target=target()),entity_kind='edge',min_count=32,max_count=32)
            c.apply([dict(command='apply_to_target',target=target(),operation=dict(kind='game',edit=dict(kind='project_uv',channel=1,projection=dict(kind='planar',origin=[0,0,0],u=[1,0,0],v=[0,0,1])))),
                     dict(command='apply_to_target',target=target(),operation=dict(kind='game',edit=dict(kind='set_colors',rgba=[.125,.5,.75,1.]))),
                     dict(command='apply_to_target',target=edge_target,operation=dict(kind='set_edge_attributes',seam=True,crease=.375))],request_id='source-fields')
            before=c.call(dict(command='get_mesh'))['mesh'];old=sources(c)
            command=dict(command='operation',operation=dict(kind='extrude_section',parameters=dict(faces=sorted(old),params=controls())),output_prefix='spacer') if direct else dict(command='apply_to_target',target=target(),operation=dict(kind='extrude_section',params=controls()),output_prefix='spacer')
            c.apply([command],request_id='spacer');after,row=measure(c)
            assert_polymesh_f32_exact(subset(before,old),subset(after,old));assert sources(c)==old
            records.append(dict(direct=direct,all_source_ids_fields_and_edge_order_exact=True,measurement=row));outputs.append(after)
        finally:(out/'stderr.log').write_text(c.stderr_tail());c.close();c.trace.close()
    return records,outputs

def guard_cases(binary,folder,reference):
    folder.mkdir();records=[]
    cases=[('normal_only',False,F(1,2),F(2),F(5,4),True),('negative',False,F(3,2),F(2),-F(5,2),True),
           ('x_only',False,F(15,4),F(12),OFFSET,True),('embedded',True,F(1,2),F(2),F(1,8),False),
           ('contact',True,F(1,2),F(2),F(3,2),False),('binary64_gap_closes',True,F(1,2),F(2),F(3,2)+F(1,2**51),False),
           ('one_f32_ulp_gap',True,F(1,2),F(2),F(3,2)+F(1,2**22),True)]
    for name,flat,h,source_height,offset,accepted in cases:
        out=folder/name;out.mkdir();c=TrackedClient(binary,out,reference)
        try:
            c.apply([dict(command='define_program',program=source_program(source_height,flat))],request_id='source')
            p=program_case(h,source_height,offset,flat,1e-6 if name=='binary64_gap_closes' else 0)
            request=dict(command='apply',expected_revision=c.revision,request_id='spacer',commands=[dict(command='replace_program',program=p)])
            if accepted:
                c.call(request);_,row=measure(c,h,source_height,offset,flat)
                if name=='normal_only':assert row['separating_directions']==[False,False,False,True]
                if name=='x_only':assert row['separating_directions']==[True,False,False,False]
            else:row=dict(diagnostic=reject(c,request))
            records.append(dict(case=name,accepted=accepted,result=row))
        finally:(out/'stderr.log').write_text(c.stderr_tail());c.close();c.trace.close()
    return records

def asset(binary,folder,reference,old_reader):
    with Client(binary,reference=reference) as c:
        c.call(dict(command='asset_begin',expected_revision=0))
        c.call(dict(command='asset_apply',expected_revision=0,request_id='part',commands=[dict(command='define_part',name='port_and_spacer',program=json.loads(FIXTURE.read_text()))]))
        c.call(dict(command='asset_apply',expected_revision=1,request_id='source-edit',commands=[dict(command='edit_part',part='port_and_spacer',commands=[dict(command='set_parameters',values=dict(plane_height=1.5,source_height=4))])]))
        mesh=c.call(dict(command='asset_get_mesh',part='port_and_spacer'))['mesh']
        assert abs(volume(mesh)-float(source_volume(4)+area(F(3,2),4)*THICK))<1e-12
        path=folder/'spacer.asset.native.json';c.call(dict(command='asset_save_compact',path=str(path)))
    with Client(binary,reference=reference) as c:
        c.call(dict(command='asset_load',expected_revision=0,path=str(path),detail='compact'))
        assert_polymesh_f32_exact(mesh,c.call(dict(command='asset_get_mesh',part='port_and_spacer'))['mesh'])
    return dict(native_reopen_exact=True,old_reader=old_rejection(old_reader,path,'asset_load'))

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli');p.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    p.add_argument('--old-reader',type=Path);p.add_argument('--out',type=Path,required=True)
    a=p.parse_args();binary=a.binary.resolve();out=a.out.resolve();out.mkdir(parents=True,exist_ok=False)
    report=dict(status='running',timings=False,binary_sha256=digest(binary),fixture_sha256=digest(FIXTURE),raw_source_sha256=digest(RAW),executors={});meshes={}
    try:
        for ref in ([True,False] if a.mode=='both' else [a.mode=='reference']):
            name='reference' if ref else 'gpu';folder=out/name;result,meshes[name]=run(binary,folder,ref,a.old_reader)
            result['routes'],more=routes(binary,folder/'routes',ref);meshes[name]+=more
            result['controls']=guard_cases(binary,folder/'controls',ref);result['asset']=asset(binary,folder,ref,a.old_reader);report['executors'][name]=result
        if a.mode=='both':report['cpu_gpu_pairs']=[assert_polymesh_f32_exact(x,y) for x,y in zip(meshes['reference'],meshes['gpu'])]
        report['status']='passed'
    except BaseException as error:report.update(status='failed',error=repr(error));raise
    finally:write_json(out/'report.json',report)
    print(out/'report.json')

if __name__=='__main__':main()
