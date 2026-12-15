#!/usr/bin/env python3
"""Untimed logical two-port shell, editable rims, fields and recovery proof.

Source dimensions and earlier observations are frozen. Geometry expectations use
independent piecewise-profile integration and source boundary coordinates.
"""
import argparse
import copy
import json
import math
import struct
from pathlib import Path
from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from review_edge_path_sweep import TrackedClient, refs
from review_cap_boundary_region import volume
from mesh_kernel import Client, KernelError

FOLDER=ROOT/'docs/examples/shell-holed-sheet'
FIXTURE=FOLDER/'program.json'
RIMS=[dict(kind='straight'),dict(kind='chamfer',width=1/16),dict(kind='round',width=1/16,segments=3)]

def target():
    return dict(source=dict(kind='output',step='panel',role='faces'),entity_kind='face',min_count=1,max_count=1)
def params(rim,t=.25):
    return dict(thickness=t,material=7,rim=copy.deepcopy(rim))
def program(rim,triangulated=False):
    p=json.loads(FIXTURE.read_text())
    authored_rim=copy.deepcopy(rim)
    if 'width' in rim:
        p['parameters']['rim_width']['value']=rim['width']
        authored_rim['width']=dict(parameter='rim_width')
    p['steps'][-1]['action']['operation']['params']['rim']=authored_rim
    if triangulated:
        p['steps'].insert(1,dict(name='facets',action=dict(kind='edit',target=target(),operation=dict(kind='triangulate_faces'))))
        p['steps'][-1]['action']['target']=dict(source=dict(kind='output',step='facets',role='faces'),entity_kind='face',min_count=14,max_count=14)
        p['steps'][-1]['action']['operation']['kind']='shell_finish'
    return p
def profile(rim,t):
    w=rim.get('width',0)
    if w==0:return [(0.,0.),(t,0.)]
    top=[(0.,w)]
    for j in range(1,rim.get('segments',1)+1):
        theta=math.pi*j/(2*rim.get('segments',1))
        top.append((w*(1-math.cos(theta)),w*(1-math.sin(theta))))
    return top+[(t-z,s) for z,s in reversed(top)]
def area(s):return 37-36*s-4*s*s
def expected_volume(rim,t):
    curve=profile(rim,t)
    return sum((zb-za)*(area(a)+4*area((a+b)/2)+area(b))/6 for (za,a),(zb,b) in zip(curve,curve[1:]))
def f32(x):return struct.unpack('>f',struct.pack('>f',x))[0]
def payload(rows):return [[struct.pack('>f',x).hex() for x in row] for row in rows]
def expected_points(rim,t):
    result=[]
    for z,s in profile(rim,t):
        # Outer CCW and holes CW; correspondence is measured independently.
        for cx,cy,hx,hy,hole in [(0,0,4,2.5,False),(-2,0,1,.5,True),(2,0,.5,.5,True)]:
            hx+=s if hole else -s;hy+=s if hole else -s
            for x,y in [(-hx,-hy),(hx,-hy),(hx,hy),(-hx,hy)]:
                result.append([cx+x,cy+y,-z])
    return result

