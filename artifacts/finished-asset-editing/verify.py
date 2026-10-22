#!/usr/bin/env python3
"""GPU/reference robot forearm replay, geometry, contacts, channels and persistence."""
import argparse,hashlib,json,math,subprocess
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
D=Path(__file__).resolve().parent;R=D.parents[1]
parser=argparse.ArgumentParser();parser.add_argument('--binary',type=Path,default=R/'target/release/mesh-cli');parser.add_argument('--out',type=Path,required=True);args=parser.parse_args();O=args.out.resolve()
if O.exists() and any(O.iterdir()):raise SystemExit('Choose fresh evidence directory')
O.mkdir(parents=True,exist_ok=True)
def save(n,v):(O/n).write_text(json.dumps(v,indent=2)+'\n')
save('inputs.json',{str(p.relative_to(R)):hashlib.sha256(p.read_bytes()).hexdigest() for p in [args.binary.resolve(),D/'forearm-program.json',D/'assembly.json',D/'export-options.json',Path(__file__).resolve()]})
class Client:
 def __init__(self,reference=False):
  self.label='reference' if reference else 'gpu';self.p=subprocess.Popen([str(args.binary),'run']+(['--reference'] if reference else []),stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True);self.rev=0;self.records=[]
 def call(self,r,ok=True):
  self.p.stdin.write(json.dumps(r)+'\n');self.p.stdin.flush();line=self.p.stdout.readline();assert line,'CLI exited';v=json.loads(line);self.records.append(dict(request=r,ok=v['ok'],error=v.get('error')))
  if v['ok']!=ok:save(f'failure-{self.label}.json',v);save(f'failed-{self.label}-requests.json',self.records);raise AssertionError(v)
  if not ok:return v
  x=v['result'];self.rev=x.get('current_revision',x.get('revision',self.rev));return x
 def apply(self,n,cmd,ok=True):return self.call(dict(command='apply',request_id=n,expected_revision=self.rev,commands=cmd),ok)
 def mesh(self):return self.call(dict(command='get_mesh'))['mesh']
 def close(self):self.p.stdin.close();assert self.p.wait(timeout=30)==0
p=json.loads((D/'forearm-program.json').read_text());a=json.loads((D/'assembly.json').read_text());options=json.loads((D/'export-options.json').read_text())
g,c=Client(),Client(True)
def both(fn):
 with ThreadPoolExecutor(max_workers=2) as pool:
  fs=[pool.submit(fn,cl) for cl in [g,c]]
  for f in fs:f.result()
maxima=dict(position=0.,uv0=0.,uv1=0.)
def delta(a,b):
 if isinstance(a,list):assert len(a)==len(b);return max((delta(v,w) for v,w in zip(a,b)),default=0.)
 return abs(a-b)
def compare(x,y):
 assert x.keys()==y.keys() and x['vertices'].keys()==y['vertices'].keys()
 maxima['position']=max(maxima['position'],max(delta(x['vertices'][k],y['vertices'][k]) for k in x['vertices']))
 assert x['faces'].keys()==y['faces'].keys()
 for key in x['faces']:
  af,bf=dict(x['faces'][key]),dict(y['faces'][key]);maxima['uv0']=max(maxima['uv0'],delta(af.pop('corner_uvs'),bf.pop('corner_uvs')));assert af==bf,key
 af,bf=dict(x.get('game_attributes',{})),dict(y.get('game_attributes',{}));au,bu=af.pop('uv1',{}),bf.pop('uv1',{});assert au.keys()==bu.keys()
 for key in au:maxima['uv1']=max(maxima['uv1'],delta(au[key],bu[key]))
 assert af==bf
 for key in x.keys()-{'vertices','faces','game_attributes'}:assert x[key]==y[key],key
 assert max(maxima.values())<=2e-6,maxima

def closed(mesh):
 uses={}
 for f in mesh['faces'].values():
  starts=[0]+f.get('hole_starts',[])+[len(f['vertices'])]
  for lo,hi in zip(starts,starts[1:]):
   ring=f['vertices'][lo:hi]
   for x,y in zip(ring,ring[1:]+ring[:1]):key=tuple(sorted([x,y]));uses[key]=uses.get(key,0)+1
 assert uses and all(n==2 for n in uses.values()),Counter(uses.values())
 return len(uses)
def components(mesh,material):
 faces=[f for f in mesh['faces'].values() if f['material']==material];pending={v for f in faces for v in f['vertices']};result=[]
 while pending:
  comp={next(iter(pending))}
  while True:
   grown=comp|{v for f in faces if comp.intersection(f['vertices']) for v in f['vertices']}
   if grown==comp:break
   comp=grown
  pending-=comp;result.append(comp)
 return result

def scalar(v,width):return v if isinstance(v,(int,float)) else width*v.get('scale',1)+v.get('offset',0)
def params(width):
 params=json.loads(json.dumps(p['steps'][-1]['action']['operation']['params']));params['samples']=[[scalar(v,width) for v in row] for row in params['samples']];return params

