#!/usr/bin/env python3
"""Reproducible GPU/reference helmet regeneration and articulation acceptance."""
import argparse,json,math,subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
D=Path(__file__).resolve().parent;R=D.parents[1];O=D/'verified/helmet';O.mkdir(parents=True,exist_ok=True)
def save(n,v):(O/n).write_text(json.dumps(v,indent=2)+'\n')
class Client:
 def __init__(self,reference=False):
  self.p=subprocess.Popen([str(R/'target/release/mesh-cli'),'run']+(['--reference'] if reference else []),stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True);self.rev=0;self.records=[]
 def call(self,r,ok=True):
  self.p.stdin.write(json.dumps(r)+'\n');self.p.stdin.flush();v=json.loads(self.p.stdout.readline());self.records.append(dict(request=r,ok=v['ok'],error=v.get('error')));assert v['ok']==ok,v
  if not ok:return v
  x=v['result'];self.rev=x.get('current_revision',x.get('revision',self.rev));return x
 def apply(self,n,cmd,ok=True):return self.call(dict(command='apply',request_id=n,expected_revision=self.rev,commands=cmd),ok)
 def mesh(self):return self.call(dict(command='get_mesh'))['mesh']
 def close(self):self.p.stdin.close();assert self.p.wait(timeout=30)==0
parser=argparse.ArgumentParser();parser.add_argument('--cached-baseline',action='store_true',help='Reuse persisted native + separately measured reference baseline; resize still regenerates on each backend');args=parser.parse_args()
p=json.loads((D/'helmet-program.json').read_text());a=json.loads((D/'assembly.json').read_text());rig=json.loads((D/'rig.json').read_text())
g,c=Client(),Client(True)
def both(fn):
 with ThreadPoolExecutor(max_workers=2) as pool:
  results=[pool.submit(fn,cl) for cl in [g,c]]
  for result in results:result.result()
uv_maxima={"uv0":0.,"uv1":0.}
def floats(a,b):
 if isinstance(a,list):
  assert len(a)==len(b);return max((floats(v,w) for v,w in zip(a,b)),default=0.)
 return abs(a-b)
def compare(x,y):
 assert x.keys()==y.keys();assert x['vertices'].keys()==y['vertices'].keys()
 maximum=max(floats(x['vertices'][k],y['vertices'][k]) for k in x['vertices']);assert maximum<=2e-6,maximum
 assert x['faces'].keys()==y['faces'].keys()
 for k in x['faces']:
  a,b=dict(x['faces'][k]),dict(y['faces'][k]);delta=floats(a.pop('corner_uvs'),b.pop('corner_uvs'));uv_maxima['uv0']=max(uv_maxima['uv0'],delta);assert delta<=2e-6,('uv0',k,delta);assert a==b,('face',k)
 a,b=dict(x['game_attributes']),dict(y['game_attributes']);au,bu=a.pop('uv1'),b.pop('uv1');assert au.keys()==bu.keys()
 for k in au:
  delta=floats(au[k],bu[k]);uv_maxima['uv1']=max(uv_maxima['uv1'],delta);assert delta<=2e-6,('uv1',k,delta)
 assert a==b,'non-UV game attributes'
 for k in x.keys()-{'vertices','faces','game_attributes'}:assert x[k]==y[k],k
 return maximum
both(lambda cl:cl.call(dict(command='load',expected_revision=0,path=str(O/'document.json'))) if args.cached_baseline else cl.apply('helmet',[dict(command='define_program',program=p)]))
before=g.mesh();reference=json.loads((O/'reference-mesh.json').read_text()) if args.cached_baseline else c.mesh();save('reference-mesh.json',reference);save('mesh.json',before);max_delta=compare(before,reference);g.call(dict(command='save',path=str(O/'baseline-document.json')))
assert g.call(dict(command='intersections'))['intersections']==[]
for m in range(5):
 for channel in [0,1]:
  d=g.call(dict(command='uv_diagnostics',selection=f'part_{m}.faces',channel=channel,texture_size=[2048,2048]))['diagnostics'];assert not d['overlaps'];assert all(t['signed_uv_area']>0 and math.isfinite(t['stretch_max']) for t in d['triangles']);save(f'uv-{m}-{channel}.json',d)
  for chart in range(len(d['charts'])):
   ts=[t for t in d['triangles'] if t['chart']==chart];density=math.sqrt(sum(t['signed_uv_area'] for t in ts)*2048**2/sum(t['world_area'] for t in ts));assert abs(density/128-1)<1e-5,(m,channel,chart,density)
assert len(before['game_attributes']['uv1'])==len(before['faces']);assert len(before['game_attributes']['colors'])==len(before['faces'])
frames=g.call(dict(command='shading_frames'));normals=frames['normals'];assert all(all(math.isfinite(x) for x in t) and abs(sum(x*x for x in t[:3])-1)<2e-5 and t[3] in [-1,1] for tri in frames['tangents'] for t in tri);assert all(all(math.isfinite(x) for x in n) and abs(sum(x*x for x in n)-1)<2e-5 for tri in normals for n in tri)
assert all(abs(sum(n[k]*t[k] for k in range(3)))<2e-5 for ns,ts in zip(frames['normals'],frames['tangents']) for n,t in zip(ns,ts))
for face in before['faces'].values():
 if face['material'] in [0,1,2]:assert face['shading']=='smooth'