def measure(c,rim,t):
    mesh=c.call(dict(command='get_mesh'))['mesh'];inspection=c.inspect();stats=inspection['mesh']
    strips=dict(straight=1,chamfer=3,round=7)[rim['kind']]
    counts=(12*(strips+1),24*strips+12,12*strips+2)
    assert tuple(len(mesh[k]) for k in ['vertices','edges','faces'])==counts
    assert stats['triangles']==28+24*strips
    assert stats['boundary_edges']==0 and stats['components']==1 and stats['euler_characteristic']==-2
    wanted=expected_volume(rim,t);actual=volume(mesh)
    assert abs(actual-wanted)<2e-6 and abs(stats['signed_volume']-actual)<1e-10
    roles={name:set(refs(c,'case.'+name,'face',n)) for name,n in [
        ('front',1),('back',1),('rim',12*strips),('faces',12*strips+2),('hole_rims',8*strips),
        ('hole_rims.switch',4*strips),('hole_rims.lead',4*strips),('other_rims',4*strips)]}
    assert inspection['outputs']['case.untouched']['entities']==[]
    assert roles['hole_rims'].isdisjoint(roles['other_rims'])
    assert roles['rim']==roles['hole_rims']|roles['other_rims']
    assert roles['hole_rims']==roles['hole_rims.switch']|roles['hole_rims.lead']
    assert roles['faces']==roles['rim']|roles['front']|roles['back']
    assert sum(bool(f.get('hole_starts')) for f in mesh['faces'].values())==2
    for name in ['front','back']:
        f=mesh['faces'][str(next(iter(roles[name])))]
        assert f['hole_starts']==[4,8] and f['hole_names']==['switch','lead']
    points=list(mesh['vertices'].values());wanted_points=expected_points(rim,t)
    assert len(points)==len(wanted_points)
    # Conservative independently authored coordinate expectation; round controls
    # deliberately use the existing represented f32 shell contract.
    error=max(min(math.dist(p,q) for q in wanted_points) for p in points)
    reverse_error=max(min(math.dist(p,q) for q in points) for p in wanted_points)
    assert max(error,reverse_error)<5e-7
    hits=[]
    for origin,direction,role,distance in [
        ([0,0,1],[0,0,-1],'front',1.),([-2,0,-t/2],[1,0,0],'hole_rims.switch',1.),
        ([2,0,-t/2],[1,0,0],'hole_rims.lead',.5),([0,0,-t/2],[0,-1,0],'other_rims',2.5)]:
        hit=c.call(dict(command='ray_cast',origin=origin,direction=direction))['hit']
        assert hit is not None and hit['face'] in roles[role] and abs(hit['distance']-distance)<2e-7
        hits.append(dict(role=role,distance=hit['distance']))
    for x in [-2,2]:
        assert c.call(dict(command='ray_cast',origin=[x,0,1],direction=[0,0,-1]))['hit'] is None
    for fid in roles['rim']:
        f=mesh['faces'][str(fid)]
        assert f['material']==7 and f.get('shading','flat')=='flat'
    return mesh,dict(profile=rim,thickness=t,vertices=counts[0],edges=counts[1],logical_faces=counts[2],
        physical_triangles=stats['triangles'],logical_holed_faces=2,expected_volume=wanted,measured_volume=actual,
        max_independent_profile_corner_error=max(error,reverse_error),rays=hits,ports_open=True,named_partition=True)

def reject(c,request):
    before=c.call(dict(command='get_mesh'))['mesh'];revision=c.revision
    try:c.call(request)
    except KernelError as error:
        assert c.revision==revision;assert_polymesh_f32_exact(before,c.call(dict(command='get_mesh'))['mesh']);return error.response
    raise AssertionError('unsupported shell accepted')
def reject_old(binary,path,command):
    if binary is None:return None
    with Client(binary,reference=True) as c:
        try:c.call(dict(command=command,expected_revision=0,path=str(path),detail='compact'))
        except KernelError as error:
            text=str(error);assert 'shell_holed_sheet_v1' in text or 'unknown variant '+chr(96)+'shell_holed_sheet'+chr(96) in text,text
            assert error.response['revision']==0;return dict(rejected=True,diagnostic=text)
    raise AssertionError('old reader accepted retained logical-hole shell')
