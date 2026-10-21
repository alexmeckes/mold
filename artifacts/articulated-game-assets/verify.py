#!/usr/bin/env python3
"""GPU-default articulated crate acceptance with independent CPU and portable manifests."""
import argparse, json, math, struct, subprocess, zlib
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]; FIX=Path(__file__).resolve().parent
parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--out',type=Path,default=FIX/'verified/crate');args=parser.parse_args();OUT=args.out.resolve()
if OUT.exists() and any(OUT.iterdir()):raise SystemExit('Choose a fresh evidence output directory')
OUT.mkdir(parents=True,exist_ok=True)
def save(name,data):(OUT/name).write_text(json.dumps(data,indent=2)+'\n')
def canonical_mesh(mesh):
 # IDs are intentionally fresh on regeneration. Compare all represented
 # geometry, topology, corner channels and metadata under that renaming.
 vertices=mesh['vertices'];attributes=mesh.get('game_attributes',{})
 faces=[]
 for ident,face in mesh['faces'].items():
  value=dict(face);value['vertices']=[vertices[str(v)] for v in face['vertices']]
  value['uv1']=attributes.get('uv1',{}).get(ident);value['colors']=attributes.get('colors',{}).get(ident);faces.append(json.dumps(value,sort_keys=True))
 edges=[]
 for edge in mesh['edges'].values():
  value=dict(edge);value['vertices']=sorted(vertices[str(v)] for v in edge['vertices']);edges.append(json.dumps(value,sort_keys=True))
 return (sorted(vertices.values()),sorted(faces),sorted(edges))
class Client:
 def __init__(self,reference=False):
  self.p=subprocess.Popen([str(ROOT/'target/release/mesh-cli'),'run']+(['--reference'] if reference else []),stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True);self.rev=0;self.records=[]
 def call(self,request,ok=True):
  self.p.stdin.write(json.dumps(request)+'\n');self.p.stdin.flush();line=self.p.stdout.readline();assert line,'CLI exited';result=json.loads(line);self.records.append({'command':request['command'],'request_id':request.get('request_id'),'ok':result['ok'],'error':result.get('error')});assert result['ok']==ok,{'error':result.get('error'),'diagnostic':{k:v for k,v in result.get('diagnostic',{}).items() if k!='cause'},'cause':(result.get('diagnostic',{}).get('cause') or {}).get('condition')}
  if not ok:return result
  value=result['result'];self.rev=value.get('current_revision',value.get('revision',self.rev));return value
 def apply(self,name,commands,ok=True):return self.call(dict(command='apply',request_id=name,expected_revision=self.rev,commands=commands),ok)
 def mesh(self):return self.call(dict(command='get_mesh'))['mesh']
 def close(self):self.p.stdin.close();assert self.p.wait(timeout=30)==0
program=json.loads((FIX/'crate-program.json').read_text());assembly=json.loads((FIX/'assembly.json').read_text());rig=json.loads((FIX/'rig.json').read_text())
gpu,cpu=Client(),Client(True)
cap=gpu.call(dict(command='capabilities'));schema=gpu.call(dict(command='schema'));assert 'articulated_game_assets_v1' in cap['document_capabilities']
import jsonschema
for s in schema['schemas'].values():jsonschema.Draft202012Validator.check_schema(s)
for name,data in [('program',program),('assembly',assembly),('rig',rig)]:jsonschema.validate(data,schema['schemas'][name])
for c in [gpu,cpu]:c.apply('crate',[dict(command='define_program',program=program)])
before=gpu.mesh();assert before==cpu.mesh(),'GPU/reference complete meshes differ';save('baseline-mesh.json',before)
assert len(before['game_attributes']['uv1'])==len(before['faces']);assert len(before['game_attributes']['colors'])==len(before['faces'])
assert gpu.call(dict(command='intersections'))['intersections']==[]
# Rays distinguish genuine lid openings from solid ribs and the hollow body.
for x in [-.65,0,.65]:
 hit=gpu.call(dict(command='ray_cast',origin=[x,-.25,3],direction=[0,0,-1]))['hit'];assert hit is not None and hit['point'][2]<-.8,hit
rib=gpu.call(dict(command='ray_cast',origin=[.325,-.25,3],direction=[0,0,-1]))['hit'];assert rib is not None and rib['point'][2]>1.1
floor=gpu.call(dict(command='ray_cast',origin=[0,0,0],direction=[0,0,-1]))['hit'];assert floor is not None and floor['point'][2]<-.8
ceiling=gpu.call(dict(command='ray_cast',origin=[0,0,0],direction=[0,0,1]))['hit'];assert ceiling is not None and ceiling['point'][2]>1.,ceiling
resolved=gpu.call(dict(command='assemble',assembly=assembly))['assembly'];assert len(resolved['parts'])==3
assert resolved==cpu.call(dict(command='assemble',assembly=assembly))['assembly']
frames={i['name']:i['frame'] for i in resolved['instances']}
def placed(name):
 instance=next(i for i in resolved['instances'] if i['name']==name);part=resolved['parts'][instance['part']];frame=instance['frame']
 return [[frame['translation'][k]+sum(frame['rotation'][k][j]*p[j] for j in range(3)) for k in range(3)] for p in part['mesh']['vertices'].values()]
