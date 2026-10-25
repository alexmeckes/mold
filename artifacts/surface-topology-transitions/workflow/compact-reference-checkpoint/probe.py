import json,sys
from pathlib import Path
sys.path.insert(0,str(Path('scripts').resolve()))
from check import ROOT,Client,save
from verify_authored_path_finishing import capabilities
out=ROOT/'artifacts/local/surface-topology-compact-checkpoint-2'
prior=ROOT/'artifacts/local/surface-topology-compact-checkpoint-1'
old=ROOT/'artifacts/local/surface-topology-final-workflow-2/reference'
client=Client(ROOT/'artifacts/local/surface-topology-final-cli-2/mesh-cli',out,True,response_timeout=600)
try:
 executor=capabilities(client,True)
 client.call(dict(command='load',path=str(prior/'baseline.native.json'),expected_revision=0))
 baseline=client.call(dict(command='get_mesh'))['mesh']
 assert baseline==json.load((old/'transitioned/model.mesh.json').open())
 client.call(dict(command='save',path=str(out/'baseline.native.json')))
 request=dict(command='apply',request_id='edit-transition-spacing',expected_revision=1,commands=[dict(command='set_parameters',values=dict(shoulder_inner_fraction=.3125,shoulder_outer_fraction=.6875))])
 prepared=client.call(dict(request,command='prepare'))
 assert client.call(dict(command='get_mesh'))['mesh']==baseline
 client.call(dict(command='discard',token=prepared['token']))
 client.call(request)
 assert client.call(request)['receipt']['replayed']
 changed=client.call(dict(command='get_mesh'))['mesh']
 assert changed==json.load((old/'recovery/changed-authoring.mesh.json').open()),'literal compact changed cage differs'
 save(out/'changed.mesh.json',changed)
 client.call(dict(command='save',path=str(out/'changed.native.json')))
 report=dict(status='passed',executor=executor,baseline_exact=True,changed_exact=True,prepare_discard=True,replay=True,native_bytes={name:(out/name).stat().st_size for name in ['baseline.native.json','changed.native.json']},unchanged_native_cap=67108864)
 save(out/'report.json',report)
 print(json.dumps(report),flush=True)
finally:client.close()
