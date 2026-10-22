#!/usr/bin/env python3
"""Verify one connected elbow housing. Refuse existing output paths; optimization paused."""
import argparse
from collections import defaultdict
import copy
from datetime import datetime, timezone
import hashlib
import gzip
import json
import math
from pathlib import Path
import subprocess
import struct
import sys

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT/'scripts'))
from check import Client, save

DEFAULT = dict(bevel_width=.4, cover_bulge=.15, loft_width=1.4, wall_thickness=.12)
REGENERATED = dict(bevel_width=.42, cover_bulge=.2, loft_width=1.55, wall_thickness=.13)
FEATURES = ['stepped_rim', 'nonplanar_cover', 'attached_transition', 'wall']
OPERATIONS = ['angled_profile_bevel', 'nonplanar_quad_fill', 'attached_loft', 'variable_shell']


def sub(a,b): return [x-y for x,y in zip(a,b)]
def dot(a,b): return sum(x*y for x,y in zip(a,b))
def cross(a,b): return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
def norm(a): return math.sqrt(dot(a,a))
def near(a,b,tol=8e-6): assert norm(sub(a,b)) < tol, (a,b,norm(sub(a,b)))
def digest(p): return hashlib.sha256(p.read_bytes()).hexdigest()

def compress_protocol(out):
    path=out/'protocol.json'
    if path.exists():
        original=path.read_bytes()
        compressed=gzip.compress(original,mtime=0)
        assert gzip.decompress(compressed)==original
        (out/'protocol.json.gz').write_bytes(compressed)
        path.unlink()


def canonical(mesh):
    """Complete attributed oriented mesh graph independent of allocator history."""
    ps={int(v):tuple(p) for v,p in mesh['vertices'].items()}
    assert len(set(ps.values()))==len(ps)
    faces=[]
    for fid,f in mesh['faces'].items():
        uv1=mesh['game_attributes']['uv1'].get(fid)
        colors=mesh['game_attributes']['colors'].get(fid)
        corners=tuple((ps[v],tuple(f['corner_uvs'][i]),tuple(uv1[i]) if uv1 else (),tuple(colors[i]) if colors else ()) for i,v in enumerate(f['vertices']))
        cycle=min(corners[i:]+corners[:i] for i in range(len(corners)))
        diagonal=f.get('quad_diagonal')
        if diagonal:
            pair=(0,2) if diagonal=='zero_two' else (1,3)
            diagonal=tuple(sorted(ps[f['vertices'][i]] for i in pair))
        faces.append((cycle,f['material'],f.get('shading','flat'),diagonal or ()))
    edges=sorted((tuple(sorted(ps[v] for v in e['vertices'])),e['seam'],e['crease']) for e in mesh['edges'].values())
    return dict(vertices=sorted(ps.values()),faces=sorted(faces),edges=edges)


def audit_glb(path):
    data=path.read_bytes();magic,version,length=struct.unpack_from('<4sII',data)
    assert (magic,version,length)==(b'glTF',2,len(data))
    size,kind=struct.unpack_from('<II',data,12);assert kind==0x4e4f534a
    model=json.loads(data[20:20+size]);primitives=[p for m in model['meshes'] for p in m['primitives']]
    for p in primitives:
        assert {'POSITION','NORMAL','TEXCOORD_0','TEXCOORD_1','COLOR_0'}.issubset(p['attributes'])
    return dict(bytes=len(data),primitives=len(primitives),uv1_colors_normals=True)


def incidence(mesh):
    edges=defaultdict(list)
    for fid,f in mesh['faces'].items():
        assert not f.get('hole_starts')
        for a,b in zip(f['vertices'],f['vertices'][1:]+f['vertices'][:1]):
            edges[tuple(sorted((a,b)))].append((fid,a,b))
    return edges


