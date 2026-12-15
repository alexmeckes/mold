#!/usr/bin/env python3
"""Read retained final-comparison results; never run a benchmark or overwrite output."""
import argparse,hashlib,json,math,re,shutil,statistics
from pathlib import Path
SUITES=('plate','four-assets','precise-native','precise-shell','hatch-history','spatial-reads','six-port-sweep')
ROOT=Path(__file__).resolve().parents[3]
DRIVERS={
 'plate':'benchmarks/overnight-modeling-2026-12-05/final-cumulative/reproduce/cumulative_plate.py',
 'four-assets':'benchmarks/overnight-modeling-2026-12-05/quad-fold/quad_assay.py',
 'precise-native':'benchmarks/overnight-modeling-2026-12-05/final-cumulative/reproduce/precise_native_pairs.py',
 'precise-shell':'benchmarks/overnight-modeling-2026-12-05/precise-authoring/shell_edits.py',
 'hatch-history':'benchmarks/overnight-modeling-2026-12-05/final-cumulative/reproduce/hatch_fork_cumulative.py',
 'spatial-reads':'benchmarks/overnight-modeling-2026-12-05/published-spatial-queries/spatial_read_pairs.py',
 'six-port-sweep':'benchmarks/overnight-modeling-2026-12-05/final-cumulative/reproduce/perforated_flange_pairs.py'}
def sha(path):
 h=hashlib.sha256()
 with path.open('rb') as f:
  for chunk in iter(lambda:f.read(1024*1024),b''):h.update(chunk)
 return h.hexdigest()
def require(ok,message):
 if not ok:raise ValueError(message)
def number(x):return type(x) in (int,float) and math.isfinite(x) and x>=0
def digest(x):require(isinstance(x,str) and re.fullmatch('[0-9a-f]{64}',x) is not None,'invalid SHA-256');return x
def hashes(v,key=''):
 if isinstance(v,dict):
  for k,x in v.items():hashes(x,k if 'sha256' in k else key)
 elif isinstance(v,list):
  for x in v:hashes(x,key)
 elif 'sha256' in key:digest(v)
def binary_pair(j):
 pair=j.get('binary_sha256',j.get('release_sha256'))
 if isinstance(pair,dict):pair=[pair['baseline'],pair['candidate']]
 require(isinstance(pair,list) and len(pair)==2,'missing baseline/final binary pair')
 return [digest(x) for x in pair]
