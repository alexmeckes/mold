import sys,json,copy,hashlib
from pathlib import Path
sys.path.insert(0,'scripts')
from check import Client,save
from verify_quad_profile_graph import prefix
from verify_authored_path_finishing import build,capabilities,export_mesh,inspect_stage
from verify_connected_bevels import canonical_mesh
root=Path.cwd();out=root/'artifacts/local/full-profile-full-program-native-probe-1';out.mkdir();binary=root/'artifacts/local/full-profile-final-cli-1/mesh-cli';p=json.load(open(root/'artifacts/local/full-profile-selection-probe/complete-program.json'));p=prefix(p,'profile_row_2');save(out/'program.json',p)
c=Client(binary,out,True,response_timeout=600)
try:
 capabilities(c,True)
 cage=build(c,p,'profile_row_2');save(out/'cage.mesh.json',cage)
 expected=json.load(open(root/'artifacts/local/full-profile-prefair-core-rows-probe-1/cage.mesh.json'));assert canonical_mesh(cage)==canonical_mesh(expected)
 print('completeprogramcageexact',flush=True)
 save(out/'cage-report.json',inspect_stage(c,cage,False));export_mesh(c,out,'cage',cage)
 c.call(dict(command='save',path=str(out/'baseline.native.json')));print('baselinenativebytes', (out/'baseline.native.json').stat().st_size,flush=True)
 value=p['parameters']['junction_guide_z']['value']+1/1048576
 c.call(dict(command='apply',request_id='edit-guide-z',expected_revision=c.call(dict(command='inspect'))['revision'],commands=[dict(command='set_parameters',values=dict(junction_guide_z=value))]))
 changed=c.call(dict(command='get_mesh'))['mesh'];assert canonical_mesh(changed)!=canonical_mesh(cage);save(out/'changed.mesh.json',changed)
 c.call(dict(command='save',path=str(out/'edited.native.json')));print('editednativebytes', (out/'edited.native.json').stat().st_size,flush=True)
 save(out/'summary.json',dict(status='passed',full_original_construction_preserved=True,source_exact=True,binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),native_bytes={n:(out/n).stat().st_size for n in ('baseline.native.json','edited.native.json')},guide_coordinate_edit=dict(before=p['parameters']['junction_guide_z']['value'],after=value)))
finally:c.close()
