#!/usr/bin/env python3
"""Verify an editable wrist housing on reference and actual GPU executors.
Fresh output only. Optimization remains paused.
"""
import argparse
from collections import defaultdict
import copy
from datetime import datetime, timezone
import gzip
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import sys

ROOT=Path(__file__).resolve().parents[2]
FIXTURE=Path(__file__).resolve().parent
sys.path.insert(0,str(ROOT/'scripts'))
from check import Client,save
spec=importlib.util.spec_from_file_location('elbow_helpers',ROOT/'artifacts/elbow-primitives/verify.py')
helpers=importlib.util.module_from_spec(spec);spec.loader.exec_module(helpers)
def normalized(mesh):
    result=copy.deepcopy(mesh)
    attributes=result.setdefault('game_attributes',{})
    attributes.setdefault('uv1',{});attributes.setdefault('colors',{})
    return result
def canonical(mesh):return helpers.canonical(normalized(mesh))
sub=helpers.sub;dot=helpers.dot;cross=helpers.cross;norm=helpers.norm
OPERATIONS=['tapered_profile_bevel','quad_transition_bridge','quad_resample_boundary','offset_surface_edge_loop','variable_shell']

def digest(path):return hashlib.sha256(path.read_bytes()).hexdigest()
def compress(out):
    p=out/'protocol.json'
    if p.exists():
        data=p.read_bytes();z=gzip.compress(data,mtime=0);assert gzip.decompress(z)==data
        (out/'protocol.json.gz').write_bytes(z);p.unlink()
def tris(mesh,f):
    ps=[mesh['vertices'][str(v)] for v in f['vertices']]
    if len(ps)==4:
        indices=[(0,1,2),(0,2,3)] if f.get('quad_diagonal')!='one_three' else [(0,1,3),(1,2,3)]
    else:indices=[(0,i,i+1) for i in range(1,len(ps)-1)]
    return [[ps[i] for i in t] for t in indices]
def topology(mesh,closed=False):
    edges=helpers.incidence(mesh);adj=defaultdict(set)
    for entries in edges.values():
        assert len(entries) in ([2] if closed else [1,2]),entries
        if len(entries)==2:
            (a,u,v),(b,w,x)=entries;assert (u,v)==(x,w)
            adj[a].add(b);adj[b].add(a)
    unseen=set(mesh['faces']);components=[]
    while unseen:
        stack=[next(iter(unseen))];faces=set()
        while stack:
            f=stack.pop()
            if f in faces:continue
            faces.add(f);stack.extend(adj[f]-faces)
        unseen-=faces
        vertices={v for f in faces for v in mesh['faces'][f]['vertices']}
        pairs={tuple(sorted((a,b))) for f in faces for a,b in zip(mesh['faces'][f]['vertices'],mesh['faces'][f]['vertices'][1:]+mesh['faces'][f]['vertices'][:1])}
        volume=sum(dot(a,cross(b,c))/6 for f in faces for a,b,c in tris(mesh,mesh['faces'][f]))
        if closed:assert volume>0,volume
        components.append(dict(faces=len(faces),vertices=len(vertices),euler=len(vertices)-len(pairs)+len(faces),signed_volume=volume if closed else None))
    return dict(components=sorted(components,key=lambda c:c['faces']),component_count=len(components),vertices=len(mesh['vertices']),edges=len(edges),faces=len(mesh['faces']),quads=sum(len(f['vertices'])==4 for f in mesh['faces'].values()),triangles=sum(len(tris(mesh,f)) for f in mesh['faces'].values()),boundary_edges=sum(len(e)==1 for e in edges.values()))
def angle_at(mesh,fid,pair):
    f=mesh['faces'][str(fid)];vs=f['vertices'];indices=[(0,1,2),(0,2,3)] if f.get('quad_diagonal')!='one_three' else [(0,1,3),(1,2,3)]
    if len(vs)==3:indices=[(0,1,2)]
    for ids in indices:
        if set(pair)<=set(vs[i] for i in ids):
            p=[mesh['vertices'][str(vs[i])] for i in ids];n=cross(sub(p[1],p[0]),sub(p[2],p[0]));l=norm(n);return [x/l for x in n]
    raise AssertionError('boundary owner triangle not found')
