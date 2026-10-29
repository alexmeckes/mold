"""Complete workspace test coverage after correcting one pre-existing stale test.

Reuse only successful, Cargo-fresh test executables from the original full run.
Run the corrected failure, every remaining test executable, and all doc tests.
"""
import hashlib,json,os,re,subprocess,time
from pathlib import Path
ROOT=Path.cwd(); OUT=ROOT/'artifacts/local/precise-surface-solids-continuation-1'
sha=lambda p:hashlib.sha256(Path(p).read_bytes()).hexdigest()
env=dict(os.environ,CARGO_PROFILE_RELEASE_LTO='off')
old_metadata=json.loads((ROOT/'artifacts/local/precise-canopy-final-2/metadata.json').read_text())
changed=[p for p,h in old_metadata['source_sha256'].items() if sha(ROOT/p)!=h]
assert changed==['crates/mesh-model/tests/modeling_primitives.rs'],changed
meta=json.loads(subprocess.check_output(['cargo','metadata','--no-deps','--format-version=1','--locked'],env=env,text=True))
packages={p['id']:p for p in meta['packages']}
artifacts=[json.loads(line) for line in (OUT/'artifacts.jsonl').read_text().splitlines()]
assert any(x.get('reason')=='build-finished' and x['success'] for x in artifacts)
tests={x['executable']:x for x in artifacts if x.get('reason')=='compiler-artifact' and x.get('profile',{}).get('test') and x.get('executable')}
passed={};current=None
for line in (ROOT/'artifacts/local/precise-surface-solids-check-4/tests.log').read_text().splitlines():
    match=re.search(r'^\s*Running .+ \((target/release/deps/[^)]+)\)',line)
    if match:current=str(ROOT/match.group(1))
    result=re.search(r'^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored;',line)
    if result:
        assert current is not None
        passed[current]=dict(passed=int(result[1]),failed=int(result[2]),ignored=int(result[3]))
        current=None
assert set(passed)<=set(tests),(set(passed)-set(tests))
reused=[];pending=[]
for exe,artifact in tests.items():
    item=dict(executable=exe,sha256=sha(exe),package=packages[artifact['package_id']]['name'],target=artifact['target']['name'],kind=artifact['target']['kind'],cargo_fresh=artifact['fresh'])
    if exe in passed and artifact['fresh']:
        reused.append(dict(item,**passed[exe]))
    else:pending.append(item)
report=dict(status='running',original_run='artifacts/local/precise-surface-solids-check-4',only_source_change_since_original_run=changed,total_workspace_test_executables=len(tests),reused_successful_fresh_executables=reused,executed=[],pending=pending)
def save(): (OUT/'summary.json').write_text(json.dumps(report,indent=2)+'\n')
save()
try:
    for index,item in enumerate(sorted(pending,key=lambda i:(i['package'],i['target']))):
        kind=item['kind'];target=item['target']
        selector=['--lib'] if kind==['lib'] else ['--bin',target] if kind==['bin'] else ['--test',target] if kind==['test'] else None
        assert selector,(kind,target)
        command=['cargo','test','--release','--locked','-p',item['package'],*selector]
        log=OUT/f'{index:03d}-{item["package"]}-{target}.log'
        print(f'[{index+1}/{len(pending)}] {item["package"]} {target}',flush=True)
        start=time.monotonic()
        with log.open('w') as f:result=subprocess.run(command,cwd=ROOT,env=env,stdout=f,stderr=subprocess.STDOUT)
        counts=re.findall(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored;',log.read_text())
        record=dict(item,command=command,log=log.name,exit_code=result.returncode,seconds=round(time.monotonic()-start,3),passed=sum(int(c[0]) for c in counts),ignored=sum(int(c[2]) for c in counts))
        report['executed'].append(record);save()
        assert result.returncode==0,(target,result.returncode)
        assert sha(item['executable'])==item['sha256'],target
    command=['cargo','test','--workspace','--release','--doc','--locked']
    with (OUT/'doc-tests.log').open('w') as f:result=subprocess.run(command,cwd=ROOT,env=env,stdout=f,stderr=subprocess.STDOUT)
    report['doc_tests']=dict(command=command,exit_code=result.returncode)
    assert result.returncode==0
    assert all(sha(i['executable'])==i['sha256'] for i in reused)
    report.update(status='passed',all_workspace_test_executables_covered=True,passed=sum(i['passed'] for i in reused+report['executed']),ignored=sum(i['ignored'] for i in reused+report['executed']))
except BaseException as error:
    report.update(status='failed',error=str(error));raise
finally:save()
