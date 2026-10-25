"""Independent directional-shell geometry audit from exported complete meshes."""
import hashlib,json,math,struct,sys
from pathlib import Path
sys.path.insert(0,str(Path.cwd()/'scripts'))
from profile_transition_metrics import triangles
run,out=map(Path,sys.argv[1:]);assert not out.exists()
f32=lambda x:struct.unpack('f',struct.pack('f',x))[0]
rows={}
for mode in [m for m in ['reference','gpu'] if (run/m/'shell/model.mesh.json').exists()]:
 cage_path=run/mode/'transitioned/model.mesh.json';shell_path=run/mode/'shell/model.mesh.json'
 cage=json.loads(cage_path.read_text());shell=json.loads(shell_path.read_text())
 area=math.fsum(((b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0]))/2 for a,b,c in triangles(cage))
 volume=math.fsum((a[0]*(b[1]*c[2]-b[2]*c[1])+a[1]*(b[2]*c[0]-b[0]*c[2])+a[2]*(b[0]*c[1]-b[1]*c[0]))/6 for a,b,c in triangles(shell))
 thickness=.0625
 expected={(p[0],p[1],f32(p[2]+sign*thickness/2)) for p in cage['vertices'].values() for sign in [-1,1]}
 actual={tuple(p) for p in shell['vertices'].values()}
 assert expected==actual and len(shell['vertices'])==2*len(cage['vertices'])
 baseline_path=run/mode/'finished/model.mesh.json'
 baseline=json.loads(baseline_path.read_text())
 original_area=math.fsum(((b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0]))/2 for a,b,c in triangles(baseline))
 assert abs(area-original_area)<2e-4 and abs(volume-area*thickness)<2e-4
 assert len(cage['faces'])==1023 and len(shell['faces'])==2134
 rows[mode]=dict(cage_vertices=len(cage['vertices']),cage_quads=len(cage['faces']),shell_vertices=len(shell['vertices']),shell_quads=len(shell['faces']),all_directional_offsets_exact=True,original_finished_xy_area=original_area,projected_xy_area=area,original_thickness=thickness,expected_volume=area*thickness,signed_volume=volume,volume_error=abs(volume-area*thickness),unchanged_volume_tolerance=2e-4,input_sha256={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in [baseline_path,cage_path,shell_path]})
assert rows
out.write_text(json.dumps(dict(status='passed',executor='Independent Python arithmetic over exported represented meshes',reports=rows),indent=2)+'\n');print(out)
