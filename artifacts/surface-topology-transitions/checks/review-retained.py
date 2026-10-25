"""Read retained bytes back from disk and independently verify paired evidence."""
import gzip,hashlib,json,sys
from pathlib import Path
root,out=map(Path,sys.argv[1:]);assert not out.exists()
def sha(b):return hashlib.sha256(b).hexdigest()
def read(relative):
 p=root/relative
 if not p.exists():p=Path(str(p)+'.gz')
 data=p.read_bytes();return json.loads(gzip.decompress(data) if p.suffix=='.gz' else data)
files=read('files.json')['files']
for row in files:
 data=(root/row['retained_path']).read_bytes()
 assert len(data)==row['retained_bytes'] and sha(data)==row['retained_sha256']
 original=gzip.decompress(data) if row['lossless_gzip'] else data
 assert len(original)==row['original_bytes'] and sha(original)==row['original_sha256']
summary=read('summary.json');comparison=read('comparison.json')
assert summary['status']=='structural_acceptance_passed' and summary['exact_complete_mesh_and_glb_agreement']
pairs=[]
for pair in comparison['pairs']:
 if pair['kind']=='complete_mesh': assert read('reference/'+pair['path'])==read('gpu/'+pair['path'])
 else: assert (root/'reference'/pair['path']).read_bytes()==(root/'gpu'/pair['path']).read_bytes()
 pairs.append(pair['path'])
baseline=json.loads(Path('artifacts/authored-path-finishing/workflow/reference/quality_after/report.json').read_text())
q0=summary['reports']['reference']['quality_finished']['quality']
assert q0['regions']==baseline['regions']+baseline['independent_authored_targets']
quality=[]
for label in ['quality_finished','quality_transitioned','quality_changed']:
 a=summary['reports']['reference'][label]['quality'];b=summary['reports']['gpu'][label]['quality'];assert a==b
 assert a['coverage']==dict(required=2890,covered=2890,removed_samples=0)
 assert [r['region'] for r in a['regions']]==[r['region'] for r in q0['regions']]
 assert a['target_families']==q0['target_families']
 assert all(r['metrics']['samples']==289 for r in a['regions'])
 quality.append(dict(stage=label,regions=10,samples=2890,exact_cpu_gpu_metrics=True,fixed_regions_and_target_families=True))
for mode in ['reference','gpu']:
 r=summary['reports'][mode]
 assert r['exact_physical_profile_preservation']['exact_faces']==676
 assert r['changed_exact_physical_profile_preservation']['exact_faces']==676
 assert r['exterior']['exact_outside_faces']==0 and r['exterior']['fully_covered_source_faces']==384
 assert r['junction_boundary_angles']['boundary_edges']==24
 assert r['recovery']['native_reopen_and_derive'] and r['recovery']['rejected_payload_preserved_except_allocator']
 assert max(r['recovery']['native_bytes'].values())<=64*1024*1024
out.write_text(json.dumps(dict(status='passed',executor='Independent Python readback of retained files',retained_files_verified=len(files),exact_pairs=len(pairs),quality=quality,original_baseline_quality_exact=True,physical_faces_preserved=676,all_original_source_faces_covered=384,all_24_tangent_boundary_edges_audited=True,native_limit_unchanged_bytes=64*1024*1024),indent=2)+'\n');print(out)
