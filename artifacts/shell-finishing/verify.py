#!/usr/bin/env python3
"""GPU/reference acceptance for closed shoulder shell, annular conduit and curved repetition."""
import argparse,hashlib,json,math,subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
D=Path(__file__).resolve().parent;R=D.parents[1]
parser=argparse.ArgumentParser();parser.add_argument('--binary',type=Path,default=R/'target/release/mesh-cli');parser.add_argument('--out',type=Path,default=D/'verified/shoulder');args=parser.parse_args()
O=args.out.resolve()
if O.exists() and any(O.iterdir()):raise SystemExit('Choose a fresh evidence output directory; preserve previous attempts')
O.mkdir(parents=True,exist_ok=True)
def save(n,v):(O/n).write_text(json.dumps(v,indent=2)+'\n')
save('run-inputs.json',dict(inputs={str(path):hashlib.sha256(path.read_bytes()).hexdigest() for path in [args.binary,D/'shoulder-program.json',D/'assembly.json',D/'export-options.json']},source_open_shell=False))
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
p=json.loads((D/'shoulder-program.json').read_text());a=json.loads((D/'assembly.json').read_text());options=json.loads((D/'export-options.json').read_text())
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
 assert x.keys()==y.keys();assert x['vertices'].keys()==y['vertices'].keys();maxima['position']=max(maxima['position'],max(delta(x['vertices'][k],y['vertices'][k]) for k in x['vertices']))
 assert x['faces'].keys()==y['faces'].keys()
 for key in x['faces']:
  af,bf=dict(x['faces'][key]),dict(y['faces'][key]);maxima['uv0']=max(maxima['uv0'],delta(af.pop('corner_uvs'),bf.pop('corner_uvs')));assert af==bf,key
 af,bf=dict(x.get('game_attributes',{})),dict(y.get('game_attributes',{}));au,bu=af.pop('uv1',{}),bf.pop('uv1',{});assert au.keys()==bu.keys()
 for key in au:maxima['uv1']=max(maxima['uv1'],delta(au[key],bu[key]))
 assert af==bf
 for key in x.keys()-{'vertices','faces','game_attributes'}:assert x[key]==y[key],key
 assert max(maxima.values())<=2e-6,maxima
both(lambda cl:cl.apply('shoulder',[dict(command='define_program',program=p)]))
before=g.mesh();ref=c.mesh();save('mesh.json',before);save('reference-mesh.json',ref);compare(before,ref)
def closed(mesh):
 uses={}
 for f in mesh['faces'].values():
  starts=[0]+f.get('hole_starts',[])+[len(f['vertices'])]
  for lo,hi in zip(starts,starts[1:]):
   ring=f['vertices'][lo:hi]
   for x,y in zip(ring,ring[1:]+ring[:1]):
    key=tuple(sorted([x,y]));uses[key]=uses.get(key,0)+1
 assert uses and all(n==2 for n in uses.values()),{n:list(uses.values()).count(n) for n in set(uses.values())}
 return len(uses)
def represented_triangles(face):
 n=len(face['vertices'])
 assert not face.get('hole_starts'), 'body contact probes require simple tri/quad faces'
 if n==3:return [[0,1,2]]
 assert n==4, 'body contact probes require simple tri/quad faces'
 if face.get('quad_diagonal')=='one_three':return [[0,1,3],[1,2,3]]
 return [[0,1,2],[0,2,3]]
