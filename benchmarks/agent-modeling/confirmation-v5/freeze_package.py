#!/usr/bin/env python3
"""One-time curator freeze creation after successful controls and unit checks."""
import hashlib,json,platform,sys
from pathlib import Path
import numpy as np
from targets import CASES
ROOT=Path(__file__).resolve().parent

def digest(path): return hashlib.sha256(path.read_bytes()).hexdigest()
def write_new(path,value):
    with path.open('x') as f: f.write(json.dumps(value,indent=2,sort_keys=True)+'\n')
def main():
    if (ROOT/'freeze.json').exists(): raise SystemExit('already frozen; never overwrite a retained package')
    controls=json.loads((ROOT/'control-summary.json').read_text())
    checks=json.loads((ROOT/'check-summary.json').read_text())
    if not controls['passed'] or controls['controls']!=144 or not checks['unit_tests_passed']: raise SystemExit('checks incomplete')
    generic=['effectiveness-target.md','confirmation-v4/grade.py','confirmation-v4/control_check.py','confirmation-v4/protocol.md']
    if digest(ROOT/'grade.py')!=digest(ROOT.parent/'confirmation-v4/grade.py'): raise SystemExit('inherited physical grader changed')
    for c in CASES:
        rels=[f'cases/{c}/{name}' for name in ['brief.md','revision.md','contract.json','reference-initial.obj','reference-revised.obj']]
        rels+=['targets.py','grade.py','protocol.md','native-audit.md']
        write_new(ROOT/'cases'/c/'freeze.json',{'schema':'confirmation-v5-case-freeze-1','case':c,'files':{r:digest(ROOT/r) for r in rels}})
    files={str(p.relative_to(ROOT)):digest(p) for p in sorted(ROOT.rglob('*')) if p.is_file() and '__pycache__' not in p.parts and p!=ROOT/'freeze.json'}
    write_new(ROOT/'freeze.json',{'schema':'confirmation-v5-freeze-1','cases':CASES,'contestants_run':False,'conditional':True,
        'files':files,'generic_input_hashes':{r:digest(ROOT.parent/r) for r in generic},
        'control_invocation':'PYTHONDONTWRITEBYTECODE=1 python3 benchmarks/agent-modeling/confirmation-v5/control_check.py --out artifacts/local/confirmation-v5-curator-controls-20261105-b',
        'curator_control_environment':{'python':platform.python_version(),'numpy':np.__version__,'platform':platform.platform()},
        'reused_grader':{'source':'confirmation-v4/grade.py','sha256':digest(ROOT/'grade.py'),'byte_identical':True},
        'holdout_rule':'Exposed-task development gate met and candidate interface/docs/model/configuration frozen before any v5 disclosure; no contestant run authorized by curation.'})
    print(json.dumps({'frozen':True,'cases':6,'stages':12,'freeze_sha256':digest(ROOT/'freeze.json')}))
if __name__=='__main__': main()