def parse(suite,j):
 hashes(j);pair=binary_pair(j);rows=[];warnings=[]
 n=j.get('pairs',j.get('alternating_pairs',j.get('repeats')))
 require(type(n)is int and n>0,'invalid sample pair count')
 def lanes(x,width=None):
  require(isinstance(x,list)and len(x)==2,'expected two timing lanes')
  for lane in x:
   require(isinstance(lane,list)and len(lane)==n,'sample count differs from declared pairs')
   for value in lane:
    if width is None:require(number(value),'nonfinite/negative sample')
    else:require(isinstance(value,list)and len(value)==width and all(map(number,value)),'invalid edit sample row')
  return x
 def add(label,backend,med,samples,unit='ms',phase=''):
  require(isinstance(med,list)and len(med)==2 and all(map(number,med))and all(x>0 for x in med),'invalid medians')
  for side in range(2):
   require(samples[side] and all(map(number,samples[side])),'empty/invalid metric samples')
   expected=statistics.median(samples[side]);require(math.isclose(med[side],expected,rel_tol=1e-12,abs_tol=1e-12),'median does not match samples: '+label)
  b,f=med;rows.append(dict(suite=suite,case=label,backend=backend,phase=phase,unit=unit,original=b,final=f,original_over_final=b/f,final_over_original=f/b,reduction_percent=(1-f/b)*100,samples_per_lane=[len(x)for x in samples]))
 def executors():
  ex=j['executors'];require('explicit-reference'in ex and len(ex)==2,'missing distinct reference/GPU executor records')
  for backend,record in ex.items():
   require(backend=='explicit-reference'or'wgpu'in backend.lower(),'unknown executor label')
   adapter=record.get('adapter')
   if backend!='explicit-reference':
    if adapter is None:warnings.append('GPU recipe backend recorded; adapter identity not retained in this summary')
    else:require(isinstance(adapter,dict)and adapter.get('backend'),'invalid adapter metadata')
   yield backend,record
 if suite=='plate':
  a=lanes(j['milliseconds']);add('four-hole resize','explicit-reference (driver)',j['median_ms'],a)
  p=j['native_proofs'];require(p['0']['common_content_sha256']==p['1']['common_content_sha256'],'native common content mismatch')
  require(p['1']['capabilities'][:len(p['0']['capabilities'])]==p['0']['capabilities'],'native capabilities are not append-only')
 elif suite=='four-assets':
  require(j['executor']=='cpu_diagnostic','wrong current-mesh executor')
  require(len(j['fixtures'])==4,'incomplete four-asset suite')
  for fixture in j['fixtures']:
   require(set(fixture['operations'])=={'current_mesh_quality','current_mesh_full_contact','native_load_with_retained_history'},'incomplete four-asset operation set')
   for operation,r in fixture['operations'].items():
    a=lanes([r['samples_ns']['baseline'],r['samples_ns']['candidate']]);a=[[x/1e6 for x in lane]for lane in a]
    add(fixture['source']['name']+'/'+operation,j['executor'],[r['median_ms']['baseline'],r['median_ms']['candidate']],a,phase='native history included'if operation.startswith('native_load')else'published mesh')
 elif suite=='precise-native':
  require(j['executor']=='explicit-reference','wrong precise native executor');require(j['cases'],'no native cases')
  for case,r in j['cases'].items():
   for operation in ('load','save'):add(case+'/'+operation,j['executor'],r['median_ms'][operation],lanes(r['samples_ms'][operation]))
 elif suite=='precise-shell':
  width=j['edits_per_process'];require(type(width)is int and width>1,'invalid shell edits')
  for backend,r in executors():
   a=lanes(r['milliseconds'],width);add('shell first edit',backend,r['first_edit_median_ms'],[[v[0]for v in lane]for lane in a],phase='first edit per restored process; not excluded warmup')
   add('shell subsequent edits',backend,r['subsequent_median_ms'],[[x for v in lane for x in v[1:]]for lane in a],phase='pooled later edits')
 elif suite=='hatch-history':
  width=j['edits'];require(type(width)is int and width>=4,'invalid hatch edits')
  for backend,r in executors():
   a=lanes(r['per_edit_ms'],width);add('62-module hatch first edit',backend,r['median_first_ms'],[[v[0]for v in lane]for lane in a]);add('62-module hatch last four',backend,r['median_last_four_ms'],[[x for v in lane for x in v[-4:]]for lane in a])
   rss=r['live_rss_bytes'];require(len(rss)==2 and all(len(lane)==n for lane in rss),'invalid RSS sample count')
   add('62-module hatch final live RSS',backend,r['median_final_rss_bytes'],[[v[str(width)]for v in lane]for lane in rss],unit='bytes',phase='live ps sample; not peak')
 elif suite=='spatial-reads':
  require(j['executor']=='ordinary reference session; spatial reads execute on CPU','wrong spatial executor');require(len(j['fixtures'])==2,'incomplete spatial suite')
  for case,r in j['fixtures'].items():
   a=r['samples'];require(len(a)==2 and all(len(lane)==n for lane in a),'invalid spatial sample count')
   require(set(r['medians'])=={'cold_ms','batch_ms','measure_geometry_ms','before_rss_bytes','after_rss_bytes'},'incomplete spatial metric set')
   label='head1376'if'head-smooth-level-2'in case else'forearm'if'forearm'in case else Path(case).name
   for metric,med in r['medians'].items():add(label+'/'+metric,j['executor'],med,[[v[metric]for v in lane]for lane in a],unit='bytes'if metric.endswith('rss_bytes')else'ms',phase='33 separate requests'if metric=='batch_ms'else'32 probes in one request'if metric=='measure_geometry_ms'else'')
 elif suite=='six-port-sweep':
  require(j['operation']=='precise_profile_sweep','wrong flange operation')
  for backend,r in executors():
   a=lanes(r['milliseconds'],2)
   for i,metric in enumerate(('construct','edit')):add('six-port sweep '+metric,backend,r['median_ms'][metric],[[v[i]for v in lane]for lane in a])
 return pair,rows,warnings

