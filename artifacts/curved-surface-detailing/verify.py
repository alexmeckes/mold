#!/usr/bin/env python3
"""GPU/reference acceptance for an attributed curved shoulder shell and routing."""
import argparse,hashlib,json,math,subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
D=Path(__file__).resolve().parent;R=D.parents[1]
parser=argparse.ArgumentParser();parser.add_argument('--binary',type=Path,default=R/'target/release/mesh-cli');parser.add_argument('--geometry-only',action='store_true');parser.add_argument('--measure-cut',action='store_true');parser.add_argument('--out',type=Path,default=D/'verified/shoulder');args=parser.parse_args()
O=args.out.resolve()
if O.exists() and any(O.iterdir()):raise SystemExit('Choose a fresh evidence output directory; preserve previous attempts')
O.mkdir(parents=True,exist_ok=True)
def save(n,v):(O/n).write_text(json.dumps(v,indent=2)+'\n')
save('run-inputs.json',dict(inputs={str(path):hashlib.sha256(path.read_bytes()).hexdigest() for path in [args.binary,D/'shoulder-program.json',D/'assembly.json',D/'export-options.json']},source_open_shell=True))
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
if args.measure_cut:p['steps']=p['steps'][:next(i for i,s in enumerate(p['steps']) if s['name']=='recess_panel')]
if args.geometry_only:p['steps']=[s for s in p['steps'] if not s['name'].startswith(('atlas_','route_uv_'))]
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
both(lambda cl:cl.apply('shoulder',[dict(command='define_program',program=p)]));before=g.mesh();ref=c.mesh();save('mesh.json',before);save('reference-mesh.json',ref);compare(before,ref)
if args.measure_cut:
 patch=g.call(dict(command='extract_region',selection='panel_loop.inside',cap='open'))['mesh'];lengths=[math.sqrt(sum((patch['vertices'][str(e['vertices'][0])][k]-patch['vertices'][str(e['vertices'][1])][k])**2 for k in range(3))) for e in patch['edges'].values()];save('cut-budget.json',dict(shortest_edge=min(lengths),maximum_travel=min(lengths)*.2,faces=len(patch['faces']),vertices=len(patch['vertices'])));save('requests.json',g.records);save('reference-requests.json',c.records);g.close();c.close();print('cut budget measured');raise SystemExit(0)
g.call(dict(command='save',path=str(O/'document.json')));assert g.call(dict(command='intersections'))['intersections']==[]
for x in [-1.25,1.25]:assert g.call(dict(command='ray_cast',origin=[x,0,1],direction=[0,0,-1]))['hit'] is None
hit=g.call(dict(command='ray_cast',origin=[0,0,1],direction=[0,0,-1]))['hit'];assert .30<hit['point'][2]<.31,hit
resolved=g.call(dict(command='assemble',assembly=a))['assembly'];save('assembly-output.json',resolved);assert len(resolved['instances'])==4
for name,value in [('shoulder.glb',resolved)]:g.call(dict(command='export_assembly_glb',path=str(O/name),assembly=a,options=options))
def expected_meshes(resolved):
 values={}
 for i in resolved['instances']:
  mesh=resolved['parts'][i['part']]['mesh'];frame=i['frame'];pts=[[frame['translation'][k]+sum(frame['rotation'][k][j]*v[j] for j in range(3)) for k in range(3)] for v in mesh['vertices'].values()]
  values[i['name']]=dict(triangle_count=sum(len(f['vertices'])-2 for f in mesh['faces'].values()),world_bounds={s:[fn(p[k] for p in pts) for k in range(3)] for s,fn in [('min',min),('max',max)]},uv0=True,uv1=not args.geometry_only,colors=True)
 return values
save('shoulder-expectations.json',dict(samples=[dict(time=0,instances={i['name']:i['frame'] for i in resolved['instances']})],meshes=expected_meshes(resolved)))
if args.geometry_only:
 save('geometry-report.json',dict(vertices=len(before['vertices']),faces=len(before['faces']),maxima=maxima));g.close();c.close();print('geometry acceptance passed');raise SystemExit(0)
assert len(before['game_attributes']['uv1'])==len(before['faces']);assert len(before['game_attributes']['colors'])==len(before['faces'])
def audit_uv():
 rows=[]
 for material in range(6):
  for channel in [0,1]:
   d=g.call(dict(command='uv_diagnostics',selection=f'part_{material}.faces',channel=channel,texture_size=[2048,2048]))['diagnostics']
   assert not d['overlaps'];assert all(t['signed_uv_area']>0 and math.isfinite(t['stretch_max']) for t in d['triangles']);save(f'uv-{material}-{channel}.json',d)
   densities=[]
   for chart in range(len(d['charts'])):
    ts=[t for t in d['triangles'] if t['chart']==chart];densities.append(math.sqrt(sum(t['signed_uv_area'] for t in ts)*2048**2/sum(t['world_area'] for t in ts)))
   aggregate=math.sqrt(sum(t['signed_uv_area'] for t in d['triangles'])*2048**2/sum(t['world_area'] for t in d['triangles']));assert abs(aggregate/128-1)<1e-5;rows.append(dict(material=material,channel=channel,charts=len(densities),aggregate_density=aggregate,chart_density_min=min(densities),chart_density_max=max(densities),triangle_density_min=d['density_min'],triangle_density_max=d['density_max']))
 return rows