def scalar(v,values):
    if isinstance(v,(int,float)):return v
    return values[v['parameter']]*v.get('scale',1)+v.get('offset',0)
def area(mesh, faces=None):
    return sum(norm(cross(sub(b,a),sub(c,a)))/2 for fid,f in mesh['faces'].items() if faces is None or int(fid) in faces for a,b,c in tris(mesh,f))
def volume(mesh):
    return sum(dot(a,cross(b,c))/6 for f in mesh['faces'].values() for a,b,c in tris(mesh,f))
def audit(kind,source,mesh,roles,edit,values):
    result=dict(topology=topology(mesh))
    if kind=='quad_transition_bridge':
        helpers.retained(normalized(source),normalized(mesh))
        assert len(roles['faces'])==28 and len(roles['vertices.transition'])==16
        assert all(len(mesh['faces'][str(f)]['vertices'])==4 for f in roles['faces'])
        assert topology(mesh)['component_count']==topology(source)['component_count']-1
        boundary=helpers.incidence(source);after=helpers.incidence(mesh)
        joined=[pair for pair,entries in boundary.items() if len(entries)==1 and len(after.get(pair,[]))==2]
        assert len(joined)==24
        result.update(source_geometry_fields_retained=True,joined_boundary_edges=24,transition_quads=28,interior_vertices=16)
    elif kind=='quad_resample_boundary':
        assert len(roles['vertices.loop'])==8 and len(roles['vertices.opposite'])==16
        assert len(roles['faces'])==28 and all(len(mesh['faces'][str(f)]['vertices'])==4 for f in roles['faces'])
        for v in roles['vertices.pins']+roles['vertices.opposite']:
            assert mesh['vertices'][str(v)]==source['vertices'][str(v)]
        # This fixture reduces a regular16-gon to eight alternating original
        # vertices. Check source-perimeter membership, not only circumradius.
        r=values['forearm_radius'];points=[mesh['vertices'][str(v)] for v in roles['vertices.loop']]
        assert all(abs(p[0]+1)<2e-6 for p in points)
        assert all(abs(math.hypot(p[1],p[2])-r)<2e-6 for p in points)
        old_mouth=[p for p in source['vertices'].values() if abs(p[0]+1)<2e-6 and abs(math.hypot(p[1],p[2])-r)<2e-6]
        assert len(old_mouth)==16
        assert all(min(norm(sub(p,q)) for q in old_mouth)<2e-6 for p in points)
        # Source's opposite ring and all faces outside the rebuilt collar survive exactly.
        for fid,face in source['faces'].items():
            if fid in mesh['faces']:
                assert mesh['faces'][fid]==face
        result.update(quad_faces=28,mouth_vertices=8,fixed_opposite_vertices=16,exact_pins=len(roles['vertices.pins']))
    elif kind=='offset_surface_edge_loop':
        assert all(mesh['vertices'][v]==p for v,p in source['vertices'].items())
        assert len(roles['vertices.loop'])==32 and len(roles['strip'])==32 and len(roles['modified'])==32
        distance=scalar(edit['distance'],values)
        for v in roles['vertices.loop']:
            assert abs(mesh['vertices'][str(v)][0]-(-2-distance))<2e-6
        assert abs(area(source)-area(mesh))<2e-5
        # Independent point-to-source-facet audit for every new support sample.
        oldfaces=[f for f in source['faces'].values() if all(-3.00001<=source['vertices'][str(v)][0]<=-1.99999 for v in f['vertices'])]
        triangles=[t for f in oldfaces for t in tris(source,f)]
        for v in roles['vertices.loop']:
            p=mesh['vertices'][str(v)];found=False
            for a,b,c in triangles:
                e=sub(b,a);g=sub(c,a);h=sub(p,a);n=cross(e,g)
                if abs(dot(n,h))>norm(n)*2e-6:continue
                ee=dot(e,e);eg=dot(e,g);gg=dot(g,g);det=ee*gg-eg*eg
                u=(dot(h,e)*gg-dot(h,g)*eg)/det;w=(dot(h,g)*ee-dot(h,e)*eg)/det
                if min(u,w,1-u-w)>-2e-6:found=True;break
            assert found,p
        result.update(original_vertices_unchanged=True,surface_area_preserved=True,facet_samples=32,physical_distance=distance)
    elif kind=='variable_shell':
        front=roles['vertices.front'];back=roles['vertices.back'];assert len(front)==len(back)
        thickness=scalar(edit['thickness'],values)
        for a,b in zip(front,back):
            separation=norm(sub(mesh['vertices'][str(a)],mesh['vertices'][str(b)]))
            assert abs(separation-thickness)<1e-5,(a,separation,thickness)
        result.update(paired_thickness_samples=len(front),base_thickness=thickness)
    elif kind=='tapered_profile_bevel':
        assert len(roles['vertices.tips'])==1
        tip=str(roles['vertices.tips'][0]);assert mesh['vertices'][tip]==source['vertices'][tip]==[-1,-.5,.25]
        assert all(len(mesh['faces'][str(f)]['vertices'])==3 for f in roles['bevel_faces'])
        width=values['bevel_width'];expected_removed=width*width/3
        assert abs(volume(source)-volume(mesh)-expected_removed)<2e-7
        assert topology(mesh,True)['component_count']==1
        result.update(shared_zero_width_tip=True,terminal_triangles=len(roles['bevel_faces']),analytic_removed_volume=expected_removed)
    return result

