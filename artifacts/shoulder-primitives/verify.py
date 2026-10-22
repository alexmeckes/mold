#!/usr/bin/env python3
"""Verify an editable shoulder housing on reference and actual GPU executors.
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
OPERATIONS=['variable_profile_bevel','surface_matched_bridge','surface_matched_fill','branch_surface','quad_shell']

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
def audit(kind,source,mesh,roles,edit,values):
    result=dict(topology=topology(mesh))
    if kind in ['branch_surface','surface_matched_bridge','surface_matched_fill']:
        helpers.retained(normalized(source),normalized(mesh));result['source_geometry_fields_retained']=True
        if kind.startswith('surface_matched'):
            old=helpers.incidence(source);new=helpers.incidence(mesh);angles=[]
            for pair,entry in old.items():
                if len(entry)==1 and len(new.get(pair,[]))==2:
                    a=angle_at(source,entry[0][0],pair);other=next(f for f,_,_ in new[pair] if f not in source['faces']);b=angle_at(mesh,other,pair)
                    angles.append(math.acos(max(-1,min(1,dot(a,b)))))
            assert angles
            threshold=scalar(edit['params']['max_boundary_angle_radians'],values)
            assert max(angles)<=threshold+1e-6
            result.update(max_boundary_angle_radians=max(angles),allowed_boundary_angle_radians=threshold,boundary_edges_audited=len(angles))
        else:
            assert topology(mesh)['component_count']==topology(source)['component_count']-2
            assert len(roles['vertices.junction_ends'])==2
            assert all(len(mesh['faces'][str(f)]['vertices'])==4 for f in roles['faces'])
            result['three_ports_joined_with_shared_quads']=True
    elif kind=='quad_shell':
        front=roles['vertices.front'];back=roles['vertices.back'];assert len(front)==len(back)
        allfaces=roles['faces'];assert all(len(mesh['faces'][str(f)]['vertices'])==4 for f in allfaces)
        thickness=scalar(edit['thickness'],values)
        weights={int(v):1 for v in front}
        # The fixture uses source-bound queries for weights; validate all paired
        # separations against their resolved semantic group expectations.
        for group in edit['weights']:
            query=group['target']['source']
            assert query['kind']=='query' and query['query']['kind']=='vertex_bounds'
            q=query['query'];w=scalar(group['weight'],values)
            for v in front:
                p=source['vertices'][str(v)]
                if all(q['min'][k]<=p[k]<=q['max'][k] for k in range(3)):weights[v]=w
        for a,b in zip(front,back):
            separation=norm(sub(mesh['vertices'][str(a)],mesh['vertices'][str(b)]))
            assert abs(separation-thickness*weights[a])<1e-5,(a,separation,thickness*weights[a])
        result.update(quad_faces=len(allfaces),paired_thickness_samples=len(front),base_thickness=thickness)
    elif kind=='variable_profile_bevel':
        # For the fixture's original box rim at z=.5, independent plane-offset
        # coordinates determine every bevel sample, including shared miters.
        profile=[[scalar(x,values),scalar(y,values)] for x,y in edit['profile']]
        widths={}
        for group in edit['widths']:
            q=group['target']['source']['query'];w=scalar(group['width'],values)
            for vid,p in source['vertices'].items():
                if all(q['min'][k]<=p[k]<=q['max'][k] for k in range(3)):widths[vid]=w
        expected=[]
        for vid,w in widths.items():
            p=source['vertices'][vid]
            for x,y in profile:expected.append([p[0]-math.copysign(w*x,p[0]),p[1]-math.copysign(w*x,p[1]),p[2]-w*y])
        added=[p for v,p in mesh['vertices'].items() if v not in source['vertices']]
        assert len(added)==len(expected)
        for p in expected:assert min(norm(sub(p,q)) for q in added)<2e-6,p
        result.update(independent_plane_offset_samples=len(expected),distinct_widths=sorted(set(widths.values())))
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
                            needed={'branch_surface':['faces','vertices.junction_ends'],'surface_matched_bridge':['faces'],'surface_matched_fill':['fill'],'quad_shell':['faces','vertices.front','vertices.back'],'variable_profile_bevel':['bevel_faces']}[kind]
                            for role in needed:roles[role]=[r['entity']['id'] for r in client.call(dict(command='resolve',name=feature+'.'+role))['references']]
                    finally:client.close();compress(folder)
                    snapshots[f'{case}-{feature}-{label}']=pair[label]
                report[case+'_features'][feature]=audit(kind,pair['source'],pair['after'],roles,edit,values)
        before=mesh();commands=[dict(command='define_program',program=program)]
        prepared=c.call(dict(command='prepare',request_id='shoulder',expected_revision=0,commands=commands));assert mesh()==before and rev()==0
        c.call(dict(command='commit',token=prepared['token']));snapshots['default']=mesh();report['default']=topology(mesh(),True)
        assert report['default']['quads']==report['default']['faces']
        replay=c.call(dict(command='apply',request_id='shoulder',expected_revision=0,commands=commands));assert replay['receipt']['replayed'] and mesh()==snapshots['default']
        checkpoint=out/'document.json';c.call(dict(command='save',path=str(checkpoint)))
        c.call(dict(command='view',path=str(out/'viewer.html')));c.call(dict(command='export_glb',path=str(out/'shoulder.glb')))
        apply('parameters',[dict(command='set_parameters',values=regenerated)]);snapshots['regenerated']=mesh();report['regenerated']=topology(mesh(),True)
        assert canonical(snapshots['default'])!=canonical(snapshots['regenerated'])
        invalid=copy.deepcopy(program);step=next(s for s in invalid['steps'] if s['action'].get('operation',{}).get('kind')=='branch_surface');step['action']['operation']['params']['junction_paths'][0][0]=[1e6,0,0]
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
            assert (out/'reference/shoulder.glb').read_bytes()==(out/'gpu/shoulder.glb').read_bytes()
        assert digest(binary)==report['binary_sha256'];assert digest(FIXTURE/'program.json')==report['program_sha256'];assert digest(Path(__file__))==report['driver_sha256'];assert digest(FIXTURE/'regenerated-values.json')==report['regenerated_values_sha256'];assert digest(ROOT/'artifacts/elbow-primitives/verify.py')==report['helpers_sha256']
        report.update(status='pass',actual_gpu_checked=not a.reference_only,complete_mesh_snapshots_equal=not a.reference_only,glb_bytes_equal=not a.reference_only,snapshots_per_backend=len(snapshots['reference']))
    except BaseException as e:report.update(status='fail',error=str(e));raise
    finally:save(out/'report.json',report)
    print(json.dumps({k:report[k] for k in ['status','actual_gpu_checked','snapshots_per_backend']},indent=2))
if __name__=='__main__':main()