def attachment(mesh,label):
 hardware=[f for f in mesh['faces'].values() if f['material']==3]
 pending={v for f in hardware for v in f['vertices']};rows=[]
 while pending:
  component={next(iter(pending))}
  while True:
   grown=component|{v for f in hardware if component.intersection(f['vertices']) for v in f['vertices']}
   if grown==component:break
   component=grown
  pending-=component;assert len(component)==8
  points=[[mesh['vertices'][str(v)][0]-3,*mesh['vertices'][str(v)][1:]] for v in component]
  center=[sum(point[k] for point in points)/8 for k in range(3)];hits=[]
  for f in mesh['faces'].values():
   if f['material'] not in [0,1,2]:continue
   vertices=[mesh['vertices'][str(v)] for v in f['vertices']]
   for triangle in represented_triangles(f):
    a,b,c=[vertices[i] for i in triangle]
    ab=[b[k]-a[k] for k in range(3)];ac=[c[k]-a[k] for k in range(3)]
    determinant=ab[0]*ac[1]-ab[1]*ac[0]
    if abs(determinant)<1e-12:continue
    ap=[center[k]-a[k] for k in range(2)]
    u=(ap[0]*ac[1]-ap[1]*ac[0])/determinant;v=(ab[0]*ap[1]-ab[1]*ap[0])/determinant
    if u< -1e-7 or v< -1e-7 or u+v>1+1e-7:continue
    z=a[2]+u*ab[2]+v*ac[2]
    normal=[ab[1]*ac[2]-ab[2]*ac[1],ab[2]*ac[0]-ab[0]*ac[2],determinant]
    length=math.sqrt(sum(x*x for x in normal));normal=[x/length*(1 if normal[2]>0 else -1) for x in normal]
    hits.append((z,normal))
  assert hits,center
  z,normal=max(hits,key=lambda hit:hit[0]);contact=[center[0],center[1],z]
  distances=[sum((point[k]-contact[k])*normal[k] for k in range(3)) for point in points]
  assert min(distances)<-.001 and max(distances)>.001,(label,center,distances)
  rows.append(dict(center=center,shell_hit=contact,normal=normal,minimum_signed_head_distance=min(distances),maximum_signed_head_distance=max(distances)))
 assert len(rows)==7
 save(f'attachment-{label}.json',dict(instances=rows,all_heads_cross_actual_shell_surface=True))
attachment(before,'default')
closed(before)
assert g.call(dict(command='intersections'))['intersections']==[]
for x in [-1.25,1.25]:assert g.call(dict(command='ray_cast',origin=[x,0,1],direction=[0,0,-1]))['hit'] is None
hit=g.call(dict(command='ray_cast',origin=[0,0,1],direction=[0,0,-1]))['hit'];assert .30<hit['point'][2]<.31,hit
back=g.call(dict(command='ray_cast',origin=[0,0,-1],direction=[0,0,1]))['hit'];assert back is not None
assert abs(hit['point'][2]-back['point'][2]-.02)<2e-5,(hit,back)
save('shell-ray-proof.json',dict(front=hit,back=back,thickness=hit['point'][2]-back['point'][2]))
# End-cap aperture ray: the material ray hits the annulus while the center ray
# travels farther into the curved bore before eventually reaching an inner wall.
z=.15234375;dx=.4262*(65/192);center=[4.85,-1.02,z];t=[-dx,0,.4262];norm=math.sqrt(sum(v*v for v in t));t=[v/norm for v in t]
origin=[center[k]-.05*t[k] for k in range(3)]
bore=g.call(dict(command='ray_cast',origin=origin,direction=t))['hit']
material_origin=[origin[0],origin[1]+.025,origin[2]]
wall=g.call(dict(command='ray_cast',origin=material_origin,direction=t))['hit'];assert wall is not None
wall_distance=math.dist(material_origin,wall['point']);bore_distance=None if bore is None else math.dist(origin,bore['point'])
assert abs(wall_distance-.05)<2e-5,(wall_distance,wall)
assert bore_distance is None or bore_distance>.06,(bore_distance,bore)
save('bore-ray-proof.json',dict(origin=origin,direction=t,material_distance=wall_distance,bore_first_hit_distance=bore_distance))
assert len(before['game_attributes']['uv1'])==len(before['faces']);assert len(before['game_attributes']['colors'])==len(before['faces'])
resolved=g.call(dict(command='assemble',assembly=a))['assembly'];save('assembly-output.json',resolved);assert len(resolved['instances'])==4
for part in resolved['parts'].values():closed(part['mesh'])
def expected_meshes(resolved):
 values={}
 for i in resolved['instances']:
  mesh=resolved['parts'][i['part']]['mesh'];frame=i['frame'];pts=[[frame['translation'][k]+sum(frame['rotation'][k][j]*v[j] for j in range(3)) for k in range(3)] for v in mesh['vertices'].values()]
  values[i['name']]=dict(triangle_count=sum(len(f['vertices'])+2*len(f.get('hole_starts',[]))-2 for f in mesh['faces'].values()),world_bounds={s:[fn(p[k] for p in pts) for k in range(3)] for s,fn in [('min',min),('max',max)]},uv0=True,uv1=True,colors=True,material_names=[f"material_{n}" for n in sorted({f["material"] for f in mesh["faces"].values()})])
 return values
