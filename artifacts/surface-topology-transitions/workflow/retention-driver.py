#!/usr/bin/env python3
"""Losslessly retain a completed paired topology workflow; never overwrite evidence."""
import argparse, gzip, hashlib, json, shutil
from pathlib import Path

def sha(b): return hashlib.sha256(b).hexdigest()
def save(p,v): p.write_text(json.dumps(v,indent=2)+'\n')
def main():
 p=argparse.ArgumentParser(description=__doc__)
 p.add_argument('--compact',type=Path,required=True);p.add_argument('--compact-initial',type=Path,required=True);p.add_argument('--run',type=Path,required=True);p.add_argument('--probe',type=Path,required=True);p.add_argument('--out',type=Path,required=True)
 a=p.parse_args(); root=Path.cwd().resolve(); source=a.run.resolve(); probe=a.probe.resolve(); out=a.out.resolve()
 assert source.is_relative_to(root/'artifacts/local') and probe.is_relative_to(root/'artifacts/local')
 assert out==root/'artifacts/surface-topology-transitions/workflow' and not out.exists()
 compact=a.compact.resolve(); initial=a.compact_initial.resolve(); assert compact.is_relative_to(root/'artifacts/local') and initial.is_relative_to(root/'artifacts/local')
 cs=json.loads((compact/'report.json').read_text()); assert cs['status']=='passed' and cs['baseline_exact'] and cs['changed_exact'] and max(cs['native_bytes'].values())<=64*1024*1024
 s=json.loads((source/'summary.json').read_text()); ps=json.loads((probe/'summary.json').read_text())
 assert s['status']=='structural_acceptance_passed' and not s['probe_only'] and s['exact_complete_mesh_and_glb_agreement']
 assert ps['status']=='probe_passed' and ps['probe_only']
 probe_differences={f:dict(probe=ps['input_sha256'].get(f),paired=s['input_sha256'].get(f)) for f in set(ps['input_sha256'])|set(s['input_sha256']) if ps['input_sha256'].get(f)!=s['input_sha256'].get(f)}
 expected_differences={str(root/'scripts'/name) for name in ['verify_surface_topology_transitions.py','surface_topology_transition_oracles.py','test_surface_topology_transitions.py']}
 expected_differences.update(str(root/'artifacts/local'/name/'mesh-cli') for name in ['surface-topology-final-cli-1','surface-topology-final-cli-2'])
 assert set(probe_differences)==expected_differences,probe_differences
 assert all(sha(Path(f).read_bytes())==h for f,h in s['input_sha256'].items()),'Workflow input changed'
 comparisons=[]
 for path in sorted((source/'reference').rglob('*')):
  if path.name.endswith('.mesh.json') or path.suffix=='.glb':
   rel=path.relative_to(source/'reference'); other=source/'gpu'/rel
   assert other.is_file(),rel
   data=path.read_bytes(); data2=other.read_bytes()
   assert (json.loads(data)==json.loads(data2) if path.suffix=='.json' else data==data2),rel
   comparisons.append(dict(path=str(rel),kind='complete_mesh' if path.suffix=='.json' else 'glb_bytes',exact=True,reference_sha256=sha(data),gpu_sha256=sha(data2)))
 assert len(comparisons)>=20
 probe_equal=[]
 for f in sorted((probe/'reference').rglob('*.mesh.json')):
  rel=f.relative_to(probe/'reference'); assert json.loads(f.read_text())==json.loads((source/'reference'/rel).read_text()),rel
  probe_equal.append(str(rel))
 assert len(probe_equal)==4
 native={str(p.relative_to(source)):p.stat().st_size for p in source.rglob('*.native.json')}
 assert native and max(native.values())<=64*1024*1024
 adapter=s['reports']['gpu']['transitioned']['executor']
 assert 'Metal' in json.dumps(adapter) and s['reports']['reference']['transitioned']['executor']['backend']=='explicit-reference'
 for label in ['quality_finished','quality_transitioned','quality_changed']:
  q=s['reports']['reference'][label]['quality'];assert q==s['reports']['gpu'][label]['quality']
  assert q['coverage']==dict(required=2890,covered=2890,removed_samples=0)
  assert len(q['regions'])==10
 stage=source.with_name(source.name+'-retention-stage');stage.mkdir(exist_ok=False)
 rows=[]
 for src,base in [(source,Path('.')),(probe,Path('focused-probe')),(initial,Path('compact-reference-initial')),(compact,Path('compact-reference-checkpoint'))]:
  for f in sorted(src.rglob('*')):
   if not f.is_file():continue
   relative=base/f.relative_to(src);data=f.read_bytes()
   compress=f.suffix=='.json' and len(data)>=256*1024 and relative!=Path('summary.json')
   target=stage/(str(relative)+'.gz' if compress else str(relative));target.parent.mkdir(parents=True,exist_ok=True)
   encoded=gzip.compress(data,compresslevel=9,mtime=0) if compress else data;target.write_bytes(encoded)
   assert (gzip.decompress(encoded) if compress else encoded)==data
   rows.append(dict(original_path=str(f),retained_path=str(target.relative_to(stage)),original_bytes=len(data),retained_bytes=len(encoded),original_sha256=sha(data),retained_sha256=sha(encoded),lossless_gzip=compress))
 (stage/'retention-driver.py').write_bytes(Path(__file__).read_bytes())
 save(stage/'files.json',dict(status='verified',files=rows))
 save(stage/'comparison.json',dict(status='passed',pairs=comparisons,executor=adapter,scope='CPU planning and publication validation; Metal recipe construction; exact complete mesh and GLB comparison'))
 save(stage/'retention.json',dict(status='passed',input_sha256=s['input_sha256'],probe_input_differences=probe_differences,probe_difference_reason='Since the successful focused probe: independent CPU/Metal sessions overlap; the combined-source coverage assertion correctly requires zero exterior source faces while retaining perimeter and physical-profile checks, with a regression test; final CLI2 corrects only discovery role/seam metadata. Unused immutable reference faces are removed as exact original subsets to fit edited native history; the compact checkpoint probe proves literal complete default and changed cage equality to the full-reference workflow. The four default focused-probe meshes also match this final run exactly. Authored controls, full source, fixed quality grids/measurement functions, geometry algorithms and bounds are unchanged. See archived driver sources and final CLI manifests.',focused_probe_meshes_exact=probe_equal,compact_checkpoint=cs,files=len(rows),original_bytes=sum(r['original_bytes'] for r in rows),retained_bytes=sum(r['retained_bytes'] for r in rows),native_checkpoint_bytes=native,complete_mesh_pairs=sum(r['kind']=='complete_mesh' for r in comparisons),glb_pairs=sum(r['kind']=='glb_bytes' for r in comparisons),lossless_gzip_threshold_bytes=256*1024,driver_sha256=sha(Path(__file__).read_bytes())))
 out.parent.mkdir(parents=True,exist_ok=True);stage.rename(out);print(out/'retention.json')
if __name__=='__main__':main()
