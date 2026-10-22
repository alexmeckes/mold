#!/usr/bin/env python3
"""Exercise actual JSONL GPU/reference replay and exported cosmetic receiver."""
import argparse, hashlib, json, math, subprocess
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
D=Path(__file__).resolve().parent; R=D.parents[1]
p=argparse.ArgumentParser();p.add_argument('--binary',type=Path,default=R/'target/release/mesh-cli');p.add_argument('--out',type=Path,required=True);a=p.parse_args();O=a.out.resolve()
assert not O.exists() or not any(O.iterdir()),'use fresh evidence directory'
O.mkdir(parents=True,exist_ok=True)
def save(n,v):(O/n).write_text(json.dumps(v,indent=2)+'\n')
save('inputs.json',{str(f.relative_to(R)):hashlib.sha256(f.read_bytes()).hexdigest() for f in [a.binary.resolve(),D/'receiver-program.json',D/'assembly.json',D/'export-options.json',Path(__file__).resolve()]})
class Client:
 def __init__(self,reference=False,label=None):
  self.label=label or ('reference' if reference else 'gpu');self.p=subprocess.Popen([str(a.binary),'run']+(['--reference'] if reference else []),stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True);self.rev=0;self.records=[]
 def call(self,r,ok=True):
  self.p.stdin.write(json.dumps(r)+'\n');self.p.stdin.flush();line=self.p.stdout.readline();assert line,'CLI exited';v=json.loads(line);self.records.append(dict(request=r,ok=v['ok'],error=v.get('error'),diagnostic=v.get('diagnostic')));save('requests-'+self.label+'.json',self.records)
  if v['ok']!=ok:save('failure-'+self.label+'.json',v);raise AssertionError(v)
  if not ok:return v
  x=v['result'];self.rev=x.get('current_revision',x.get('revision',self.rev));return x
 def apply(self,n,cmd,ok=True):return self.call(dict(command='apply',request_id=n,expected_revision=self.rev,commands=cmd),ok)
 def mesh(self):return self.call(dict(command='get_mesh'))['mesh']
 def close(self):self.p.stdin.close();assert self.p.wait(timeout=30)==0
program=json.loads((D/'receiver-program.json').read_text());assembly=json.loads((D/'assembly.json').read_text());options=json.loads((D/'export-options.json').read_text())
g,c=Client(),Client(True)
def both(fn):
 with ThreadPoolExecutor(max_workers=2) as pool:
  futures=[pool.submit(fn,cl) for cl in [g,c]]
  for f in futures:f.result()
maxima=dict(position=0.,uv0=0.,uv1=0.)
def delta(x,y):
 if isinstance(x,list):assert len(x)==len(y);return max((delta(v,w) for v,w in zip(x,y)),default=0.)
 return abs(x-y)
def compare(x,y):
 assert x.keys()==y.keys() and x['vertices'].keys()==y['vertices'].keys()
 maxima['position']=max(maxima['position'],max(delta(x['vertices'][k],y['vertices'][k]) for k in x['vertices']))
 assert x['faces'].keys()==y['faces'].keys()
 for k in x['faces']:
  f,h=dict(x['faces'][k]),dict(y['faces'][k]);maxima['uv0']=max(maxima['uv0'],delta(f.pop('corner_uvs'),h.pop('corner_uvs')));assert f==h,k
 f,h=dict(x.get('game_attributes',{})),dict(y.get('game_attributes',{}));fu,hu=f.pop('uv1',{}),h.pop('uv1',{});assert fu.keys()==hu.keys()
 for k in fu:maxima['uv1']=max(maxima['uv1'],delta(fu[k],hu[k]))
 assert f==h
 for k in x.keys()-{'vertices','faces','game_attributes'}:assert x[k]==y[k],k
 assert max(maxima.values())<=2e-6,maxima

def closed(mesh):
 uses={}
 for f in mesh['faces'].values():
  starts=[0]+f.get('hole_starts',[])+[len(f['vertices'])]
  for lo,hi in zip(starts,starts[1:]):
   ring=f['vertices'][lo:hi]
   for x,y in zip(ring,ring[1:]+ring[:1]):key=tuple(sorted([x,y]));uses[key]=uses.get(key,0)+1
 assert uses and all(n==2 for n in uses.values())

