import gzip,json,sys
from pathlib import Path
sys.path.insert(0,'scripts')
from check import Client
folder=Path(__file__).resolve().parent
native=folder/'source.native.json'
native.write_bytes(gzip.open('artifacts/authored-path-finishing/workflow/reference/cage/authoring.native.json.gz','rb').read())
client=Client(Path('artifacts/local/surface-topology-final-cli-1/mesh-cli').resolve(),folder,True,response_timeout=600)
try:
 client.call(dict(command='load',path=str(native),expected_revision=0))
 revision=client.call(dict(command='inspect'))['revision']
 client.call(dict(command='apply',request_id='bake',expected_revision=revision,commands=[dict(command='bake_program')]))
 revision=client.call(dict(command='inspect'))['revision']
 chosen=json.load(open('artifacts/local/surface-topology-tangent-search-1/chosen-extent-half.json'))
 faces=list(map(int,chosen['candidate']['faces']))
 params=chosen['params']
 reference=json.load(gzip.open('artifacts/authored-path-finishing/workflow/reference/base/model.mesh.json.gz','rt'))
 params['base']['reference']=dict(mesh=reference,faces=list(map(int,reference['faces'])),max_distance=.25)
 response=client.call(dict(command='prepare',request_id='phase24',expected_revision=revision,commands=[dict(command='operation',operation=dict(kind='tangent_junction_patch',parameters=dict(faces=faces,params=params)),output_prefix='pole')]))

 print('prepare_pass',response['base_revision'],flush=True)
 client.call(dict(command='commit',token=response['token']))
 result=client.call(dict(command='get_mesh'))['mesh']
 (folder/'result.mesh.json').write_text(json.dumps(result))
 print('published',len(result['faces']),'faces',flush=True)
except AssertionError:
 print(client.records[-1]['response'].get('error','failed'),flush=True)
 raise SystemExit(1)
finally:client.close()