def topology(mesh, closed):
    edges=incidence(mesh);adj=defaultdict(set)
    for pair in edges.values():
        assert len(pair) in ([2] if closed else [1,2]),pair
        if len(pair)==2:
            (a,u,v),(b,w,x)=pair
            assert (u,v)==(x,w)
            adj[a].add(b);adj[b].add(a)
    pending=[next(iter(mesh['faces']))];seen=set()
    while pending:
        f=pending.pop()
        if f not in seen:seen.add(f);pending.extend(adj[f])
    assert len(seen)==len(mesh['faces']), 'housing must be one connected component'
    euler=len(mesh['vertices'])-len(edges)+len(mesh['faces'])
    assert euler==(2 if closed else 1),euler
    volume=0.
    if closed:
        for f in mesh['faces'].values():
            ps=[mesh['vertices'][str(v)] for v in f['vertices']]
            for i in range(1,len(ps)-1):volume+=dot(ps[0],cross(ps[i],ps[i+1]))/6
        assert volume>0,volume
    return dict(components=1,euler=euler,boundary_edges=sum(len(p)==1 for p in edges.values()),vertices=len(mesh['vertices']),faces=len(mesh['faces']),signed_volume=volume if closed else None)


def retained(source, mesh):
    for kind in ['vertices','faces','edges']:
        for entity,value in source[kind].items():assert mesh[kind][entity]==value,(kind,entity)
    for channel in ['uv1','colors']:
        for fid,value in source['game_attributes'][channel].items():assert mesh['game_attributes'][channel][fid]==value


def triangles(f):
    if len(f['vertices'])==3:return [(0,1,2)]
    assert len(f['vertices'])==4
    return [(0,1,2),(0,2,3)] if f['quad_diagonal']=='zero_two' else [(0,1,3),(1,2,3)]


def fields(mesh):
    for fid,f in mesh['faces'].items():
        assert len(f['corner_uvs'])==len(f['vertices'])
        for ch in ['uv1','colors']:assert len(mesh['game_attributes'][ch][fid])==len(f['vertices'])
        for p in f['corner_uvs']:assert all(math.isfinite(x) for x in p)
    return dict(uv0_faces=len(mesh['faces']),uv1_faces=len(mesh['game_attributes']['uv1']),color_faces=len(mesh['game_attributes']['colors']))


