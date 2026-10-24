from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
import gzip,hashlib,json,sys
root=Path.cwd();sys.path.insert(0,str(root/'scripts'))
from check import Client,save
out=root/'artifacts/local/modeling-composition-final-binary';out.mkdir(exist_ok=False)
binary=root/'target/release/mesh-cli';digest=hashlib.sha256(binary.read_bytes()).hexdigest()
example=root/'docs/examples/modeling-composition.jsonl';program=example.read_bytes()
expected=json.loads(gzip.decompress((root/'artifacts/modeling-composition/workflow/gpu/subdivision/mesh.json.gz').read_bytes()))
expected_glb=(root/'artifacts/modeling-composition/workflow/gpu/subdivision/model.glb').read_bytes()
def run(mode):
 folder=out/mode;folder.mkdir();c=Client(binary,folder,mode=='reference',response_timeout=600)
 try:
  cap=c.call({'command':'capabilities'});assert(cap['backend']=='explicit-reference')==(mode=='reference')
  if mode=='gpu':assert cap['adapter']
  for line in program.decode().splitlines():
   request=json.loads(line);result=c.call(request)
   if request.get('operation')=='quad_profile_network_blended':
    assert {'junctions','turns','end_grid_controls'}<=set(result['contract']['vertex_roles'])
  mesh=c.call({'command':'get_mesh'})['mesh'];assert mesh==expected
  c.call({'command':'export_glb','path':str(folder/'model.glb')});assert(folder/'model.glb').read_bytes()==expected_glb
  return {'backend':cap['backend'],'adapter':cap['adapter'],'full_mesh_exact':True,'glb_bytes_exact':True,'roles_discovered':True}
 finally:c.close()
with ThreadPoolExecutor(max_workers=2) as pool:reports=dict(zip(['reference','gpu'],pool.map(run,['reference','gpu'])))
assert hashlib.sha256(binary.read_bytes()).hexdigest()==digest
assert example.read_bytes()==program
save(out/'summary.json',{'status':'passed','binary_sha256':digest,'program_sha256':hashlib.sha256(program).hexdigest(),'reports':reports,'comparison':'Final metadata-refresh binary against retained full workflow baseline; geometry and attributes unchanged'})
print(out)
