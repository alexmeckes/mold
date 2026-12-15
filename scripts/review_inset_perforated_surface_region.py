#!/usr/bin/env python3
"""Untimed local traced two-port inset: source changes, physical controls and recovery."""
import argparse,copy,json,struct
from fractions import Fraction as F
from pathlib import Path
from review_attribute_quality import ROOT,assert_polymesh_f32_exact,write_json
from review_edge_path_sweep import TrackedClient,refs
from mesh_kernel import Client,KernelError
FOLDER=ROOT/'docs/examples/inset-perforated-surface-region'
FROZEN=ROOT/'crates/mesh-model/tests/fixtures/perforated-inset-two-ports.mesh.json'
def program():return json.loads((FOLDER/'program.json').read_text())
def source_program():
    p=program();p['steps'].pop();return p
def f32(x):return struct.unpack('>f',struct.pack('>f',x))[0]
def point(m,v):return tuple(F(f32(x)) for x in m['vertices'][str(v)])
def sub(a,b):return tuple(x-y for x,y in zip(a,b))
def dot(a,b):return sum(x*y for x,y in zip(a,b))
def cross(a,b):return(a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0])
def volume(m):
    total=F(0)
    for f in m['faces'].values():
        p=[point(m,v) for v in f['vertices']]
        tris=[(0,1,2)] if len(p)==3 else [(0,1,3),(1,2,3)] if f.get('quad_diagonal')=='one_three' else [(0,1,2),(0,2,3)]
        total+=sum(dot(p[a],cross(p[b],p[c])) for a,b,c in tris)/6
    return total
def role(c,name,kind,n):return refs(c,'rim.'+name,kind,n)
def measure(c,width,warp):
    m=c.call(dict(command='get_mesh'))['mesh'];s=c.inspect()['mesh']
    assert [s[k] for k in ('vertices','edges','faces','triangles','components','boundary_edges','euler_characteristic')]==[72,161,87,148,1,0,-2]
    names=[('faces',50),('cap',26),('band',24),('band_1',24),('outer_bands',16),('hole_bands.sensor',4),('hole_bands.coolant',4),('untouched',37)]
    roles={k:set(role(c,k,'face',n)) for k,n in names}
    assert roles['cap'].isdisjoint(roles['band']) and roles['faces']==roles['cap']|roles['band']
    bands=[roles[k] for k in ('outer_bands','hole_bands.sensor','hole_bands.coolant')]
    assert all(not a&b for i,a in enumerate(bands) for b in bands[i+1:]) and set.union(*bands)==roles['band']
    for level in (0,1):
        for suffix,n in [('',24),('.outer',16),('.holes.sensor',4),('.holes.coolant',4)]:
            for kind in ['edge','vertex']:role(c,('edges' if kind=='edge' else 'vertices')+f'.loop_{level}'+suffix,kind,n)
    for k in roles['faces']:
        f=m['faces'][str(k)];assert f['material']==13 and f.get('shading','flat')=='flat'
        assert m['game_attributes']['colors'][str(k)]==[[.25,.5,.75,1.]]*len(f['vertices'])
        assert f['corner_uvs']==m['game_attributes']['uv1'][str(k)]
    for x in [-1,1]:assert c.call(dict(command='ray_cast',origin=[x,0,4],direction=[0,0,-1]))['hit'] is None
    for origin,name in [([-0.5+width/2,0,4],'hole_bands.sensor'),([0.5-width/2,0,4],'hole_bands.coolant'),([2.5-width/2,0,4],'outer_bands')]:
        hit=c.call(dict(command='ray_cast',origin=origin,direction=[0,0,-1]))['hit'];assert hit is not None and hit['face'] in roles[name],(name,hit)
    # Depth zero stores the source-traced XY field at each represented guide.
    error=max(abs(float(point(m,v)[k])-uv[k]) for fid in roles['faces'] for v,uv in zip(m['faces'][str(fid)]['vertices'],m['faces'][str(fid)]['corner_uvs']) for k in (0,1))
    assert error<2e-6,error
    assert not c.call(dict(command='intersections'))['intersections']
    exact=volume(m);assert exact>0 and abs(float(exact)-s['signed_volume'])<1e-10
    return m,dict(width=width,warp=warp,physical_triangles=148,closed_genus_two=True,published_volume=str(exact),source_sampled_xy_error=error,both_ports_open=True,named_band_rays=True)