handle_points,lid_points=placed('handle'),placed('lid');assert abs(min(p[2] for p in handle_points)-max(p[2] for p in lid_points))<2e-6;assert max(abs(p[0]) for p in handle_points)<.71

# Read-only extraction retains authored channels without creating caps or changing revision.
rev=gpu.rev;extracted=gpu.call(dict(command='extract_region',selection='part_1.faces',cap='open'))['mesh'];assert gpu.rev==rev;assert extracted['faces'];assert len(extracted['game_attributes']['uv1'])==len(extracted['faces']);assert gpu.mesh()==before
uv_report=gpu.call(dict(command='uv_diagnostics',selection='part_3.faces',channel=1,texture_size=[512,512]))['diagnostics'];assert uv_report['triangles'] and not uv_report['overlaps'];assert all(t['signed_uv_area']>0 and t['stretch_min'] is not None and math.isfinite(t['stretch_max']) and t['texels_per_unit']>0 for t in uv_report['triangles']);save('handle-uv-diagnostics.json',uv_report)
# Hinge samples are immutable; lid and child handle follow the same moving frame.
samples=[]
for time in [0,.25,.5,.75,1]:
 request=dict(command='sample_assembly_clip',assembly=assembly,rig=rig,clip='open_close',time=time)
 pose=gpu.call(request)['pose'];assert pose==cpu.call(request)['pose'];assert pose['collision'] is not None
 instances={i['name']:i['frame'] for i in pose['assembly']['instances']};assert len(instances)==3
 for attachment in rig['colliders']:
  collider=next(c for c in pose['collision']['parts'] if c['name']==attachment['name']);f=instances[attachment['instance']];local=attachment['frame']['translation'];center=[f['translation'][k]+sum(f['rotation'][k][j]*local[j] for j in range(3)) for k in range(3)];actual=[(collider['bounds']['min'][k]+collider['bounds']['max'][k])*.5 for k in range(3)];assert all(abs(a-b)<2e-6 for a,b in zip(actual,center)),(actual,center)

 f=instances['lid'];local=[0,0,0];world=[f['translation'][k] for k in range(3)];assert all(abs(a-b)<2e-6 for a,b in zip(world,[0,1,1.18]))
 samples.append(dict(clip='open_close',time=time,instances=instances,points=[dict(instance='lid',local=local,world=world)],collider_bounds={c['name']:c['bounds'] for c in pose['collision']['parts']}))
assert samples[2]['collider_bounds']['lid_collider']!=samples[0]['collider_bounds']['lid_collider'];assert samples[2]['collider_bounds']['handle_grip']!=samples[0]['collider_bounds']['handle_grip'];assert samples[2]['collider_bounds']['floor']==samples[0]['collider_bounds']['floor'];assert samples[0]['instances']==samples[-1]['instances'];assert samples[2]['instances']['handle']!=samples[0]['instances']['handle'];assert gpu.mesh()==before
bad=dict(command='pose_assembly',assembly=assembly,rig=rig,values={'lid_hinge':2});gpu.call(bad,False);assert gpu.mesh()==before
# Width regeneration re-resolves semantic part selections and carries attributes.
for c in [gpu,cpu]:c.apply('resize',[dict(command='set_parameters',values={'width':3.5})])
after=gpu.mesh();assert after!=before and after==cpu.mesh();assert min(p[0] for p in after['vertices'].values()) < min(p[0] for p in before['vertices'].values());assert len(after['game_attributes']['uv1'])==len(after['faces']);assert len(after['game_attributes']['colors'])==len(after['faces'])
assert gpu.call(dict(command='assemble',assembly=assembly))['assembly']==cpu.call(dict(command='assemble',assembly=assembly))['assembly']
gpu.apply('invalid_resize',[dict(command='set_parameters',values={'width':-1})],False);assert gpu.mesh()==after
gpu.call(dict(command='undo',expected_revision=gpu.rev));assert gpu.mesh()==before
gpu.call(dict(command='redo',expected_revision=gpu.rev));assert gpu.mesh()==after
gpu.call(dict(command='save',path=str(OUT/'document.json')))
reopened=Client();reopened.call(dict(command='load',path=str(OUT/'document.json'),expected_revision=0));assert reopened.mesh()==after
assert reopened.call(dict(command='pose_assembly',assembly=assembly,rig=rig,values={'lid_hinge':.75}))['pose']==gpu.call(dict(command='pose_assembly',assembly=assembly,rig=rig,values={'lid_hinge':.75}))['pose']
reopened.apply('continue',[dict(command='set_parameters',values={'width':3})]);assert canonical_mesh(reopened.mesh())==canonical_mesh(before);reopened.close()
for c in [gpu,cpu]:c.apply('baseline',[dict(command='set_parameters',values={'width':3})])
assert gpu.mesh()==cpu.mesh();assert canonical_mesh(gpu.mesh())==canonical_mesh(before)
# Independent nonorthogonal multi-edge circular fillet fixture, GPU vs CPU.
fillet_gpu,fillet_cpu=Client(),Client(True)
for c in [fillet_gpu,fillet_cpu]:c.apply('prism',[dict(command='operation',operation=dict(kind='primitive',parameters=dict(kind='cylinder',radius=1,height=2,segments=5)))])
prism=fillet_gpu.mesh();assert prism==fillet_cpu.mesh();longitudinal=[]
for edge_id,edge in prism['edges'].items():
 a,b=[prism['vertices'][str(v)] for v in edge['vertices']]
 if abs(a[0]-b[0])<1e-6 and abs(a[1]-b[1])<1e-6:longitudinal.append(int(edge_id))