def audit(feature,source,mesh,roles,values):
    if feature=='stepped_rim':
        assert len(roles['bevel_faces'])==12
        w=values['bevel_width'];s=math.sqrt(1.04)
        profile=[[0,1],[0,.5],[.5,.5],[1,0]]
        expected=[]
        for sx in [-1,1]:
            for sy in [-1,1]:
                for x,y in profile:
                    z=1-w*y
                    expected.append([sx*(2-w*x*s)+.2*z,sy*(1.5-w*x),z])
        actual=[p for vid,p in mesh['vertices'].items() if vid not in source['vertices']]
        assert len(actual)==len(expected)
        for p in expected:
            i=min(range(len(actual)),key=lambda i:norm(sub(actual[i],p)))
            near(actual.pop(i),p)
        result=dict(independent_three_plane_profile_points=len(expected),nonorthogonal_dihedrals=True,topology=topology(mesh,True))
    elif feature=='nonplanar_cover':
        retained(source,mesh)
        assert len(roles['fill'])==4 and len(roles['vertices.interior'])==1
        p=mesh['vertices'][str(roles['vertices.interior'][0])]
        # Only the NE corner was lifted, and its adjacent side midpoints stayed
        # at z=1: at the center Coons boundary blend minus corners is 1-.03.
        near(p,[.2,0,.97+values['cover_bulge']])
        assert len(roles['edges.boundary'])==8
        for fid in roles['fill']:
            f=mesh['faces'][str(fid)]
            assert f['material']==6 and f['quad_diagonal']=='zero_two'
            assert mesh['game_attributes']['uv1'][str(fid)]==f['corner_uvs']
            assert mesh['game_attributes']['colors'][str(fid)]==[[1,1,1,1]]*4
        result=dict(independent_coons_center=p,exact_source_retained=True,spatial_corner_lift=.12,independent_generated_fields=True)
    elif feature=='attached_transition':
        retained(source,mesh)
        assert len(roles['loft'])==48 and len(roles['vertices.inserted'])==40
        assert len(roles['vertices.first'])==len(roles['vertices.second'])==8
        # Exact authored guide positions at their knots, independently authored.
        near(mesh['vertices'][str(roles['vertices.ring_2'][0])],[-1.7,-1.4,-1.5])
        near(mesh['vertices'][str(roles['vertices.ring_4'][0])],[-1.2,-1.1,-2.3])
        # P0=(-2.2,-1.5,-1), P1=(-1.7,-1.4,-1.5),
        # P2=(-1.2,-1.1,-2.3), P3=(-.3,-1,-3), t=.5.
        controls=[[-2.2,-1.5,-1],[-1.7,-1.4,-1.5],[-1.2,-1.1,-2.3],[-.3,-1,-3]]
        expected=[controls[1][k]+.5*(.5*(controls[2][k]-controls[0][k])+.25*(2*controls[0][k]-5*controls[1][k]+4*controls[2][k]-controls[3][k])+.125*(-controls[0][k]+3*controls[1][k]-3*controls[2][k]+controls[3][k])) for k in range(3)]
        near(mesh['vertices'][str(roles['vertices.ring_3'][0])],expected)
        width=values['loft_width']
        near(mesh['vertices'][str(roles['vertices.ring_2'][2])],[width,-1.4,-1.5])
        near(mesh['vertices'][str(roles['vertices.ring_4'][2])],[width,-1.1,-2.3])
        positive=[1.125*width-.21875,expected[1],expected[2]]
        near(mesh['vertices'][str(roles['vertices.ring_3'][2])],positive)
        for fid in roles['loft']:
            f=mesh['faces'][str(fid)]
            assert f['material']==0
            assert f['corner_uvs']==[[0,0],[1,0],[1,1],[0,1]]
            assert mesh['game_attributes']['uv1'][str(fid)]==f['corner_uvs']
            for color in mesh['game_attributes']['colors'][str(fid)]:near(color,[.15,.22,.28,1])
        result=dict(independent_cubic_midspan=expected,exact_endpoints_and_source_retained=True,authored_guide_sections=2,controlled_guide_width=width,controlled_positive_midspan=positive,independent_generated_fields=True)
    else:
        topology(source,False);topology(mesh,True)
        assert len(roles['rim'])==16
        normals=defaultdict(lambda:[0.,0.,0.])
        for f in source['faces'].values():
            for tri in triangles(f):
                vs=[f['vertices'][i] for i in tri]
                ps=[source['vertices'][str(v)] for v in vs]
                n=cross(sub(ps[1],ps[0]),sub(ps[2],ps[0]))
                for v in vs:normals[v]=[a+b for a,b in zip(normals[v],n)]
        front,back=roles['vertices.front'],roles['vertices.back']
        assert front==sorted(int(v) for v in source['vertices']) and len(front)==len(back)
        measured=[]
        for v,b in zip(front,back):
            p=source['vertices'][str(v)];n=normals[v];n=[x/norm(n) for x in n]
            # The single cover interior receives 1.2; the 8 wrist vertices 1.5.
            weight=1.2 if abs(p[2]-(.97+values['cover_bulge']))<1e-5 and abs(p[0]-.2)<1e-5 and abs(p[1])<1e-5 else (1.5 if p[2]==-3 else 1)
            t=values['wall_thickness']*weight
            near(mesh['vertices'][str(v)],[x+.5*t*a for x,a in zip(p,n)])
            near(mesh['vertices'][str(b)],[x-.5*t*a for x,a in zip(p,n)])
            measured.append(norm(sub(mesh['vertices'][str(b)],mesh['vertices'][str(v)])))
        assert all(len(f['vertices'])==3 for f in mesh['faces'].values())
        inverse=dict(zip(back,front));lookup={}
        for fid,f in source['faces'].items():
            for tri in triangles(f):lookup[frozenset(f['vertices'][i] for i in tri)]=(fid,f)
        skin_fields=0
        for fid,f in mesh['faces'].items():
            vs=f['vertices'];is_front=all(v in normals for v in vs);is_back=all(v in inverse for v in vs)
            if not (is_front or is_back):
                assert mesh['game_attributes']['uv1'][fid]==f['corner_uvs']
                continue
            originals=vs if is_front else [inverse[v] for v in vs]
            parent_id,parent=lookup[frozenset(originals)]
            assert f['material']==parent['material'] and f.get('shading','flat')==parent.get('shading','flat')
            for i,v in enumerate(originals):
                j=parent['vertices'].index(v)
                assert f['corner_uvs'][i]==parent['corner_uvs'][j]
                for ch in ['uv1','colors']:assert mesh['game_attributes'][ch][fid][i]==source['game_attributes'][ch][parent_id][j]
            skin_fields+=1
        result=dict(independent_normal_thickness_samples=len(front),min_thickness=min(measured),max_thickness=max(measured),rim_triangles=16,independent_skin_field_triangles=skin_fields)
    result['fields']=fields(mesh)
    return result