def reject(c,q):
    m=c.call(dict(command='get_mesh'))['mesh'];r=c.revision
    try:c.call(q)
    except KernelError as e:
        assert c.revision==r;assert_polymesh_f32_exact(m,c.call(dict(command='get_mesh'))['mesh']);return e.response
    raise AssertionError('unsupported inset accepted')
def old_reader(binary,path,command):
    if binary is None:return None
    with Client(binary,reference=True) as c:
        try:c.call(dict(command=command,expected_revision=0,path=str(path),detail='compact'))
        except KernelError as e:
            assert 'inset_perforated_surface_region' in str(e),e
            return dict(rejected=True,diagnostic=e.response)
    raise AssertionError('old reader accepted retained inset')
def run(binary,out,reference,old,reader_reference):
    out.mkdir();c=TrackedClient(binary,out,reference);meshes=[];rows=[]
    try:
        caps=c.call(dict(command='capabilities'));assert (caps['backend']=='explicit-reference')==reference
        if not reference:assert caps.get('adapter') is not None
        for detail in ['compact','full']:c.describe_operation('inset_perforated_surface_region',detail=detail)
        raw=json.loads((FOLDER/'frozen-source.program.json').read_text());c.apply([dict(command='define_program',program=raw)],request_id='raw-source')
        assert_polymesh_f32_exact(json.loads(FROZEN.read_text()),c.call(dict(command='get_mesh'))['mesh'])
        c.apply([dict(command='replace_program',program=program())],request_id='rim');m,row=measure(c,.0625,1.);meshes.append(m);rows.append(row)
        change=[dict(command='set_parameters',values=dict(width=.125,warp=.5))]
        with c.prepare(change,request_id='wider',detail='compact') as pending:
            assert pending.result['preview']==dict(vertices=72,edges=161,faces=87);assert_polymesh_f32_exact(m,c.call(dict(command='get_mesh'))['mesh']);pending.commit()
        assert c.call(dict(command='apply',expected_revision=pending.result['base_revision'],request_id='wider',commands=change))['receipt']['replayed'] is True
        m,row=measure(c,.125,.5);meshes.append(m);rows.append(row)
        bads=[]
        for mode in ['missing','duplicate','range','kind','width','unresolved-depth','budget','legacy']:
            p=program();op=p['steps'][-1]['action']['operation']
            if mode=='missing':op['holes']=[]
            elif mode=='duplicate':op['holes'][1]['target']=copy.deepcopy(op['holes'][0]['target'])
            elif mode=='range':op['holes'][0]['target']['min_count']=3
            elif mode=='kind':op['holes'][0]['target']['entity_kind']='face'
            elif mode=='width':op['params']['rings'][0]['width']=.5
            elif mode=='unresolved-depth':op['params']['rings'][0]['depth']=-.03125
            elif mode=='budget':op['params']['rings']=[dict(width=.03125,depth=0),dict(width=.0625,depth=0)]
            else:op['kind']='inset_surface_region';del op['holes'];del op['params']['direction']
            bads.append(reject(c,dict(command='apply',expected_revision=c.revision,request_id=mode,commands=[dict(command='replace_program',program=p)])))
        path=out/'rim.native.json';c.call(dict(command='save_compact',path=str(path)));result=dict(backend=caps['backend'],adapter=caps.get('adapter'),poses=rows,rollback=bads,replay=True,old_reader=old_reader(old,path,'load'))
    finally:(out/'stderr.log').write_text(c.stderr_tail());c.close();c.trace.close()
    with Client(binary, reference=reader_reference) as reader:
        reader.call(dict(command='load', expected_revision=0, path=str(path), detail='compact'))
        assert_polymesh_f32_exact(m, reader.call(dict(command='get_mesh'))['mesh'])
        loaded_revision = reader.revision
        reader.call(dict(command='undo', expected_revision=loaded_revision))
        _, restored = measure(reader, .0625, 1.)
        reader.call(dict(command='redo', expected_revision=reader.revision))
        reapplied, _ = measure(reader, .125, .5)
        assert_polymesh_f32_exact(m, reapplied)
        result.update(native_reopen_exact=True, reader_backend=reader.call(dict(command='capabilities'))['backend'],
                      restored_pose=restored, redo_revision=reader.revision)
    return result,meshes