samples=[]
for time in [0,.25,.5,.75,1]:
 pose=g.call(dict(command='sample_assembly_clip',assembly=a,rig=rig,clip='visor_open_close',time=time))['pose'];frames={i['name']:i['frame'] for i in pose['assembly']['instances']};samples.append(dict(clip='visor_open_close',time=time,instances=frames,points=[dict(instance='visor',local=[0,0,0],world=[0,-.75,.48])],collider_bounds={q['name']:q['bounds'] for q in pose['collision']['parts']}))
assert samples[0]['instances']==samples[-1]['instances'];assert samples[0]['collider_bounds']['visor_proxy']!=samples[2]['collider_bounds']['visor_proxy']
colliders=[dict(name=q['name'],instance=q['instance'],frame=q['frame'],points=[[q['shape']['size'][k]*(.5 if bits&(1<<k) else -.5) for k in range(3)] for bits in range(8)]) for q in rig['colliders']];save('helmet-expectations.json',dict(samples=samples,colliders=colliders))
both(lambda cl:cl.apply('resize',[dict(command='set_parameters',values=dict(width=2.08,sharpness=.55))]))
after=g.mesh();resize_reference=c.mesh();save('resize-gpu-mesh.json',after);save('resize-reference-mesh.json',resize_reference);assert len(after['game_attributes']['uv1'])==len(after['faces']);assert len(after['game_attributes']['colors'])==len(after['faces']);assert all(f['shading']=='smooth' for f in after['faces'].values() if f['material'] in [0,1,2]);assert len(g.call(dict(command='assemble',assembly=a))['assembly']['parts'])==4;max_delta=max(max_delta,compare(after,resize_reference));assert after!=before
def xextent(m):return max(m['vertices'][str(v)][0] for f in m['faces'].values() if f['material']==0 for v in f['vertices'])-min(m['vertices'][str(v)][0] for f in m['faces'].values() if f['material']==0 for v in f['vertices'])
assert xextent(after)>xextent(before)+.01
for cl in [g,c]:cl.apply('invalid',[dict(command='set_parameters',values=dict(width=-1))],False)
assert g.mesh()==after
g.call(dict(command='undo',expected_revision=g.rev));assert g.mesh()==before
g.call(dict(command='redo',expected_revision=g.rev));assert g.mesh()==after
g.call(dict(command='save',path=str(O/'resized-document.json')));r=Client();r.call(dict(command='load',expected_revision=0,path=str(O/'resized-document.json')));assert r.mesh()==after;r.apply('continue',[dict(command='set_parameters',values=dict(width=2,sharpness=.6))]);assert r.mesh()!=after;assert sorted(r.mesh()['vertices'].values())==sorted(before['vertices'].values());assert len(r.call(dict(command='assemble',assembly=a))['assembly']['parts'])==4;r.close()
both(lambda cl:cl.apply('baseline',[dict(command='set_parameters',values=dict(width=2,sharpness=.6))]))
final_reference=c.mesh();max_delta=max(max_delta,compare(g.mesh(),final_reference));save('reference-mesh.json',final_reference);save('mesh.json',g.mesh())
for m in range(5):
 for channel in [0,1]:save(f'uv-{m}-{channel}.json',g.call(dict(command='uv_diagnostics',selection=f'part_{m}.faces',channel=channel,texture_size=[2048,2048]))['diagnostics'])
g.call(dict(command='save',path=str(O/'document.json')));g.call(dict(command='view',path=str(O/'source.html')))
colors=[[.32,.38,.43,1],[.1,.6,.75,.4],[.95,.35,.06,1],[.18,.22,.26,1],[.06,.1,.12,1]];options=dict(pivot=[0,0,0],materials={str(i):dict(base_color=v,metallic=.45 if i!=1 else .05,roughness=.32 if i!=1 else .12,double_sided=i in[1,2],alpha_mode='BLEND' if i==1 else 'OPAQUE') for i,v in enumerate(colors)})
for name,value in [('helmet.glb',0),('helmet-open.glb',1.2)]:g.call(dict(command='export_articulated_glb',path=str(O/name),assembly=a,rig=rig,values=dict(visor_hinge=value),options=options))
save('program.json',p);save('assembly.json',a);save('rig.json',rig);save('export-options.json',options)
density_reports=[dict(material=m,channel=ch,charts=len((d:=json.loads((O/f'uv-{m}-{ch}.json').read_text()))['charts']),triangle_density_min=d['density_min'],triangle_density_max=d['density_max']) for m in range(5) for ch in [0,1]]
save('report.json',dict(density_target=128,density_atlas=[2048,2048],density_reports=density_reports,gpu_cpu_max_position_delta=max_delta,position_tolerance=2e-6,uv_maxima=uv_maxima,uv_tolerance=2e-6,topology_material_shading_edges_colors_exact=True,parameter_regeneration=True,undo_redo_native_reopen=True,native_reopen_continue=True,invalid_parameter_atomic=True,uv_materials=5,uv_channels=2,explicit_visor_pins=2,hinge_samples=5));save('requests.json',g.records);save('reference-requests.json',c.records);g.close();c.close();print('helmet acceptance passed')