def run(binary,out,program,regenerated,reference):
    out.mkdir();c=Client(binary,out,reference,response_timeout=240);snapshots={};report={}
    def mesh():return c.call({'command':'get_mesh'})['mesh']
    def rev():return c.call({'command':'inspect'})['revision']
    def apply(name,commands,ok=True):return c.call(dict(command='apply',request_id=name,expected_revision=rev(),commands=commands),ok=ok)
    try:
        caps=c.call({'command':'capabilities'});report.update(backend=caps['backend'],adapter=caps['adapter'])
        if reference:assert caps['backend']=='explicit-reference' and caps['adapter'] is None
        else:assert caps['backend']!='explicit-reference' and caps['adapter']
        for name in OPERATIONS:c.call(dict(command='describe_operation',operation=name))
        for case,params in [('default',{k:v['value'] for k,v in program['parameters'].items()}),('regenerated',regenerated)]:
            p=copy.deepcopy(program)
            for k,v in params.items():p['parameters'][k]['value']=v
            values={k:v['value'] for k,v in p['parameters'].items()}
            report[case+'_features']={}
            for i,step in enumerate(p['steps']):
                edit=step['action'].get('operation',{});kind=edit.get('kind')
                if kind not in OPERATIONS:continue
                pair={};roles={};feature=step['name']
                for label,end in [('source',i),('after',i+1)]:
                    folder=out/f'{case}-{feature}-{label}';folder.mkdir();client=Client(binary,folder,reference,response_timeout=240)
                    try:
                        prefix=copy.deepcopy(p);prefix['steps']=prefix['steps'][:end]
                        client.call(dict(command='apply',request_id='prefix',expected_revision=0,commands=[dict(command='define_program',program=prefix)]))
                        pair[label]=client.call(dict(command='get_mesh'))['mesh']
                        if label=='after':
                            needed={'quad_transition_bridge':['faces','vertices.transition'],'quad_resample_boundary':['faces','vertices.loop','vertices.opposite','vertices.pins'],'offset_surface_edge_loop':['strip','modified','vertices.loop'],'variable_shell':['faces','vertices.front','vertices.back'],'tapered_profile_bevel':['bevel_faces','vertices.tips']}[kind]
                            for role in needed:roles[role]=[r['entity']['id'] for r in client.call(dict(command='resolve',name=feature+'.'+role))['references']]
                    finally:client.close();compress(folder)
                    snapshots[f'{case}-{feature}-{label}']=pair[label]
                report[case+'_features'][feature]=audit(kind,pair['source'],pair['after'],roles,edit,values)
        before=mesh();commands=[dict(command='define_program',program=program)]
        prepared=c.call(dict(command='prepare',request_id='wrist',expected_revision=0,commands=commands));assert mesh()==before and rev()==0
        c.call(dict(command='commit',token=prepared['token']));snapshots['default']=mesh();report['default']=topology(mesh(),True)
        assert report['default']['component_count']==2
        replay=c.call(dict(command='apply',request_id='wrist',expected_revision=0,commands=commands));assert replay['receipt']['replayed'] and mesh()==snapshots['default']
        checkpoint=out/'document.json';c.call(dict(command='save',path=str(checkpoint)))
        c.call(dict(command='view',path=str(out/'viewer.html')));c.call(dict(command='export_glb',path=str(out/'wrist.glb')))
        apply('parameters',[dict(command='set_parameters',values=regenerated)]);snapshots['regenerated']=mesh();report['regenerated']=topology(mesh(),True)
        assert canonical(snapshots['default'])!=canonical(snapshots['regenerated'])
        invalid=copy.deepcopy(program);step=next(s for s in invalid['steps'] if s['action'].get('operation',{}).get('kind')=='quad_transition_bridge');step['action']['operation']['first_anchor']=[1e6,0,0]
        at=rev();failure=apply('invalid-geometry',[dict(command='replace_program',program=invalid)],False)
        assert failure['diagnostic']['step']==step['name'] and rev()==at and mesh()==snapshots['regenerated']
        c.call(dict(command='undo',expected_revision=rev()));assert mesh()==snapshots['default']
        c.call(dict(command='redo',expected_revision=rev()));assert mesh()==snapshots['regenerated']
        c.call(dict(command='load',expected_revision=rev(),path=str(checkpoint)));assert mesh()==snapshots['default']
        apply('continued',[dict(command='set_parameters',values=regenerated)]);assert canonical(mesh())==canonical(snapshots['regenerated'])
        assert c.call(dict(command='intersections'))['intersections']==[]
        for name,s in snapshots.items():save(out/(name+'-mesh.json'),s)
        report.update(private_preview=True,replay=True,regeneration=True,atomic_geometry_rejection=True,undo_redo=True,native_continuation=True,intersection_free=True)
    finally:c.close();compress(out)
    return report,snapshots