def verify_files(suite,j,folder):
 notes=[]
 def check(path,expected):
  path=Path(path)
  if path.exists():require(sha(path)==expected,'retained file hash mismatch: '+str(path))
  else:notes.append('retained file unavailable here: '+str(path))
 if suite=='plate':check(folder/'source.native.json',j['source_sha256']);check(ROOT/'artifacts/mounting-plate/commands.jsonl',j['commands_sha256'])
 if suite=='four-assets':
  for r in j['fixtures']:
   x=r['source'];check(ROOT/x['mesh'],x['mesh_sha256']);check(ROOT/x['native'],x['native_sha256'])
   for operation,data in r['operations'].items():check(folder/x['name']/(operation+'.control.json'),data['response_sha256'])
 if suite=='precise-shell':check(folder/'source.precise.json',j['frozen_seed_sha256']);check(ROOT/'docs/examples/precise-feature-stack.jsonl',j['fixture_sha256'])
 if suite=='precise-native':
  for label,r in j['cases'].items():check(folder/(label+'.historical.precise.json'),r['fixture_sha256'])
 if suite=='spatial-reads':
  for path,r in j['fixtures'].items():check(ROOT/path,r['sha256'])
 if suite=='hatch-history':check(folder.parent/'inputs/hatch.native.json',j['fixture_sha256'])
 return notes

def display_case(row):
 name=row['case']
 if '/' not in name:
  return name
 asset,metric=name.split('/',1)
 labels={'current_mesh_quality':'mesh quality','current_mesh_full_contact':'full contact check','native_load_with_retained_history':'load with retained history','cold_ms':'first nearest-point query','batch_ms':'33 warm spatial requests','measure_geometry_ms':'32 probes in one measurement','before_rss_bytes':'resident memory before reads','after_rss_bytes':'resident memory after reads'}
 asset={'head1376':'1,376-face head','old':'archived solid'}.get(asset,asset)
 return f"{asset} · {labels.get(metric,metric)}"

def display_backend(name):
 if 'wgpu' in name:
  return 'wgpu recipe + CPU planning'
 if name=='cpu_diagnostic':
  return 'CPU diagnostic'
 return 'CPU reference'