def run_backend(binary,out,program,reference):
    out.mkdir();client=Client(binary,out,reference,response_timeout=240)
    report={};snapshots={}
    def rev():return client.call({'command':'inspect'})['revision']
    def mesh():return client.call({'command':'get_mesh'})['mesh']
    def apply(name,commands,ok=True):return client.call(dict(command='apply',request_id=name,expected_revision=rev(),commands=commands),ok=ok)
    def resolve(c,name):return [r['entity']['id'] for r in c.call(dict(command='resolve',name=name))['references']]
    try:
        caps=client.call({'command':'capabilities'});report['backend']=caps['backend'];report['adapter']=caps['adapter']
        if reference:assert caps['backend']=='explicit-reference' and caps['adapter'] is None
        else:assert caps['backend']!='explicit-reference' and isinstance(caps['adapter'],dict) and caps['adapter']
        for op in OPERATIONS:client.call(dict(command='describe_operation',operation=op))
        for case,values in [('default',DEFAULT),('regenerated',REGENERATED)]:
            p=copy.deepcopy(program)
            for name,value in values.items():p['parameters'][name]['value']=value
            report[case+'_features']={}
            for feature in FEATURES:
                index=next(i for i,s in enumerate(p['steps']) if s['name']==feature)
                pair={}
                for label,end in [('source',index),('after',index+1)]:
                    prefix=copy.deepcopy(p);prefix['steps']=prefix['steps'][:end]
                    folder=out/f'{case}-{feature}-{label}';folder.mkdir()
                    c=Client(binary,folder,reference,response_timeout=240)
                    try:
                        c.call(dict(command='apply',request_id='prefix',expected_revision=0,commands=[dict(command='define_program',program=prefix)]))
                        pair[label]=c.call(dict(command='get_mesh'))['mesh']
                        if label=='after':
                            names={'stepped_rim':['bevel_faces'],'nonplanar_cover':['fill','vertices.interior','edges.boundary'],'attached_transition':['loft','vertices.inserted','vertices.first','vertices.second','vertices.ring_2','vertices.ring_3','vertices.ring_4'],'wall':['rim','vertices.front','vertices.back']}[feature]
                            roles={name:resolve(c,feature+'.'+name) for name in names}
                    finally:
                        c.close();compress_protocol(folder)
                    save(out/f'{case}-{feature}-{label}-mesh.json',pair[label])
                    snapshots[f'{case}-{feature}-{label}']=copy.deepcopy(pair[label])
                report[case+'_features'][feature]=audit(feature,pair['source'],pair['after'],roles,values)
        before=mesh();revision=rev();commands=[dict(command='define_program',program=program)]
        prepared=client.call(dict(command='prepare',request_id='elbow',expected_revision=revision,commands=commands))
        assert mesh()==before and rev()==revision
        client.call(dict(command='commit',token=prepared['token']))
        snapshots['default']=mesh();report['default']=topology(snapshots['default'],True)
        replay=client.call(dict(command='apply',request_id='elbow',expected_revision=revision,commands=commands))
        assert replay['receipt']['replayed'] and mesh()==snapshots['default']
        checkpoint=out/'document.json';client.call(dict(command='save',path=str(checkpoint)))
        client.call(dict(command='view',path=str(out/'viewer.html')))
        client.call(dict(command='export_glb',path=str(out/'elbow.glb')))
        report['glb']=audit_glb(out/'elbow.glb')
        apply('parameters',[dict(command='set_parameters',values=REGENERATED)])
        snapshots['regenerated']=mesh();report['regenerated']=topology(snapshots['regenerated'],True)
        assert snapshots['default']!=snapshots['regenerated']
        invalid=copy.deepcopy(program)
        next(step for step in invalid['steps'] if step['name']=='nonplanar_cover')['action']['operation']['params']['bulge']=[1e8,0,0]
        at=rev();failure=apply('invalid-geometry',[dict(command='replace_program',program=invalid)],False)
        assert failure['diagnostic']['step']=='nonplanar_cover'
        assert rev()==at and mesh()==snapshots['regenerated']
        at=rev();apply('invalid',[dict(command='set_parameters',values={'wall_thickness':0})],False)
        assert rev()==at and mesh()==snapshots['regenerated']
        client.call(dict(command='undo',expected_revision=rev()));assert mesh()==snapshots['default']
        client.call(dict(command='redo',expected_revision=rev()));assert mesh()==snapshots['regenerated']
        client.call(dict(command='load',expected_revision=rev(),path=str(checkpoint)));assert mesh()==snapshots['default']
        apply('continued',[dict(command='set_parameters',values=REGENERATED)]);assert canonical(mesh())==canonical(snapshots['regenerated'])
        assert client.call(dict(command='intersections'))['intersections']==[]
        for name,snapshot in snapshots.items():save(out/(name+'-mesh.json'),snapshot)
        report.update(private_preview=True,request_replay=True,parameter_regeneration=True,atomic_invalid_geometry_replace_program=True,atomic_invalid_parameter=True,undo_redo=True,native_reopen_and_continue=True,native_attributed_graph_equal=True,intersections=[])
    finally:
        client.close();compress_protocol(out)
    return report,snapshots


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--reference-only',action='store_true')
    args=parser.parse_args();out=args.out.resolve();out.mkdir(parents=True,exist_ok=False)
    binary=args.binary.resolve();program=json.loads((FIXTURE/'program.json').read_text())
    report=dict(status='running',timestamp_utc=datetime.now(timezone.utc).isoformat(),optimization='paused',purpose='one connected elbow armor housing with stepped angled rim, spatial Coons cover, authored multi-section wrist loft and weighted centered shell',binary=str(binary),binary_sha256=digest(binary),program_sha256=digest(FIXTURE/'program.json'),driver_sha256=digest(Path(__file__)))
    save(out/'report.json',report)
    save(out/'program.json',program)
    (out/'verify.py').write_bytes(Path(__file__).read_bytes())
    try:
        snapshots={}
        for reference in ([True] if args.reference_only else [True,False]):
            name='reference' if reference else 'gpu';print(name,flush=True)
            report[name],snapshots[name]=run_backend(binary,out/name,program,reference);save(out/'report.json',report)
        if not args.reference_only:assert snapshots['reference']==snapshots['gpu']
        report.update(status='pass',actual_gpu_checked=not args.reference_only,gpu_reference_complete_mesh_equal=not args.reference_only,exact_mesh_snapshots_per_backend=len(snapshots['reference']),protocol_gzip_roundtrip_verified=True)
        assert digest(binary)==report['binary_sha256']
        assert digest(FIXTURE/'program.json')==report['program_sha256']
        assert digest(Path(__file__))==report['driver_sha256']
        report['protocol_sha256']={str(path.relative_to(out)):digest(path) for path in out.rglob('protocol.json.gz')}
    except BaseException as error:report.update(status='fail',error=str(error));raise
    finally:save(out/'report.json',report)
    print(json.dumps({k:report[k] for k in ['status','actual_gpu_checked','exact_mesh_snapshots_per_backend','gpu_reference_complete_mesh_equal']},indent=2))


if __name__=='__main__':main()