audit_uv()
trace=g.call(dict(command='project_surface_path',selection='recess_panel.cap',path=[[-.4,-.25,1],[.4,-.25,1],[.4,.25,1],[-.4,.25,1]],closed=True,direction=[0,0,-1],max_distance=2))['path'];assert trace['closed'] and len(trace['pieces'])>=4;save('panel-path.json',trace)
# Smooth feature normals cross the exact center edge; facet ambiguity is explicit.
request=dict(command='inspect_projection',selection='body_part.faces',points=[[0,1.02,1]],projection=dict(kind='directional',direction=[0,0,-1]),max_distance=2,normal_policy='interpolated_smooth',ambiguity='reject')
d=g.call(request)['projection'];assert d['samples'][0]['feature_candidates']>=2 and not d['samples'][0]['ambiguous'];save('smooth-projection.json',d);bad=g.call(dict(request,normal_policy='hit_triangle'),False);assert 'ambig' in bad.get('error','').lower();save('facet-ambiguity.json',bad);assert g.mesh()==before
both(lambda cl:cl.apply('resize',[dict(command='set_parameters',values=dict(width=3.3,panel_depth=.022))]));after=g.mesh();ref_after=c.mesh();save('resized-mesh.json',after);save('resized-reference-mesh.json',ref_after);compare(after,ref_after);assert after!=before
for cl in [g,c]:cl.apply('invalid_parameters',[dict(command='set_parameters',values=dict(panel_depth=-1))],False)
assert g.mesh()==after;g.call(dict(command='undo',expected_revision=g.rev));assert g.mesh()==before;g.call(dict(command='redo',expected_revision=g.rev));assert g.mesh()==after
g.call(dict(command='save',path=str(O/'resized-document.json')));r=Client();r.call(dict(command='load',path=str(O/'resized-document.json'),expected_revision=0));assert r.mesh()==after;r.apply('continue',[dict(command='set_parameters',values=dict(width=3.2,panel_depth=.02))]);assert sorted(r.mesh()['vertices'].values())==sorted(before['vertices'].values());r.close()
both(lambda cl:cl.apply('restore',[dict(command='set_parameters',values=dict(width=3.2,panel_depth=.02))]));final=g.mesh();reference=c.mesh();compare(final,reference);save('mesh.json',final);save('reference-mesh.json',reference);g.call(dict(command='save',path=str(O/'document.json')));g.call(dict(command='view',path=str(O/'source.html')));g.call(dict(command='export_assembly_glb',path=str(O/'shoulder.glb'),assembly=a,options=options))
density_reports=audit_uv();save('uv-density-summary.json',dict(target=128,texture_size=[2048,2048],materials=density_reports))
save('assembly-output.json',g.call(dict(command='assemble',assembly=a))['assembly'])
# A separate prefix proves actual barycentric channel retention before inset/packing.
q=dict(p,steps=p['steps'][:next(i for i,s in enumerate(p['steps']) if s['name']=='recess_panel')]);r=Client();r.apply('attribute_prefix',[dict(command='define_program',program=q)]);m=r.mesh()
seen_colors=set();palette=[[.6,.66,.75,1],[.8,.84,.9,1]]
for ident,f in m['faces'].items():
 for color in m['game_attributes']['colors'][ident]:
  distances=[max(abs(v-w) for v,w in zip(color,expected)) for expected in palette];assert min(distances)<1e-6;seen_colors.add(distances.index(min(distances)))
 assert m['game_attributes']['colors'][ident]
 for v,uv in zip(f['vertices'],m['game_attributes']['uv1'][ident]):assert abs(uv[0]-(m['vertices'][str(v)][0]+2))<2e-6 and abs(uv[1]-(m['vertices'][str(v)][1]+1.2))<2e-6
assert seen_colors=={0,1}
save('cut-channel-proof.json',dict(distinct_source_paints=2,faces=len(m['faces']),uv1_affine_barycentric=True,colors_present_before_after=True));save('cut-channel-requests.json',r.records);r.close()
shading=g.call(dict(command='shading_frames'));assert all(abs(sum(x*x for x in n)-1)<2e-5 for tri in shading['normals'] for n in tri);assert all(all(math.isfinite(x) for x in t) and abs(sum(x*x for x in t[:3])-1)<2e-5 and t[3] in [-1,1] for tri in shading['tangents'] for t in tri)
save('report.json',dict(binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),program_sha256=hashlib.sha256((D/'shoulder-program.json').read_bytes()).hexdigest(),vertices=len(final['vertices']),faces=len(final['faces']),assembly_triangles=sum(v['triangle_count'] for v in expected_meshes(resolved).values()),maxima=maxima,tolerance=2e-6,other_mesh_fields_exact=True,vent_apertures=2,connected_recess=True,smooth_center_feature=True,source_open_shell=True,undo_redo_native_continue=True,precut_channels_preserved=True));save('requests.json',g.records);save('reference-requests.json',c.records);g.close();c.close();print('shoulder acceptance passed')