def chart_proof(mesh,label):
 rail=sorted((int(i),f) for i,f in mesh['faces'].items() if f['material']==7)
 assert len(rail)==18
 retained={str(i) for i,_ in rail[:6]}
 fresh={str(i) for i,_ in rail[6:]}
 for ident,face in mesh['faces'].items():
  if face['material']==0 or ident in retained:
   for k,v in enumerate(face['vertices']):
    x,y,z=mesh['vertices'][str(v)];expected=[x+.17*y+.21*z,.11*x+y+.31*z]
    assert delta(mesh['game_attributes']['uv1'][ident][k],expected)<=2e-6,(ident,expected)
  elif ident in fresh or face['material']==1:
   assert mesh['game_attributes']['uv1'][ident]==face['corner_uvs']
 for ident in fresh:
  for rgba in mesh['game_attributes']['colors'][ident]:
   assert min(delta(rgba,c) for c in [[.22,.27,.33,1],[.7,.35,.12,1]])<1e-6
 save('chart-proof-'+label+'.json',dict(retained_rail_faces=len(retained),generated_rail_faces=len(fresh),retained_uv1_matches_independent_world_projection=True,generated_uv1_equals_explicit_uv0_chart=True,generated_colors_match_one_source_chart=True))

def checkpoint(cl,mesh,label):
 closed(mesh);chart_proof(mesh,cl.label+'-'+label);assert cl.call(dict(command='intersections'))['intersections']==[]
 assert len(mesh['game_attributes']['uv1'])==len(mesh['faces'])==len(mesh['game_attributes']['colors'])
 # Port stays open; a neighboring housing point must hit.
 assert cl.call(dict(command='ray_cast',origin=[-1.25,.15,2],direction=[0,0,-1]))['hit'] is None
 assert cl.call(dict(command='ray_cast',origin=[-2.1,.15,2],direction=[0,0,-1]))['hit'] is not None
 resolved=cl.call(dict(command='assemble',assembly=assembly))['assembly']
 for part in resolved['parts'].values():closed(part['mesh'])
 save('assembly-'+cl.label+'-'+label+'.json',resolved)
 return resolved

def panel_proof(final,values,label):
 reports={}
 for name,source_material,target_material in [('side',3,2),('grip',5,4)]:
  prefix=json.loads(json.dumps(program))
  for key,value in values.items():prefix['parameters'][key]['value']=value
  index=next(i for i,step in enumerate(prefix['steps']) if step['name']==name+'_fit')
  operation=prefix['steps'][index]['action']['operation'];prefix['steps']=prefix['steps'][:index]
  cl=Client(False,label='inspect_'+name+'_'+label);cl.apply('prefix',[dict(command='define_program',program=prefix)]);source=cl.mesh()
  params=operation['params'];params['clearance']=values.get('clearance',program['parameters']['clearance']['value'])
  revision=cl.rev
  report=cl.call(dict(command='inspect_fitted_panel',selection=name+'_panel_color.faces',target_selection=operation['target_selection'],params=params))['fitted_panel']
  assert cl.rev==revision and cl.mesh()==source,'inspection mutated document'
  # Replay intentionally reallocates IDs. Match actual faces through coordinates
  # and inspect-contact correspondence, never by IDs from a fresh prefix document.
  def target_signatures(mesh):
   records=[]
   for ident,face in mesh['faces'].items():
    if face['material']!=target_material:continue
    value=dict(face);value['vertices']=[mesh['vertices'][str(v)] for v in face['vertices']]
    records.append(json.dumps([value,mesh['game_attributes']['uv1'][ident],mesh['game_attributes']['colors'][ident]],sort_keys=True))
   return Counter(records)
  assert target_signatures(source)==target_signatures(final)
  panel_vertices={v for f in final['faces'].values() if f['material']==source_material for v in f['vertices']}
  mapping={};near_vertices=set()
  for contact in report['contacts']:
   def match(point):
    vertex=min(panel_vertices,key=lambda v:math.dist(final['vertices'][str(v)],point))
    assert math.dist(final['vertices'][str(vertex)],point)<=2e-6
    return vertex
   mapping[contact['vertex']]=match(contact['far']);near_vertices.add(match(contact['near']))
   assert abs(contact['achieved_near_offset']-params['clearance'])<=2e-6
   assert abs(contact['achieved_thickness']-params['thickness'])<=2e-6
  assert len(set(mapping.values()))==len(mapping)==len(near_vertices)
  assert set(mapping.values()).isdisjoint(near_vertices)
  assert set(mapping.values())|near_vertices==panel_vertices
  actual_faces={tuple(f['vertices']):ident for ident,f in final['faces'].items() if f['material']==source_material}
  for ident,face in source['faces'].items():
   if face['material']!=source_material:continue
   actual=actual_faces[tuple(mapping[v] for v in face['vertices'])]
   assert final['faces'][actual]['corner_uvs']==face['corner_uvs']
   for channel in ['uv1','colors']:assert final['game_attributes'][channel][actual]==source['game_attributes'][channel][ident]
  assert report['minimum_separation_lower_bound']>=params['minimum_separation']
  reports[name]=report;save(name+'-source-'+label+'.json',source);cl.close()
 save('panel-proof-'+label+'.json',dict(reports=reports,target_channels_unchanged=True,front_channels_exact=True,read_only_inspection=True))

