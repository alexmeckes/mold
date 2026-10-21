#!/usr/bin/env python3
"""GPU-default modular doorway acceptance with explicit CPU oracle and portable manifests."""
import argparse, json, subprocess, struct, zlib
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
FIX=Path(__file__).resolve().parent
p=argparse.ArgumentParser(description=__doc__);p.add_argument('--out',type=Path,default=FIX/'verified');OUT=p.parse_args().out.resolve()
if OUT.exists() and any(OUT.iterdir()):raise SystemExit('Choose a fresh evidence output directory')
OUT.mkdir(parents=True,exist_ok=True)
def save(n,v):(OUT/n).write_text(json.dumps(v,indent=2)+'\n')
class Client:
 def __init__(self,ref=False):
  self.p=subprocess.Popen([str(ROOT/'target/release/mesh-cli'),'run']+(['--reference'] if ref else []),stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True);self.rev=0;self.records=[]
 def call(self,r,ok=True):
  self.p.stdin.write(json.dumps(r)+'\n');self.p.stdin.flush();line=self.p.stdout.readline();assert line,'CLI exited';v=json.loads(line);self.records.append({'request':r,'ok':v['ok']});assert v['ok']==ok,v
  if not ok:return v
  v=v['result'];self.rev=v.get('current_revision',v.get('revision',self.rev));return v
 def apply(self,n,commands,ok=True):return self.call({'command':'apply','request_id':n,'expected_revision':self.rev,'commands':commands},ok)
 def mesh(self):return self.call({'command':'get_mesh'})['mesh']
 def close(self):self.p.stdin.close();assert self.p.wait(timeout=30)==0
program=json.loads((FIX/'doorway-program.json').read_text());assembly=json.loads((FIX/'assembly.json').read_text());collision=json.loads((FIX/'collision.json').read_text())
gpu,cpu=Client(),Client(True)
cap=gpu.call({'command':'capabilities'});schema=gpu.call({'command':'schema'})
assert 'modular_game_assets_v1' in cap['document_capabilities']
assert {'bezier_sweep','quad_bridge','grid_fill','unwrap_charts','texel_density'} <= set(schema['game_contracts'])
import jsonschema
for s in schema['schemas'].values():jsonschema.Draft202012Validator.check_schema(s)
for key,v in [('program',program),('assembly',assembly),('collision',collision)]:jsonschema.validate(v,schema['schemas'][key])
for c in [gpu,cpu]:c.apply('doorway',[{'command':'define_program','program':program}])
before=gpu.mesh();assert before==cpu.mesh()
assert len(before['game_attributes']['uv1'])==len(before['faces'])
assert len(before['game_attributes']['colors'])==len(before['faces'])
assert gpu.call({'command':'intersections'})['intersections']==[]
for x,z,hit in [(0,1.5,False),(0,2.75,True),(1.2,1,True)]:
 r={'origin':[x,-2,z],'direction':[0,1,0]}
 assert (gpu.call(dict(command='ray_cast',**r))['hit'] is not None)==hit
 assert (gpu.call(dict(command='collision_ray_cast',spec=collision,**r))['hit'] is not None)==hit
