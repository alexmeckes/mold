import copy,gzip,hashlib,json,sys
from pathlib import Path
sys.path.insert(0,str(Path('scripts').resolve()))
from check import ROOT,Client,save
from verify_authored_path_finishing import build,capabilities
from verify_quad_profile_graph import prefix
from surface_topology_transition_oracles import bounded_source_references
out=ROOT/'artifacts/local/surface-topology-compact-checkpoint-1'
old=ROOT/'artifacts/local/surface-topology-final-workflow-2'
binary=ROOT/'artifacts/local/surface-topology-final-cli-2/mesh-cli'
program=json.load((old/'enriched-full-recipe.json').open())
with gzip.open(ROOT/'artifacts/authored-path-finishing/workflow/reference/base/model.mesh.json.gz','rt') as f:source=json.load(f)
refs=bounded_source_references(source)
for step in program['steps']:
 op=step.get('action',{}).get('operation',{})
 if op.get('kind') in refs:
  (op['params']['base'] if op['kind']=='tangent_junction_patch' else op['params'])['reference']=copy.deepcopy(refs[op['kind']])
program=prefix(program,'junction_shoulder_patch')
save(out/'compact-program.json',program)
save(out/'reference-subsets.json',{k:dict(faces=len(v['mesh']['faces']),vertices=len(v['mesh']['vertices']),edges=len(v['mesh']['edges']),face_ids=v['faces']) for k,v in refs.items()})
client=Client(binary,out,True,response_timeout=600)
try:
 executor=capabilities(client,True)
 baseline=build(client,program,'junction_shoulder_patch')
 assert baseline==json.load((old/'reference/transitioned/model.mesh.json').open()),'compact baseline differs'
 save(out/'baseline.mesh.json',baseline)
 client.call(dict(command='save',path=str(out/'baseline.native.json')))
 print('compact baseline exact and revision 1 saved',flush=True)
 client.call(dict(command='apply',request_id='compact-changed',expected_revision=1,commands=[dict(command='set_parameters',values=dict(shoulder_inner_fraction=.3125,shoulder_outer_fraction=.6875))]))
 changed=client.call(dict(command='get_mesh'))['mesh']
 assert changed==json.load((old/'reference/recovery/changed-authoring.mesh.json').open()),'compact changed cage differs'
 save(out/'changed.mesh.json',changed)
 client.call(dict(command='save',path=str(out/'changed.native.json')))
 report=dict(status='passed',executor=executor,baseline_exact=True,changed_exact=True,native_bytes={name:(out/name).stat().st_size for name in ['baseline.native.json','changed.native.json']},unchanged_native_cap=67108864,source_reference_sha256=hashlib.sha256((ROOT/'artifacts/authored-path-finishing/workflow/reference/base/model.mesh.json.gz').read_bytes()).hexdigest())
 save(out/'report.json',report)
 print(json.dumps(report),flush=True)
finally:client.close()