both(lambda cl:cl.apply('receiver',[dict(command='define_program',program=program)]))
before=g.mesh();reference=c.mesh();compare(before,reference);save('mesh.json',before);save('reference-mesh.json',reference)
panel_proof(before,{},'default')
resolved=checkpoint(g,before,'default');checkpoint(c,reference,'default');save('assembly-output.json',resolved)
# Assembly evidence independently transforms source corners and computes expected counts.
values={}
for inst in resolved['instances']:
 mesh=resolved['parts'][inst['part']]['mesh'];frame=inst['frame'];pts=[[frame['translation'][k]+sum(frame['rotation'][k][j]*v[j] for j in range(3)) for k in range(3)] for v in mesh['vertices'].values()]
 values[inst['name']]=dict(triangle_count=sum(len(f['vertices'])+2*len(f.get('hole_starts',[]))-2 for f in mesh['faces'].values()),world_bounds={s:[fn(v[k] for v in pts) for k in range(3)] for s,fn in [('min',min),('max',max)]},uv0=True,uv1=True,colors=True,material_names=[f'material_{m}' for m in sorted({f['material'] for f in mesh['faces'].values()})])
save('receiver-expectations.json',dict(samples=[dict(time=0,instances={i['name']:i['frame'] for i in resolved['instances']})],meshes=values))
g.call(dict(command='export_assembly_glb',path=str(O/'receiver.glb'),assembly=assembly,options=options));g.call(dict(command='save',path=str(O/'document.json')))
changed=dict(length=5.4,depth=.5,rim_width=.08,clearance=.05)
both(lambda cl:cl.apply('resize',[dict(command='set_parameters',values=changed)]))
after=g.mesh();after_ref=c.mesh();compare(after,after_ref);save('resized-mesh.json',after);save('resized-reference-mesh.json',after_ref);checkpoint(g,after,'resized');checkpoint(c,after_ref,'resized');panel_proof(after,changed,'resized')
# Actual geometry failure, inside program replay, must not publish partial geometry.
bad=json.loads(json.dumps(program))
for name,value in changed.items():bad['parameters'][name]['value']=value
for step in bad['steps']:
 if step['name']=='side_fit':step['action']['operation']['params']['projection']['direction']=[0,0,1]
rev=g.rev;failure=g.apply('projection_miss',[dict(command='replace_program',program=bad)],False)
assert failure.get('diagnostic',{}).get('step')=='side_fit',failure
assert failure['diagnostic'].get('cause'),failure
assert 'miss' in json.dumps(failure['diagnostic']['cause']).lower(),failure
assert g.rev==rev and g.mesh()==after;save('projection-miss-proof.json',failure)
for cl in [g,c]:cl.apply('invalid_parameter',[dict(command='set_parameters',values=dict(length=50))],False)
assert g.mesh()==after;g.call(dict(command='undo',expected_revision=g.rev));assert g.mesh()==before;g.call(dict(command='redo',expected_revision=g.rev));assert g.mesh()==after
g.call(dict(command='save',path=str(O/'resized-document.json')));r=Client(label='continued');r.call(dict(command='load',path=str(O/'resized-document.json'),expected_revision=0));assert r.mesh()==after;r.apply('continue',[dict(command='set_parameters',values={k:v['value'] for k,v in program['parameters'].items()})]);again=r.mesh();assert sorted(again['vertices'].values())==sorted(before['vertices'].values());r.close()
save('capabilities.json',g.call(dict(command='capabilities')))
save('report.json',dict(vertices=len(before['vertices']),faces=len(before['faces']),assembly_instances=len(resolved['instances']),triangles=sum(v['triangle_count'] for v in values.values()),maxima=maxima,tolerance=2e-6,remaining_fields_exact=True,closed_parts=True,no_authoring_intersections=True,port_open=True,all_faces_uv1_colors=True,undo_redo_native_continue=True,projection_failure_atomic=True,optimization='paused'))
g.close();c.close();print('Receiver acceptance passed')