def sloped(binary,reference):
    results=[];meshes=[];W=F(5,64)
    area=lambda w:(F(25,4)-2*w)*(3-2*w)-2*(F(5,4)+2*w)*(1+2*w)
    for depth in [F(0),-F(5,128)]:
        p=program();p['parameters']['width']['value']=float(W);p['parameters']['depth'].update(value=float(depth),min=-.0625,max=.0625)
        positions=p['steps'][0]['action']['params']['positions']
        for i,q in enumerate(positions):q[2]=.75*q[0] if i<24 else -4
        p['steps'][-1]['action']['operation']['params']['direction']=[-3,0,4]
        with Client(binary,reference=reference) as c:
            c.apply([dict(command='define_program',program=p)],request_id='sloped-rim');m=c.call(dict(command='get_mesh'))['mesh'];cap=refs(c,'rim.cap','face',26)
            actual={point(m,v) for fid in cap for v in m['faces'][str(fid)]['vertices']};expected=set()
            for q in positions[:24]:
                x,y,z=map(F,q);sx=sy=0
                if abs(x)==F(5,2):sx=-1 if x>0 else 1
                if abs(y)==F(3,2):sy=-1 if y>0 else 1
                for xc in [-1,1]:
                    if abs(x-xc)==abs(y)==F(1,2):sx=1 if x>xc else -1;sy=1 if y>0 else -1
                assert sx or sy
                expected.add((x+sx*W*F(4,5)-depth*F(3,5),y+sy*W,z+sx*W*F(3,5)+depth*F(4,5)))
            assert actual==expected,(actual-expected,expected-actual)
            wanted=52+depth*(area(0)+4*area(W/2)+area(W))/6;assert volume(m)==wanted
            results.append(dict(width=str(W),depth=str(depth),material_volume=str(wanted),exact_analytic_cap_points=True));meshes.append(m)
    return results,meshes

def asset(binary,out,reference,old,reader_reference):
    with Client(binary,reference=reference) as c:
        c.call(dict(command='asset_begin',expected_revision=0));c.call(dict(command='asset_apply',expected_revision=0,request_id='armor',commands=[dict(command='define_part',name='armor',program=program())]));c.call(dict(command='asset_apply',expected_revision=1,request_id='wider',commands=[dict(command='edit_part',part='armor',commands=[dict(command='set_parameters',values=dict(width=.125))])]));m=c.call(dict(command='asset_get_mesh',part='armor'))['mesh'];path=out/'rim.asset.native.json';c.call(dict(command='asset_save_compact',path=str(path)))
    with Client(binary, reference=reader_reference) as reader:
        reader.call(dict(command='asset_load', expected_revision=0, path=str(path), detail='compact'))
        assert_polymesh_f32_exact(m, reader.call(dict(command='asset_get_mesh', part='armor'))['mesh'])
        backend = reader.call(dict(command='capabilities'))['backend']
    return dict(native_reopen_exact=True, reader_backend=backend, old_reader=old_reader(old,path,'asset_load'))
def main():
    a=argparse.ArgumentParser(description=__doc__);a.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli');a.add_argument('--out',type=Path,required=True);a.add_argument('--mode',choices=['reference','gpu','both'],default='both');a.add_argument('--old-reader',type=Path);args=a.parse_args();args.out.mkdir(parents=True);all_meshes={};report={}
    for name,reference in [('reference',True),('gpu',False)]:
        if args.mode not in ('both',name):continue
        folder = args.out / name
        reader_reference = not reference if args.mode == 'both' else reference
        row, meshes = run(args.binary.resolve(), folder, reference, args.old_reader, reader_reference)
        row['sloped_analytic'], extra = sloped(args.binary.resolve(), reference)
        meshes += extra
        row['asset'] = asset(args.binary.resolve(), folder, reference, args.old_reader, reader_reference)
        report[name], all_meshes[name] = row, meshes
    if args.mode=='both':report['cpu_gpu_pairs']=[assert_polymesh_f32_exact(a,b) for a,b in zip(all_meshes['reference'],all_meshes['gpu'])]
    write_json(args.out/'report.json',report)
if __name__=='__main__':main()