def dot(a,b):return sum(x*y for x,y in zip(a,b))
def sub(a,b):return [x-y for x,y in zip(a,b)]
def cross(a,b):return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
def contact_proof(cl,mesh,width,label):
 report=cl.call(dict(command='inspect_surface_attachments',selection='finish_cover.faces',params=params(width)))
 assert len(report['contacts']['samples'])==len(report['anchors'])==6
 comps=components(mesh,3);assert len(comps)==6 and all(len(x)==8 for x in comps)
 centers=[[sum(mesh['vertices'][str(v)][k] for v in comp)/8 for k in range(3)] for comp in comps]
 rows=[];used=set()
 for sample,hit,anchor in zip(params(width)['samples'],report['contacts']['samples'],report['anchors']):
  assert hit and not hit['ambiguous'];n=hit['normal'];point=hit['point'];assert abs(dot(n,n)-1)<1e-6
  assert abs(point[0]-sample[0])<2e-6 and abs(point[1]-sample[1])<2e-6 and 0<=sample[2]-point[2]<=2
  assert math.dist(anchor,[point[k]+.008*n[k] for k in range(3)])<1e-8
  index=min(range(len(centers)),key=lambda i:math.dist(centers[i],[anchor[k]+.0225*n[k] for k in range(3)]));assert index not in used;used.add(index)
  bottom=[centers[index][k]-.0225*n[k] for k in range(3)];assert math.dist(bottom,anchor)<2e-6,(bottom,anchor)
  face=mesh['faces'][str(hit['face'])];assert len(face['vertices']) in [3,4] and not face.get('hole_starts')
  triples=[[0,1,2]] if len(face['vertices'])==3 else ([[0,1,3],[1,2,3]] if face.get('quad_diagonal')=='one_three' else [[0,1,2],[0,2,3]])
  independent=[]
  for tri in triples:
   q=[mesh['vertices'][str(face['vertices'][j])] for j in tri];ab=sub(q[1],q[0]);ac=sub(q[2],q[0]);ap=sub(point,q[0]);nn=cross(ab,ac);ln=math.sqrt(dot(nn,nn));nn=[v/ln for v in nn];aa=dot(ab,ab);bb=dot(ab,ac);cc=dot(ac,ac);den=aa*cc-bb*bb;u=(cc*dot(ap,ab)-bb*dot(ap,ac))/den;v=(aa*dot(ap,ac)-bb*dot(ap,ab))/den
   if u>=-1e-6 and v>=-1e-6 and u+v<=1+1e-6 and abs(dot(ap,nn))<2e-6:independent.append(nn)
  assert independent and max(dot(nn,n) for nn in independent)>1-1e-6
  distances=[dot(sub(mesh['vertices'][str(v)],point),n) for v in comps[index]]
  assert abs(min(distances)-.008)<2e-6 and abs(max(distances)-.053)<2e-6,distances
  rows.append(dict(hit=hit,anchor=anchor,actual_bottom_anchor=bottom,minimum_plane_clearance=min(distances),maximum_plane_distance=max(distances)))
 assert len(used)==len(rows)==6
 save(f'contacts-{cl.label}-{label}.json',dict(samples=rows,clearance=.008,scope='anchor and rigid footprint relative to hit triangle; full mesh intersections separately rejected'))
 return rows

both(lambda cl:cl.apply('forearm',[dict(command='define_program',program=p)]))
before=g.mesh();ref=c.mesh();save('mesh.json',before);save('reference-mesh.json',ref);compare(before,ref);closed(before)
assert g.call(dict(command='intersections'))['intersections']==[]
for cl,m in [(g,before),(c,ref)]:contact_proof(cl,m,2.4,'default')
assert len(before['game_attributes']['uv1'])==len(before['faces']) and len(before['game_attributes']['colors'])==len(before['faces'])
# Before attachment, every copied face must retain source channels exactly.
q=dict(p,steps=p['steps'][:-1]);r=Client();r.apply('before_attach',[dict(command='define_program',program=q)]);source=r.mesh();r.close()
def signatures(mesh,material,vertices=None):
 return Counter(json.dumps([f['corner_uvs'],mesh['game_attributes']['uv1'][i],mesh['game_attributes']['colors'][i],f.get('shading'),f.get('quad_diagonal')],sort_keys=True) for i,f in mesh['faces'].items() if f['material']==material and (vertices is None or set(f['vertices'])<=vertices))
original=signatures(source,3);copies=signatures(before,3);assert copies==Counter({k:v*6 for k,v in original.items()})
for comp in components(before,3):assert signatures(before,3,comp)==original
for i,f in source['faces'].items():
 if f['material']==3:continue
 assert all(before['vertices'][str(v)]==source['vertices'][str(v)] for v in f['vertices'])
 assert before['faces'][i]==f and before['game_attributes']['uv1'][i]==source['game_attributes']['uv1'][i] and before['game_attributes']['colors'][i]==source['game_attributes']['colors'][i]