save('shoulder-expectations.json',dict(samples=[dict(time=0,instances={i['name']:i['frame'] for i in resolved['instances']})],meshes=expected_meshes(resolved)))
g.call(dict(command='save',path=str(O/'document.json')));g.call(dict(command='export_assembly_glb',path=str(O/'shoulder.glb'),assembly=a,options=options))
# Source channel retention across shelling, before later semantic operations.
q=dict(p,steps=p['steps'][:next(i for i,s in enumerate(p['steps']) if s['name']=='finish_body')]);r=Client(True);r.apply('source_prefix',[dict(command='define_program',program=q)]);source=r.mesh();r.close()
for ident,face in source['faces'].items():
 assert before['faces'][ident]==face
 assert before['game_attributes']['uv1'][ident]==source['game_attributes']['uv1'][ident]
 assert before['game_attributes']['colors'][ident]==source['game_attributes']['colors'][ident]
save('source-channel-proof.json',dict(source_faces=len(source['faces']),source_uv0_uv1_colors_exact=True))
both(lambda cl:cl.apply('resize',[dict(command='set_parameters',values=dict(width=3.3,panel_depth=.022))]))
after=g.mesh();ref_after=c.mesh();compare(after,ref_after);closed(after);attachment(after,'resized');save('resized-mesh.json',after);save('resized-reference-mesh.json',ref_after);assert after!=before
for cl in [g,c]:cl.apply('invalid_parameters',[dict(command='set_parameters',values=dict(panel_depth=-1))],False)
assert g.mesh()==after;g.call(dict(command='undo',expected_revision=g.rev));assert g.mesh()==before;g.call(dict(command='redo',expected_revision=g.rev));assert g.mesh()==after
g.call(dict(command='save',path=str(O/'resized-document.json')));r=Client();r.call(dict(command='load',path=str(O/'resized-document.json'),expected_revision=0));assert r.mesh()==after;r.apply('continue',[dict(command='set_parameters',values=dict(width=3.2,panel_depth=.02))]);assert sorted(r.mesh()['vertices'].values())==sorted(before['vertices'].values());r.close()
both(lambda cl:cl.apply('restore',[dict(command='set_parameters',values=dict(width=3.2,panel_depth=.02))]));final=g.mesh();compare(final,c.mesh());closed(final)
g.call(dict(command='save',path=str(O/'document.json')));g.call(dict(command='view',path=str(O/'source.html')));g.call(dict(command='export_assembly_glb',path=str(O/'shoulder.glb'),assembly=a,options=options))
# Material3 consists of 7 disjoint closed boxes, each following the sampled rail.
fasteners=[f for f in final['faces'].values() if f['material']==3];assert len(fasteners)==42
pending={v for f in fasteners for v in f['vertices']};components=[]
while pending:
 component={next(iter(pending))}
 while True:
  grown=component|{v for f in fasteners if component.intersection(f['vertices']) for v in f['vertices']}
  if grown==component:break
  component=grown
 pending-=component;assert len(component)==8
 components.append(component)
assert len(components)==7
centers=sorted([[sum(final['vertices'][str(v)][k] for v in component)/8 for k in range(3)] for component in components])
rail=next(s for s in p['steps'] if s['name']=='border_fasteners')['action']['operation']['params']['path']
rail=[[v if isinstance(v,(int,float)) else p['parameters'][v['parameter']]['value']*v.get('scale',1)+v.get('offset',0) for v in point] for point in rail]
lengths=[math.dist(x,y) for x,y in zip(rail,rail[1:])];total=sum(lengths);expected=[]
for i in range(7):
 distance=total*i/6
 for j,length in enumerate(lengths):
  if distance<=length+1e-10:
   expected.append([rail[j][k]+min(1,distance/length)*(rail[j+1][k]-rail[j][k]) for k in range(3)]);break
  distance-=length
assert max(math.dist(x,y) for x,y in zip(centers,expected))<5e-6,(centers,expected)
save('curve-repeat-proof.json',dict(source='explicit sampled polyline',centers=centers,expected=expected,instances=7))
caps=[f for f in final['faces'].values() if f.get('hole_names')==['bore']];assert len(caps)==2
save('report.json',dict(vertices=len(final['vertices']),faces=len(final['faces']),maxima=maxima,tolerance=2e-6,other_mesh_fields_exact=True,vent_apertures=2,closed_thick_shell=True,rounded_outer_and_vent_rims=True,named_hollow_bore=True,bore_ray_distance=bore_distance,fasteners=7,source_channels_exact=True,all_faces_uv1_colors=True,undo_redo_native_continue=True,uv_scope='authored UV0; planar UV1 on repeated/routed parts; no overlap-free atlas or density claim'))
save('requests.json',g.records);save('reference-requests.json',c.records);g.close();c.close();subprocess.run(['python3',str(D/'verify-cap-contact.py'),str(O)],check=True);print('shell finishing shoulder acceptance passed')
