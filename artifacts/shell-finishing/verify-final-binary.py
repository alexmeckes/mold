#!/usr/bin/env python3
"""Anchor final CLI geometry, attributes and deterministic GLB to prior acceptance."""
import argparse,hashlib,json,subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
D=Path(__file__).resolve().parent;R=D.parents[1]
p=argparse.ArgumentParser();p.add_argument('--binary',type=Path,default=R/'target/release/mesh-cli');p.add_argument('--baseline',type=Path,default=D/'verified/attempt02');p.add_argument('--out',type=Path,default=D/'verified/final-binary-identity');args=p.parse_args()
O=args.out.resolve();assert not O.exists() or not any(O.iterdir()),'Fresh output directory required';O.mkdir(parents=True,exist_ok=True)
def sha(path):return hashlib.sha256(path.read_bytes()).hexdigest()
def save(name,value):(O/name).write_text(json.dumps(value,indent=2)+'\n')
program=json.loads((D/'shoulder-program.json').read_text());assembly=json.loads((D/'assembly.json').read_text());options=json.loads((D/'export-options.json').read_text())
initial_binary_hash=sha(args.binary)
save('run-inputs.json',dict(binary=str(args.binary),binary_sha256=initial_binary_hash,program_sha256=sha(D/'shoulder-program.json'),assembly_sha256=sha(D/'assembly.json'),export_options_sha256=sha(D/'export-options.json'),baseline_gpu_sha256=sha(args.baseline/'mesh.json'),baseline_reference_sha256=sha(args.baseline/'reference-mesh.json'),baseline_glb_sha256=sha(args.baseline/'shoulder.glb')))
def run(reference):
 label='reference' if reference else 'gpu';records=[];cli=subprocess.Popen([str(args.binary),'run']+(['--reference'] if reference else []),stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
 def call(request):
  cli.stdin.write(json.dumps(request)+'\n');cli.stdin.flush();line=cli.stdout.readline();assert line,'CLI exited';response=json.loads(line);records.append(dict(request=request,ok=response['ok'],error=response.get('error')));save(f'{label}-requests.json',records);assert response['ok'],response;return response['result']
 try:
  if not reference:save('capabilities.json',call(dict(command='capabilities')))
  call(dict(command='apply',request_id='final_binary_identity',expected_revision=0,commands=[dict(command='define_program',program=program)]))
  mesh=call(dict(command='get_mesh'))['mesh'];baseline=json.loads((args.baseline/('reference-mesh.json' if reference else 'mesh.json')).read_text())
  if mesh!=baseline:save(f'{label}-actual-mesh.json',mesh);raise AssertionError(f'{label} mesh differs from baseline')
  result=dict(mesh_exact=True,vertices=len(mesh['vertices']),faces=len(mesh['faces']),all_positions_uv0_uv1_colors_materials_topology_ids_edges_exact=True)
  save(f'{label}-geometry-report.json',result)
  if not reference:
   glb=O/'shoulder.glb';call(dict(command='export_assembly_glb',path=str(glb),assembly=assembly,options=options));assert glb.read_bytes()==(args.baseline/'shoulder.glb').read_bytes(),'GLB differs bytewise';result['glb_byte_identical']=True;result['glb_sha256']=sha(glb)
  return label,result
 finally:
  cli.stdin.close();assert cli.wait(timeout=30)==0
with ThreadPoolExecutor(max_workers=2) as pool:results=dict(pool.map(run,[False,True]))
assert sha(args.binary)==initial_binary_hash,'Binary changed during identity verification'
save('report.json',dict(binary_sha256=initial_binary_hash,program_sha256=sha(D/'shoulder-program.json'),gpu=results['gpu'],reference=results['reference'],scope='fresh final CLI default replay exact mesh equality to corresponding accepted backend, GPU deterministic assembled GLB bytes'))
print('final binary identity passed')
