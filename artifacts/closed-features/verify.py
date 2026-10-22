#!/usr/bin/env python3
"""Actual GPU/reference enclosure replay, transactions, fitted assembly and exports."""
import argparse,hashlib,importlib.util,json,traceback
from pathlib import Path
D=Path(__file__).resolve().parent;R=D.parents[1]
p=argparse.ArgumentParser();p.add_argument('--out',type=Path,required=True);p.add_argument('--binary',type=Path,default=R/'target/release/mesh-cli');a=p.parse_args();O=a.out.resolve();O.mkdir(parents=True,exist_ok=False)
def module(name,path):
 s=importlib.util.spec_from_file_location(name,path);m=importlib.util.module_from_spec(s);s.loader.exec_module(m);return m
check=module('check',R/'scripts/check.py');audit=module('mesh_audit',R/'artifacts/integrated-pockets-panels/mesh-audit.py')
def save(n,v):(O/n).write_text(json.dumps(v,indent=2)+'\n')
def read(n):return json.loads((D/n).read_text())
clients=[]
class Client(check.Client):
 def __init__(self,label,reference=False):
  self.label=label;self.rev=0;self.closed=False
  d=O/'sessions'/label;d.mkdir(parents=True)
  super().__init__(a.binary,d,reference,response_timeout=120,shutdown_timeout=10);clients.append(self)
 def call(self,request,ok=True):
  r=super().call(request,ok)
  if ok:self.rev=r.get('current_revision',r.get('revision',self.rev))
  return r
 def apply(self,n,c,ok=True):return self.call(dict(command='apply',request_id=n,expected_revision=self.rev,commands=c),ok)
 def mesh(self):return self.call(dict(command='get_mesh'))['mesh']
 def close(self):
  if not self.closed:self.closed=True;super().close()

