#!/usr/bin/env python3
"""Retain one successful paired authored-path finishing workflow losslessly."""
import argparse, gzip, hashlib, json, shlex
from pathlib import Path

def sha(data): return hashlib.sha256(data).hexdigest()
def save(path,value): path.write_text(json.dumps(value,indent=2)+'\n')

def main():
 parser=argparse.ArgumentParser(description=__doc__)
 parser.add_argument('--run',type=Path,required=True)
 parser.add_argument('--out',type=Path,required=True)
 parser.add_argument('--probe',type=Path,required=True)
 args=parser.parse_args()
 root=Path.cwd().resolve(); source=args.run.resolve(); requested_output=args.out.resolve()
 output=source.with_name(source.name+'-retention-stage')
 assert (root/'Cargo.lock').is_file()
 assert source.is_relative_to(root/'artifacts/local')
 assert requested_output==root/'artifacts/authored-path-finishing/workflow'
 assert not requested_output.exists()
 summary=json.loads((source/'summary.json').read_text())
 comparison=json.loads((source/'comparison.json').read_text())
 assert summary['status']=='passed' and summary['exact_complete_mesh_and_glb_agreement']
 assert comparison['status']=='passed' and len(comparison['pairs'])==20
 assert comparison['reference_executor']['backend']=='explicit-reference'
 adapter=comparison['gpu_executor']['adapter']
 assert comparison['gpu_executor']['backend']!='explicit-reference' and adapter['backend']=='Metal'
 inputs=summary['input_sha256']
 assert all(sha(Path(path).read_bytes())==expected for path,expected in inputs.items())
 probe=args.probe.resolve()
 probe_summary=json.loads((probe/'summary.json').read_text())
 assert probe.is_relative_to(root/'artifacts/local') and probe_summary['status']=='passed' and probe_summary['probe_only']
 assert probe_summary['input_sha256']==inputs
 assert set(probe_summary['reports']['reference'])=={'baseline','changed'}
 assert all(row['exact_complete_mesh'] and row['exact_glb_bytes'] for row in comparison['pairs'].values())
 reports=summary['reports']
 for stage in ['quality_before','quality_after','quality_changed']:
  for key in ['regions','independent_authored_targets','independent_target_definitions','target','subdivision','limitation']:
   assert reports['reference']['stages'][stage][key]==reports['gpu']['stages'][stage][key]
 native={mode:{name:(source/mode/'cage'/name).stat().st_size for name in ['authoring.native.json','changed-authoring.native.json']} for mode in ['reference','gpu']}
 assert all(size<64*1024*1024 for files in native.values() for size in files.values())
 output.mkdir(parents=True,exist_ok=False)
 retained=[]
 paths=[(path,path.relative_to(source)) for path in sorted(source.rglob('*'))]
 paths += [(path,Path('focused-probe')/path.relative_to(probe)) for path in sorted(probe.rglob('*'))]
 for path,relative in paths:
  if not path.is_file(): continue
  data=path.read_bytes()
  compressed=path.suffix=='.json' and len(data)>=256*1024 and relative!=Path('summary.json')
  dest=output/(str(relative)+'.gz' if compressed else relative)
  dest.parent.mkdir(parents=True,exist_ok=True)
  encoded=gzip.compress(data,compresslevel=9,mtime=0) if compressed else data
  dest.write_bytes(encoded)
  assert (gzip.decompress(dest.read_bytes()) if compressed else dest.read_bytes())==data
  retained.append(dict(original_path=str(path),retained_path=str(dest.relative_to(output)),original_bytes=len(data),retained_bytes=len(encoded),original_sha256=sha(data),retained_sha256=sha(encoded),lossless_gzip=compressed))
 (output/'retention-driver.py').write_bytes(Path(__file__).read_bytes())
 binary,=[path for path in inputs if Path(path).name=='mesh-cli']
 command=['python3','scripts/verify_authored_path_finishing.py','--mode','both','--binary',str(Path(binary).relative_to(root)),'--out',str(source.relative_to(root))]
 save(output/'files.json',dict(status='verified',files=retained))
 save(output/'retention.json',dict(status='passed',input_sha256=inputs,original_command=dict(cwd=str(root),argv=command),adapter=adapter,exact_complete_mesh_pairs=20,exact_glb_pairs=20,exact_quality_metric_regions=True,focused_downstream_probe=str(probe),native_checkpoint_bytes=native,lossless_gzip_threshold_bytes=256*1024,keep_top_level_summary_plain=True,files=len(retained),original_bytes=sum(r['original_bytes'] for r in retained),retained_bytes=sum(r['retained_bytes'] for r in retained),retention_driver_sha256=sha(Path(__file__).read_bytes())))
 (output/'README.md').write_text(f"""# Authored-path finishing workflow evidence

The paired [workflow summary](summary.json) passed on explicit CPU reference and {adapter['name']} / {adapter['backend']}. [Exact comparison](comparison.json) covers all 20 complete meshes and GLB byte streams, including individual scalar controls, native-reopened derived finishes and fixed-region quality meshes. CPU topology/publication and represented-triangle intersection queries remain distinct from Metal recipe construction. Optimization remains paused.

The frozen CLI SHA-256 is `{inputs[binary]}`. No executable is retained. The original command ran from `{root}`:

```sh
{shlex.join(command)}
```

The [full recipe](program.jsonl), [executed driver](driver-sources/verify_authored_path_finishing.py), imported driver sources, per-executor reports and protocols are retained. All original successful output files are copied losslessly. Detailed JSON files at least 256 KiB use deterministic gzip; the top-level summary remains readable JSON; [files.json](files.json) records every original and retained byte count and SHA-256. GLBs and HTML viewers are exact byte copies. Decompress native checkpoints into a fresh ignored directory before reopening; retain their full parameterized recipe when deriving shell and subdivision.

The early [focused downstream probe](focused-probe/summary.json) independently passed baseline and combined changed full recipes before the final acceptance reached recovery.

[Retention audit](retention.json) records native sizes, command, input hashes and adapter. See the parent verification report for independent quality interpretation and visual/export validation. Fixed physical regions retain all mean, RMS and worst errors, including regressions. These finite samples do not establish continuous extrema or a performance advantage.
""")
 output.rename(requested_output)
 print(requested_output/'retention.json')

if __name__=='__main__':main()