def run(binary,folder,reference,old_reader):
    folder.mkdir();c=TrackedClient(binary,folder,reference);meshes=[];rows=[]
    try:
        caps=c.call(dict(command='capabilities'))
        assert (caps['backend']=='explicit-reference')==reference
        if not reference:assert caps.get('adapter') is not None
        assert caps['shell_finishing']['shell_holed_sheet']['native_capability']=='shell_holed_sheet_v1'
        for detail in ['compact','full']:c.describe_operation('shell_holed_sheet',detail=detail)
        for index,rim in enumerate(RIMS):
            name=rim['kind'];p=program(rim)
            c.apply([dict(command='define_program' if index==0 else 'replace_program',program=p)],request_id=name)
            for t in [.25,.375]:
                if t==.375:
                    change=[dict(command='set_parameters',values=dict(thickness=t))]
                    before=c.call(dict(command='get_mesh'))['mesh']
                    with c.prepare(change,request_id=name+'-thicker',detail='compact') as pending:
                        assert pending.result['preview']=={k:len(before[k]) for k in ['vertices','edges','faces']}
                        assert_polymesh_f32_exact(before,c.call(dict(command='get_mesh'))['mesh']);pending.commit()
                    replay=c.call(dict(command='apply',expected_revision=pending.result['base_revision'],request_id=name+'-thicker',commands=change,detail='compact'))
                    assert replay['receipt']['replayed'] is True
                mesh,row=measure(c,rim,t);meshes.append(mesh);rows.append(row)
                write_json(folder/(name+'-'+str(t)+'.mesh.json'),mesh)
        # The old API's input boundary remains unchanged and refuses atomically.
        bad=program(RIMS[-1]);bad['steps'][-1]['action']['operation']['kind']='shell_finish'
        legacy=reject(c,dict(command='apply',expected_revision=c.revision,request_id='legacy-holes',commands=[dict(command='replace_program',program=bad)]))
        assert 'without polygon holes' in json.dumps(legacy)
        for name,values in [('width',dict(thickness=.125,rim_width=.125)),('zero',dict(thickness=0))]:
            reject(c,dict(command='apply',expected_revision=c.revision,request_id='invalid-'+name,commands=[dict(command='set_parameters',values=values)]))
        path=folder/'shell.native.json';c.call(dict(command='save_compact',path=str(path)))
        result=dict(backend=caps['backend'],adapter=caps.get('adapter'),measurements=rows,
                    replay=True,rejections_atomic=True,legacy_hole_refusal=legacy,
                    old_reader=reject_old(old_reader,path,'load'))
    finally:(folder/'stderr.log').write_text(c.stderr_tail());c.close();c.trace.close()
    with Client(binary,reference=reference) as c:
        c.call(dict(command='load',expected_revision=0,path=str(path),detail='compact'))
        assert_polymesh_f32_exact(mesh,c.call(dict(command='get_mesh'))['mesh'])
    result['native_reopen_exact']=True
    # Actual legacy triangulated outputs are measured separately; no recorded
    # comparison is overwritten or counted as a new acceptance run.
    old=[]
    for rim in RIMS:
        with Client(binary,reference=reference) as c:
            c.apply([dict(command='define_program',program=program(rim,True))],request_id='triangulated')
            m=c.call(dict(command='get_mesh'))['mesh']
            assert not any(f.get('hole_starts') for f in m['faces'].values())
            i=RIMS.index(rim)*2
            # Position equality is independent of face topology/IDs.
            assert sorted(m['vertices'].values())==sorted(meshes[i]['vertices'].values())
            assert abs(volume(m)-rows[i]['expected_volume'])<2e-6
            old.append(dict(profile=rim['kind'],logical_faces=len(m['faces']),volume=volume(m),same_world_vertex_set=True))
    result['current_legacy_comparators']=old
    return result,meshes