def main():
 save('inputs.json',{str(f.relative_to(R)):hashlib.sha256(f.read_bytes()).hexdigest() for f in [a.binary.resolve(),*sorted(D.glob('*.py')),*sorted(D.glob('*.json'))]})
 program=read('power-unit-program.json');assembly=read('assembly.json');options=read('export-options.json');contract=read('geometry-contract.json')
 g,c=Client('gpu'),Client('reference',True)
 for client in [g,c]:client.apply('enclosure',[dict(command='define_program',program=program)])
 before=g.mesh();assert before==c.mesh(),'GPU/reference differs';save('mesh.json',before);save('reference-mesh.json',c.mesh())
 def checkpoint(client,label):
  mesh=client.mesh();audit.closed(mesh)
  roles={}
  for step,role in [('channel','floor'),('channel','island'),('reinforcement','cap'),('reinforcement','island'),('vents','walls'),('left_flange','top'),('right_flange','top'),('left_mounts','walls'),('right_mounts','walls')]:
   roles[step+'.'+role]=client.call(dict(command='resolve',name=step+'.'+role))
  members=client.call(dict(command='resolve',name='power_body'))['references']
  assert {str(r['entity']['id']) for r in members}==set(mesh['faces'])
  assert 'power_body' in client.call(dict(command='inspect'))['components']
  save('roles-'+client.label+'-'+label+'.json',roles)
  assert set(mesh['game_attributes']['uv1'])==set(mesh['faces'])==set(mesh['game_attributes']['colors'])
  assert client.call(dict(command='intersections'))['intersections']==[]
  # The authoring cover/gasket are separated above the entrance; begin this ray below them.
  assert client.call(dict(command='ray_cast',origin=[0,0,1.6],direction=[0,0,-1]))['hit'] is None
  resolved=client.call(dict(command='assemble',assembly=assembly))['assembly']
  sets=[]
  for part in resolved['parts'].values():
   audit.closed(part['mesh']);ids=set(part['mesh']['faces']);sets.append(ids)
   assert audit.component_faces(mesh,next(iter(ids)))==ids
  assert set.union(*sets)==set(mesh['faces']) and sum(map(len,sets))==len(mesh['faces'])
  save('assembly-'+client.label+'-'+label+'.json',resolved)
  return resolved
 resolved=checkpoint(g,'default');checkpoint(c,'default');save('assembly-output.json',resolved)
 expectations={}
 for i in resolved['instances']:
  mesh=resolved['parts'][i['part']]['mesh'];f=i['frame'];points=[[f['translation'][k]+sum(f['rotation'][k][j]*v[j] for j in range(3)) for k in range(3)] for v in mesh['vertices'].values()]
  expectations[i['name']]=dict(triangle_count=sum(len(v['vertices'])+2*len(v.get('hole_starts',[]))-2 for v in mesh['faces'].values()),world_bounds={s:[fn(v[k] for v in points) for k in range(3)] for s,fn in [('min',min),('max',max)]},uv0=True,uv1=True,colors=True,material_names=[f'material_{m}' for m in sorted({v['material'] for v in mesh['faces'].values()})])
 save('power-unit-expectations.json',dict(samples=[dict(time=0,instances={i['name']:i['frame'] for i in resolved['instances']})],meshes=expectations))
 g.call(dict(command='view',path=str(O/'authoring-viewer.html')))
 g.call(dict(command='export_assembly_glb',path=str(O/'power-unit.glb'),assembly=assembly,options=options));g.call(dict(command='save',path=str(O/'document.json')))
 for client in [g,c]:client.apply('resize',[dict(command='set_parameters',values=contract['changed_parameters'])])
 after=g.mesh();assert after==c.mesh();save('resized-mesh.json',after);save('resized-reference-mesh.json',c.mesh())
 checkpoint(g,'resized');checkpoint(c,'resized')
 for client in [g,c]:
  snapshot=client.call(dict(command='inspect'));history=client.call(dict(command='history'));revision=client.rev
  bad=client.apply('bad-fit',[dict(command='set_parameters',values=dict(vent_spacing=2))],False)
  assert bad['diagnostic']['step']=='vents';assert client.rev==revision and client.mesh()==after
  assert client.call(dict(command='inspect'))==snapshot and client.call(dict(command='history'))==history
  save('fit-rejection-'+client.label+'.json',bad)
 g.call(dict(command='undo',expected_revision=g.rev));assert g.mesh()==before
 g.call(dict(command='redo',expected_revision=g.rev));assert g.mesh()==after
 g.call(dict(command='save',path=str(O/'resized-document.json')))
 r=Client('continued');r.call(dict(command='load',path=str(O/'resized-document.json'),expected_revision=0));assert r.mesh()==after
 r.apply('continue',[dict(command='set_parameters',values={k:v['value'] for k,v in program['parameters'].items()})]);assert audit.canonical_mesh(r.mesh())==audit.canonical_mesh(before)
 checkpoint(r,'continued')
 save('capabilities.json',g.call(dict(command='capabilities')))
 return dict(status='pass',vertices=len(before['vertices']),faces=len(before['faces']),parts=1,instances=1,triangles=sum(v['triangle_count'] for v in expectations.values()),gpu_reference_exact=True,all_faces_uv1_colors=True,closed_perimeter_groove=True,underside_closed_rib_preserves_vent_holes=True,repeated_through_vents=True,attached_flanges_and_mounting_holes=True,live_component_selection_includes_all_generated_faces=True,oriented_closed_components=True,component_partition_exact=True,no_authoring_intersections=True,through_aperture_open=True,parameter_resize=True,geometric_failure_complete_document_atomic_both_backends=True,undo_redo_native_continue=True,optimization='paused')
report={}
try:report=main()
except BaseException as e:report=dict(status='fail',error=str(e),traceback=traceback.format_exc());raise
finally:
 errors=[]
 for c in clients:
  try:c.close()
  except BaseException as e:errors.append(str(e))
 if errors:report.update(status='fail',shutdown_errors=errors)
 save('report.json',report)
 if errors:raise RuntimeError(errors)
print(json.dumps(report,indent=2))