resolved=gpu.call({'command':'assemble','assembly':assembly})['assembly'];assert len(resolved['parts'])==3 and len(resolved['instances'])==4
mounted=next(i for i in resolved['instances'] if i['name']=='mounted_panel');assert mounted['frame']['translation']==[1.25,-.35,1.35] or all(abs(a-b)<1e-6 for a,b in zip(mounted['frame']['translation'],[1.25,-.35,1.35]))
assert resolved==cpu.call({'command':'assemble','assembly':assembly})['assembly']
# Invalid snap manifest and failed dimension edit cannot mutate modeling state.
bad=json.loads(json.dumps(assembly));bad['instances'][1]['placement']['target_socket']='missing'
gpu.call({'command':'assemble','assembly':bad},False);assert gpu.mesh()==before
for c in [gpu,cpu]:c.apply('resize',[{'command':'set_parameters','values':{'door_height':3.5,'panel_width':.7}}])
after=gpu.mesh();assert before!=after and after==cpu.mesh()
assert len(after['game_attributes']['uv1'])==len(after['faces'])
assert len(after['game_attributes']['colors'])==len(after['faces'])
assert gpu.call({'command':'assemble','assembly':assembly})['assembly']==cpu.call({'command':'assemble','assembly':assembly})['assembly']
gpu.apply('invalid',[{'command':'set_parameters','values':{'door_height':-1}}],False);assert gpu.mesh()==after
# Undo/redo precisely restores authored meshes and all attributes.
gpu.call({'command':'undo','expected_revision':gpu.rev});assert gpu.mesh()==before
gpu.call({'command':'redo','expected_revision':gpu.rev});assert gpu.mesh()==after
gpu.call({'command':'save','path':str(OUT/'document.json')})
reopened=Client();reopened.call({'command':'load','path':str(OUT/'document.json'),'expected_revision':0});assert reopened.mesh()==after
assert reopened.call({'command':'assemble','assembly':assembly})['assembly']==gpu.call({'command':'assemble','assembly':assembly})['assembly']
reopened.apply('continue',[{'command':'set_parameters','values':{'door_height':3,'panel_width':.6}}]);assert len(reopened.mesh()['faces'])==len(before['faces']);reopened.close()
# Restore baseline dimensions for the exported collider/visual pair.
for c in [gpu,cpu]:c.apply('baseline',[{'command':'set_parameters','values':{'door_height':3,'panel_width':.6}}])
assert gpu.mesh()==cpu.mesh()
# Tiny local PNG fixtures exercise external color/normal URI resolution.
def png(name,pixels):
 def chunk(t,d):return struct.pack('>I',len(d))+t+d+struct.pack('>I',zlib.crc32(t+d)&0xffffffff)
 data=b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',2,2,8,6,0,0,0))+chunk(b'IDAT',zlib.compress(b''.join(b'\0'+bytes(pixels[y*8:(y+1)*8]) for y in range(2))))+chunk(b'IEND',b'');(OUT/name).write_bytes(data)
png('panel.png',[90,150,175,255,130,200,220,255,130,200,220,255,90,150,175,255]);png('normal.png',[128,128,255,255]*4)
materials={str(i):{'base_color':color,'metallic':.35,'roughness':.55,'double_sided':False,'alpha_mode':'OPAQUE','base_color_texture':{'uri':'panel.png','tex_coord':0},'normal_texture':{'uri':'normal.png','tex_coord':0}} for i,color in enumerate([[.45,.52,.6,1],[.3,.8,.9,1],[.85,.35,.08,1]])}
options={'materials':materials,'pivot':[0,0,0]}
for c,name in [(gpu,'doorway.glb'),(cpu,'doorway-cpu.glb')]:c.call({'command':'export_assembly_glb','path':str(OUT/name),'assembly':assembly,'options':options})
assert (OUT/'doorway.glb').read_bytes()==(OUT/'doorway-cpu.glb').read_bytes()
(OUT/'doorway-cpu.glb').unlink()
raw=(OUT/'doorway.glb').read_bytes();n=int.from_bytes(raw[12:16],'little');gltf=json.loads(raw[20:20+n]);assert len(gltf['meshes'])==3
mesh_nodes=[n for n in gltf['nodes'] if 'mesh' in n];assert len(mesh_nodes)==4
assert len(set(n['mesh'] for n in mesh_nodes))==3
assert {'mounted_panel','spare_panel','frame','cable'} <= {n['name'] for n in mesh_nodes}
assert any('panel_mount' in n.get('name','') for n in gltf['nodes'])
gpu.call({'command':'view','path':str(OUT/'viewer.html')})
gpu.call({'command':'save','path':str(OUT/'document.json')})
save('assembly.json',assembly);save('collision.json',collision);save('collision-output.json',gpu.call({'command':'build_collision','spec':collision}));save('export-options.json',options)
stats=gpu.call({'command':'inspect'})['mesh']
report={'adapter':cap['adapter'],'backend':cap['backend'],'gpu_cpu_mesh_equal':True,'gpu_cpu_glb_byte_equal':True,'schema_count':len(schema['schemas']),'mesh':{k:stats[k] for k in ['vertices','edges','faces','triangles','components','boundary_edges','signed_volume','bounds']},'part_count':3,'instance_count':4,'doorway_aperture_visual_and_collision_clear':True,'resize_preserves_attributes':True,'undo_redo_save_reopen_continue':True,'invalid_operations_atomic':True}
save('report.json',report);save('requests.json',gpu.records);gpu.close();cpu.close();print(json.dumps(report,indent=2))
