#!/usr/bin/env python3
"""Build a geometry-first helmet preview before expensive atlas acceptance."""
import argparse,json,subprocess
from pathlib import Path
parser=argparse.ArgumentParser();parser.add_argument('--full',action='store_true');args=parser.parse_args()
D=Path(__file__).resolve().parent;R=D.parents[1];O=D/('verified/helmet' if args.full else 'verified/preview');O.mkdir(parents=True,exist_ok=True)
p=json.loads((D/'helmet-program.json').read_text());p['steps']=[s for s in p['steps'] if args.full or not s['name'].startswith('uv_')]
client=subprocess.Popen([str(R/'target/release/mesh-cli'),'run'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
def call(r):
 client.stdin.write(json.dumps(r)+'\n');client.stdin.flush();v=json.loads(client.stdout.readline());
 if not v['ok']:
  (O/'failure.json').write_text(json.dumps(v,indent=2));raise RuntimeError({k:v.get(k) for k in ['error','diagnostic']})
 return v['result']
a=call(dict(command='apply',request_id='helmet',expected_revision=0,commands=[dict(command='define_program',program=p)]));mesh=call(dict(command='get_mesh'))['mesh'];(O/'mesh.json').write_text(json.dumps(mesh))
call(dict(command='save',path=str(O/'document.json')));call(dict(command='view',path=str(O/'source.html')))
assembly=json.loads((D/'assembly.json').read_text());rig=json.loads((D/'rig.json').read_text());colors=[[.32,.38,.43,1],[.1,.6,.75,.4],[.95,.35,.06,1],[.18,.22,.26,1],[.06,.1,.12,1]]
options=dict(pivot=[0,0,0],materials={str(i):dict(base_color=c,metallic=.45 if i!=1 else .05,roughness=.32 if i!=1 else .12,double_sided=i in[1,2],alpha_mode='BLEND' if i==1 else 'OPAQUE') for i,c in enumerate(colors)})
for name,value in [('helmet.glb',0),('helmet-open.glb',1.2)]:call(dict(command='export_articulated_glb',path=str(O/name),assembly=assembly,rig=rig,values={'visor_hinge':value},options=options))
if args.full:
 for m in range(5):
  for channel in [0,1]:
   d=call(dict(command='uv_diagnostics',selection=f'part_{m}.faces',channel=channel,texture_size=[2048,2048]))['diagnostics'];(O/f'uv-{m}-{channel}.json').write_text(json.dumps(d,indent=2))
client.stdin.close();assert client.wait(timeout=30)==0;print(json.dumps(dict(mesh_vertices=len(mesh['vertices']),mesh_faces=len(mesh['faces']),directory=str(O))))