def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli');parser.add_argument('--out',type=Path,required=True);parser.add_argument('--reference-only',action='store_true');a=parser.parse_args()
    out=a.out.resolve();out.mkdir(parents=True,exist_ok=False);binary=a.binary.resolve()
    program=json.loads((FIXTURE/'program.json').read_text());regen=json.loads((FIXTURE/'regenerated-values.json').read_text())
    report=dict(status='running',timestamp_utc=datetime.now(timezone.utc).isoformat(),optimization='paused',binary_sha256=digest(binary),program_sha256=digest(FIXTURE/'program.json'),driver_sha256=digest(Path(__file__)),regenerated_values_sha256=digest(FIXTURE/'regenerated-values.json'),helpers_sha256=digest(ROOT/'artifacts/elbow-primitives/verify.py'))
    save(out/'report.json',report)
    try:
        snapshots={}
        for reference in ([True] if a.reference_only else [True,False]):
            name='reference' if reference else 'gpu';print(name,flush=True);report[name],snapshots[name]=run(binary,out/name,program,regen,reference);save(out/'report.json',report)
        if not a.reference_only:
            assert snapshots['reference']==snapshots['gpu']
            assert (out/'reference/wrist.glb').read_bytes()==(out/'gpu/wrist.glb').read_bytes()
        assert digest(binary)==report['binary_sha256'];assert digest(FIXTURE/'program.json')==report['program_sha256'];assert digest(Path(__file__))==report['driver_sha256'];assert digest(FIXTURE/'regenerated-values.json')==report['regenerated_values_sha256'];assert digest(ROOT/'artifacts/elbow-primitives/verify.py')==report['helpers_sha256']
        report.update(status='pass',actual_gpu_checked=not a.reference_only,complete_mesh_snapshots_equal=not a.reference_only,glb_bytes_equal=not a.reference_only,snapshots_per_backend=len(snapshots['reference']))
    except BaseException as e:report.update(status='fail',error=str(e));raise
    finally:save(out/'report.json',report)
    print(json.dumps({k:report[k] for k in ['status','actual_gpu_checked','snapshots_per_backend']},indent=2))
if __name__=='__main__':main()