def routes(binary,folder,reference):
    folder.mkdir();rows=[];meshes=[]
    for direct in [False,True]:
        out=folder/('direct' if direct else 'named');out.mkdir();c=TrackedClient(binary,out,reference)
        try:
            p=program(RIMS[-1]);p['steps'].pop()
            c.apply([dict(command='define_program',program=p),dict(command='bake_program')],request_id='panel')
            operations=[dict(kind='set_material',material=11),dict(kind='set_face_shading',shading='smooth'),
                dict(kind='set_corner_uvs',uvs=[[i/16,i/32] for i in range(12)]),
                dict(kind='game',edit=dict(kind='project_uv',channel=1,projection=dict(kind='planar',origin=[.25,.5,0],u=[2,0,0],v=[0,3,0]))),
                dict(kind='game',edit=dict(kind='set_colors',rgba=[.125,.375,.625,.875]))]
            operations[2]['uvs'][0][0]=-0.
            c.apply([dict(command='apply_to_target',target=target(),operation=operation) for operation in operations],request_id='fields')
            before=c.call(dict(command='get_mesh'))['mesh'];source,=refs(c,'panel.faces','face',1)
            if direct:
                command=dict(command='operation',operation=dict(kind='shell_holed_sheet',parameters=dict(faces=[source],params=params(RIMS[-1]))),output_prefix='case')
            else:
                command=dict(command='apply_to_target',target=target(),operation=dict(kind='shell_holed_sheet',params=params(RIMS[-1])),output_prefix='case')
            c.apply([command],request_id='shell');after,row=measure(c,RIMS[-1],.25)
            front,=refs(c,'case.front','face',1);back,=refs(c,'case.back','face',1)
            assert front==source and refs(c,'panel.faces','face',1)==[source]
            f=after['faces'][str(front)];b=after['faces'][str(back)];old=before['faces'][str(source)]
            assert f['vertices']==old['vertices'] and f['material']==b['material']==11
            assert f['shading']==b['shading']=='smooth' and payload(f['corner_uvs'])==payload(old['corner_uvs'])
            order=[i for a,z in [(0,4),(4,8),(8,12)] for i in reversed(range(a,z))]
            assert payload(b['corner_uvs'])==payload([old['corner_uvs'][i] for i in order])
            for channel in ['uv1','colors']:
                original=before['game_attributes'][channel][str(source)]
                assert payload(after['game_attributes'][channel][str(front)])==payload(original)
                assert payload(after['game_attributes'][channel][str(back)])==payload([original[i] for i in order])
            for slot,i in enumerate(order):
                a=after['vertices'][str(f['vertices'][i])];z=after['vertices'][str(b['vertices'][slot])]
                assert payload([a[:2]])==payload([z[:2]]) and a[2]-z[2]==.25
            for fid in refs(c,'case.rim','face',84):
                face=after['faces'][str(fid)]
                assert payload(after['game_attributes']['uv1'][str(fid)])==payload(face['corner_uvs'])
                assert all(v==[.125,.375,.625,.875] for v in after['game_attributes']['colors'][str(fid)])
            rows.append(dict(direct=direct,source_front_ids_and_fields_exact=True,back_each_ring_channel_permutation_exact=True,measurement=row));meshes.append(after)
        finally:(out/'stderr.log').write_text(c.stderr_tail());c.close();c.trace.close()
    return rows,meshes

def asset(binary,folder,reference,old_reader):
    with Client(binary,reference=reference) as c:
        c.call(dict(command='asset_begin',expected_revision=0))
        c.call(dict(command='asset_apply',expected_revision=0,request_id='plate',commands=[dict(command='define_part',name='plate',program=program(RIMS[-1]))]))
        c.call(dict(command='asset_apply',expected_revision=1,request_id='thicker',commands=[dict(command='edit_part',part='plate',commands=[dict(command='set_parameters',values=dict(thickness=.375))])]))
        mesh=c.call(dict(command='asset_get_mesh',part='plate'))['mesh']
        assert len(mesh['faces'])==86 and abs(volume(mesh)-expected_volume(RIMS[-1],.375))<2e-6
        path=folder/'shell.asset.native.json';c.call(dict(command='asset_save_compact',path=str(path)))
    with Client(binary,reference=reference) as c:
        c.call(dict(command='asset_load',expected_revision=0,path=str(path),detail='compact'))
        assert_polymesh_f32_exact(mesh,c.call(dict(command='asset_get_mesh',part='plate'))['mesh'])
    return dict(native_reopen_exact=True,old_reader=reject_old(old_reader,path,'asset_load'))

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    p.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    p.add_argument('--old-reader',type=Path);p.add_argument('--out',type=Path,required=True)
    a=p.parse_args();out=a.out.resolve();out.mkdir(parents=True,exist_ok=False);binary=a.binary.resolve()
    report=dict(status='running',timings=False,binary_sha256=digest(binary),fixture_sha256=digest(FIXTURE),
                earlier_observations_sha256=digest(FOLDER/'legacy-controls.json'),executors={});meshes={}
    try:
        for reference in ([True,False] if a.mode=='both' else [a.mode=='reference']):
            name='reference' if reference else 'gpu';folder=out/name
            result,meshes[name]=run(binary,folder,reference,a.old_reader)
            result['routes'],extra=routes(binary,folder/'routes',reference);meshes[name]+=extra
            result['asset']=asset(binary,folder,reference,a.old_reader);report['executors'][name]=result
        if a.mode=='both':
            assert len(meshes['reference'])==len(meshes['gpu'])
            report['cpu_gpu_pairs']=[assert_polymesh_f32_exact(x,y) for x,y in zip(meshes['reference'],meshes['gpu'])]
        report['status']='passed'
    except BaseException as error:report.update(status='failed',error=repr(error));raise
    finally:write_json(out/'report.json',report)
    print(out/'report.json')

if __name__=='__main__':main()