save('channel-proof.json',dict(source_head_faces=sum(original.values()),copied_head_faces=sum(copies.values()),copies=6,uv0_uv1_colors_shading_diagonal_exact=True,target_and_cuff_unchanged=True))
# Curved support edits are exercised before the regional recess reconstructs that region.
q=dict(p,steps=p['steps'][:next(i for i,s in enumerate(p['steps']) if s['name']=='panel_region')]);r=Client(True);r.apply('supports',[dict(command='define_program',program=q)]);support=r.mesh();r.close();save('support-mesh.json',support)
support_faces=[f for f in support['faces'].values() if f['material']==0]
assert all(len(f['vertices'])==4 and f.get('quad_diagonal') is not None for f in support_faces)
assert len(support_faces)==48
# Inspect the bore: corners are rounded inward while the central opening stays open.
assert g.call(dict(command='ray_cast',origin=[4,0,1],direction=[0,0,-1]))['hit'] is None
assert g.call(dict(command='ray_cast',origin=[2.75,0,1],direction=[0,0,-1]))['hit'] is not None
resolved=g.call(dict(command='assemble',assembly=a))['assembly'];save('assembly-output.json',resolved);assert len(resolved['instances'])==4
for part in resolved['parts'].values():closed(part['mesh'])
values={}
for inst in resolved['instances']:
 mesh=resolved['parts'][inst['part']]['mesh'];frame=inst['frame'];pts=[[frame['translation'][k]+sum(frame['rotation'][k][j]*v[j] for j in range(3)) for k in range(3)] for v in mesh['vertices'].values()]
 values[inst['name']]=dict(triangle_count=sum(len(f['vertices'])+2*len(f.get('hole_starts',[]))-2 for f in mesh['faces'].values()),world_bounds={s:[fn(p[k] for p in pts) for k in range(3)] for s,fn in [('min',min),('max',max)]},uv0=True,uv1=True,colors=True,material_names=[f'material_{m}' for m in sorted({f['material'] for f in mesh['faces'].values()})])
save('forearm-expectations.json',dict(samples=[dict(time=0,instances={i['name']:i['frame'] for i in resolved['instances']})],meshes=values))
g.call(dict(command='export_assembly_glb',path=str(O/'forearm.glb'),assembly=a,options=options));g.call(dict(command='save',path=str(O/'document.json')))
both(lambda cl:cl.apply('resize',[dict(command='set_parameters',values=dict(width=2.5,panel_depth=.03))]))
after=g.mesh();ref_after=c.mesh();compare(after,ref_after);closed(after);save('resized-mesh.json',after);save('resized-reference-mesh.json',ref_after)
for cl,m in [(g,after),(c,ref_after)]:contact_proof(cl,m,2.5,'resized')
for comp in components(after,3):assert signatures(after,3,comp)==original
# Semantic attachment miss must reject atomically within the completed workflow.
replacement=json.loads(json.dumps(p))
replacement['parameters']['width']['value']=2.5
replacement['parameters']['panel_depth']['value']=.03
replacement['steps'][-1]['action']['operation']['params']['samples']=[[50,50,1]]
revision=g.rev
rejection=g.apply('missed_attachment',[dict(command='replace_program',program=replacement)],False)
assert 'sample missed selected target' in rejection['diagnostic']['cause']['condition'],rejection
unchanged=g.mesh();assert g.rev==revision and unchanged==after
save('miss-rejection-proof.json',rejection)
for cl in [g,c]:cl.apply('invalid',[dict(command='set_parameters',values=dict(width=20))],False)
assert g.mesh()==after;g.call(dict(command='undo',expected_revision=g.rev));assert g.mesh()==before;g.call(dict(command='redo',expected_revision=g.rev));assert g.mesh()==after
g.call(dict(command='save',path=str(O/'resized-document.json')));r=Client();r.call(dict(command='load',path=str(O/'resized-document.json'),expected_revision=0));assert r.mesh()==after;r.apply('continue',[dict(command='set_parameters',values=dict(width=2.4,panel_depth=.025))]);assert sorted(r.mesh()['vertices'].values())==sorted(before['vertices'].values());r.close()
save('capabilities.json',g.call(dict(command='capabilities')));save('requests.json',g.records);save('reference-requests.json',c.records)
save('report.json',dict(vertices=len(before['vertices']),faces=len(before['faces']),support_quads=len(support_faces),assembly_instances=4,triangles=sum(v['triangle_count'] for v in values.values()),maxima=maxima,tolerance=2e-6,remaining_fields_exact=True,closed_parts=True,no_authoring_intersections=True,attachment_clearance=.008,attachment_checks=24,source_channels_exact=True,all_faces_uv1_colors=True,undo_redo_native_continue=True,optimization='paused'))
g.close();c.close();print('Robot forearm acceptance passed')
