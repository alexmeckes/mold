#!/usr/bin/env python3
"""Re-execute the accepted program with the final source build after lint-only edits."""
import argparse,hashlib,json,subprocess
from collections import Counter
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('directory',type=Path);a=p.parse_args();D=a.directory.resolve();R=Path(__file__).resolve().parents[2];binary=R/'target/release/mesh-cli';O=D/'current-build';assert not O.exists();O.mkdir()
proc=subprocess.Popen([str(binary),'run'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True);records=[];revision=0

def call(request):
 global revision
 proc.stdin.write(json.dumps(request)+'\n');proc.stdin.flush();v=json.loads(proc.stdout.readline());records.append(dict(request=request,ok=v['ok'],error=v.get('error')));assert v['ok'],v
 result=v['result'];revision=result.get('current_revision',result.get('revision',revision));return result

def apply(name,values):return call(dict(command='apply',request_id=name,expected_revision=revision,commands=[dict(command='set_parameters',values=values)]))
call(dict(command='load',path=str(D/'document.json'),expected_revision=0))
apply('rebuilt_resize',dict(length=5.4,depth=.5,rim_width=.08,clearance=.05))
resized=call(dict(command='get_mesh'))['mesh'];assert resized==json.loads((D/'resized-mesh.json').read_text())
apply('rebuilt_default',dict(length=5.,depth=.45,rim_width=.07,clearance=.04))
def geometry(mesh):
 faces=[];edges=[]
 for ident,face in mesh['faces'].items():
  f=dict(face);f['vertices']=[mesh['vertices'][str(v)] for v in f['vertices']]
  faces.append(json.dumps([f,mesh['game_attributes']['uv1'][ident],mesh['game_attributes']['colors'][ident]],sort_keys=True))
 for edge in mesh['edges'].values():
  e=dict(edge);e['vertices']=sorted(mesh['vertices'][str(v)] for v in e['vertices']);edges.append(json.dumps(e,sort_keys=True))
 return Counter(faces),Counter(edges)
assert geometry(call(dict(command='get_mesh'))['mesh'])==geometry(json.loads((D/'mesh.json').read_text()))
call(dict(command='export_assembly_glb',path=str(O/'receiver.glb'),assembly=json.loads((D.parents[1]/'assembly.json').read_text()),options=json.loads((D.parents[1]/'export-options.json').read_text())))
assert (O/'receiver.glb').read_bytes()==(D/'receiver.glb').read_bytes()
report=dict(status='pass',binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),resized_mesh_exact=True,regenerated_default_geometry_channels_edge_policies_exact_ignoring_fresh_ids=True,export_byte_identical=True,glb_sha256=hashlib.sha256((O/'receiver.glb').read_bytes()).hexdigest(),reason='Final build includes equivalent opening-rim iterator/if spellings for strict Clippy; actual geometry and channels re-executed and matched.')
(O/'report.json').write_text(json.dumps(report,indent=2)+'\n');(O/'requests.json').write_text(json.dumps(records,indent=2)+'\n');proc.stdin.close();assert proc.wait(timeout=30)==0;print(json.dumps(report,indent=2))