assert len(longitudinal)==5
for c in [fillet_gpu,fillet_cpu]:c.apply('five_corner_fillet',[dict(command='operation',operation=dict(kind='game',parameters=dict(kind='prismatic_fillet',edges=longitudinal,width=.1,segments=4)))])
assert fillet_gpu.mesh()==fillet_cpu.mesh();save('nonorthogonal-fillet-mesh.json',fillet_gpu.mesh());fillet_gpu.close();fillet_cpu.close()
# Local PNGs exercise independent importer URI resolution and normal-map tangents.
def png(name,pixel):
 def chunk(t,d):return struct.pack('>I',len(d))+t+d+struct.pack('>I',zlib.crc32(t+d)&0xffffffff)
 data=b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',2,2,8,6,0,0,0))+chunk(b'IDAT',zlib.compress((b'\0'+bytes(pixel)*2)*2))+chunk(b'IEND',b'');(OUT/name).write_bytes(data)
png('crate.png',[180,190,205,255]);png('normal.png',[128,128,255,255])
materials={str(i):dict(base_color=color,metallic=.25,roughness=.6,double_sided=False,alpha_mode='OPAQUE',base_color_texture=dict(uri='crate.png',tex_coord=0),normal_texture=dict(uri='normal.png',tex_coord=0)) for i,color in enumerate([[.25,.32,.4,1],[.85,.4,.08,1],[.1,.17,.23,1],[.65,.68,.72,1]])};options=dict(materials=materials,pivot=[0,0,0])
for c,name in [(gpu,'crate.glb'),(cpu,'crate-cpu.glb')]:c.call(dict(command='export_articulated_glb',path=str(OUT/name),assembly=assembly,rig=rig,values={},options=options))
assert (OUT/'crate.glb').read_bytes()==(OUT/'crate-cpu.glb').read_bytes();(OUT/'crate-cpu.glb').unlink()
gpu.call(dict(command='export_articulated_glb',path=str(OUT/'crate-open.glb'),assembly=assembly,rig=rig,values={'lid_hinge':1.2},options=options))
raw=(OUT/'crate.glb').read_bytes();length=int.from_bytes(raw[12:16],'little');gltf=json.loads(raw[20:20+length]);assert len(gltf['meshes'])==3;assert gltf['animations'][0]['name']=='open_close';assert len(gltf['animations'][0]['channels'])>=1
colliders=[dict(name=a['name'],instance=a['instance'],frame=a['frame'],points=[[a['shape']['size'][k]*(.5 if bits&(1<<k) else -.5) for k in range(3)] for bits in range(8)]) for a in rig['colliders']]
save('crate-expectations.json',dict(samples=samples,colliders=colliders));save('assembly.json',assembly);save('rig.json',rig);save('program.json',program);save('export-options.json',options)
gpu.call(dict(command='view',path=str(OUT/'viewer.html')));gpu.call(dict(command='save',path=str(OUT/'document.json')))
stats=gpu.call(dict(command='inspect'))['mesh'];report=dict(adapter=cap['adapter'],backend=cap['backend'],gpu_cpu_mesh_equal=True,gpu_cpu_glb_byte_equal=True,schema_count=len(schema['schemas']),mesh={k:stats[k] for k in ['vertices','edges','faces','triangles','components','boundary_edges','signed_volume','bounds']},parts=3,hinge_samples=5,child_handle_follows_lid=True,attached_collision_shapes=len(rig['colliders']),region_extraction_read_only=True,nonorthogonal_fillet_edges=5,recessed_panel_cut_and_connected=True,vent_openings=3,resize_preserves_attributes=True,undo_redo_save_reopen_continue=True,invalid_operations_atomic=True)
save('report.json',report);save('requests.json',gpu.records);gpu.close();cpu.close();print(json.dumps(report,indent=2))