def main():
 p=argparse.ArgumentParser(description=__doc__);p.add_argument('--run',type=Path,required=True);p.add_argument('--out',type=Path,required=True);p.add_argument('--baseline-bin',type=Path);p.add_argument('--final-bin',type=Path);a=p.parse_args()
 require(a.run.is_dir(),'run directory does not exist');require(not a.out.exists(),'output must be fresh')
 status_path=a.run/'status.txt';status={};status_notes=[]
 if status_path.exists():
  for line in status_path.read_text().splitlines():
   parts=line.split()
   if len(parts)!=2 or parts[0]not in SUITES or parts[1]not in ('passed','failed'):status_notes.append('unrecognized status line: '+line);continue
   name,state=parts;status[name]='ambiguous'if name in status else state
 else:status_notes.append('status.txt missing; no suite summaries copied')
 report=dict(run=str(a.run.resolve()),status_notes=status_notes,suites={},rows=[],policy='No acceptance/quality policy changes. Only driver-recorded passed suites with validated summaries enter the table; no benchmarks run by this collector.',units='ms=10^-3 s; raw ns=10^-9 s, divided by10^6 for ms; MiB=2^20 bytes; ratios dimensionless original/final, not percentages.',execution='Topology/geometry planning, exact predicates and reads run on CPU. GPU lanes execute recipes through the recorded wgpu backend. Claim Metal adapter identity only where retained adapter.backend says Metal.')
 pair=None;copies=[]
 expected=[sha(a.baseline_bin)if a.baseline_bin else None,sha(a.final_bin)if a.final_bin else None]
 for suite in SUITES:
  state=status.get(suite,'missing_or_not_completed');entry=dict(status=state);report['suites'][suite]=entry
  if state!='passed':
   log=a.run/(suite+'.log')
   if log.exists():entry['log_tail']=log.read_text(errors='replace').splitlines()[-12:]
   continue
  path=a.run/suite/'summary.json'
  try:
   require(path.is_file(),'passed status but summary missing');j=json.loads(path.read_text(),parse_constant=lambda x:(_ for _ in()).throw(ValueError('nonfinite JSON '+x)))
   found,rows,notes=parse(suite,j)
   for i,x in enumerate(expected):require(x is None or found[i]==x,'binary hash differs from explicitly supplied binary')
   require(pair is None or pair==found,'suite uses a different original/final binary pair')
   notes+=verify_files(suite,j,path.parent)
   if pair is None:pair=found
   entry.update(summary_sha256=sha(path),binary_sha256=found,notes=notes,driver=DRIVERS[suite],driver_current_sha256=sha(ROOT/DRIVERS[suite]))
   report['rows']+=rows;copies.append((suite,entry['summary_sha256']))
  except (ValueError,KeyError,TypeError,IndexError,OSError)as e:entry.update(status='invalid_summary',error=str(e))
 report['binary_sha256']=pair;report['complete']=not status_notes and all(r['status']=='passed'for r in report['suites'].values());a.out.mkdir(parents=True)
 samples=a.out/'samples'
 samples.mkdir()
 for suite,h in copies:
  source=a.run/suite/'summary.json'
  require(sha(source)==h,'summary changed before publication: '+suite)
  shutil.copyfile(source,samples/(suite+'.json'))
 (a.out/'comparison.json').write_text(json.dumps(report,indent=2,allow_nan=False)+'\n')
 text=['# Overnight engine comparison','','The original and final Rust releases used the same assets, edit sequences and quality policies. The table reports medians. A ratio above 1 means the final release took less time or used less memory.','','Geometry planning, exact predicates and spatial reads ran on the CPU. The wgpu rows also executed modeling recipes on the GPU. Individual reports identify the adapter where available.','','| Workload | Executor | Original | Final | Ratio | Samples per release |','|---|---|---:|---:|---:|---:|']
 for r in report['rows']:
  scale=2**20 if r['unit']=='bytes' else 1
  unit='MiB' if r['unit']=='bytes' else 'ms'
  count=r['samples_per_lane']
  n=str(count[0]) if count[0]==count[1] else '/'.join(map(str,count))
  text.append(f"| {display_case(r)} | {display_backend(r['backend'])} | {r['original']/scale:.5g} {unit} | {r['final']/scale:.5g} {unit} | {r['original_over_final']:.3g}× | {n} |")
 text+=['','## Evidence','']
 for suite,record in report['suites'].items():
  if record['status']=='passed':
   text.append(f"- [{suite} samples](samples/{suite}.json)")
  else:
   text.append(f"- {suite} — {record['status']} {record.get('error','')}")
 text+=['','The shell workload records the first edit separately and pools subsequent edits. The other timing drivers exclude one warmup. Memory figures measure live resident size at the recorded checkpoint.','', '[Machine-readable comparison](comparison.json)','']
 (a.out/'comparison.md').write_text('\n'.join(text));print(json.dumps(dict(output=str(a.out.resolve()),complete=report['complete'],suites={k:v['status']for k,v in report['suites'].items()}),indent=2))
 return 0 if report['complete']else 1
if __name__=='__main__':raise SystemExit(main())
