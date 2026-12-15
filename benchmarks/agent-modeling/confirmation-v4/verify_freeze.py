#!/usr/bin/env python3
"""Read-only freeze, control-contract and independent reference consistency checks."""
import hashlib,json,re,sys
from pathlib import Path
import numpy as np
ROOT=Path(__file__).resolve().parent
sys.path.insert(0,str(ROOT))
from targets import CASES,TOL,LIMITS,target
from grade import Mesh

def digest(path): return hashlib.sha256(path.read_bytes()).hexdigest()
def main():
    manifest=json.loads((ROOT/'freeze.json').read_text()); errors=[]
    for rel,want in manifest['files'].items():
        p=ROOT/rel
        if not p.is_file() or digest(p)!=want: errors.append('file hash: '+rel)
    actual={str(p.relative_to(ROOT)) for p in ROOT.rglob('*') if p.is_file() and '__pycache__' not in p.parts and p.name!='freeze.json'}
    expected=set(manifest['files'])-{f'cases/{c}/freeze.json' for c in CASES}
    # Per-case freeze.json files are themselves pinned in the batch manifest.
    if actual!=expected: errors.append('unmanifested/missing package files')
    for rel,want in manifest['generic_input_hashes'].items():
        p=ROOT.parent/rel
        if not p.is_file() or digest(p)!=want: errors.append('generic source hash: '+rel)
    for c in CASES:
        m=json.loads((ROOT/'cases'/c/'freeze.json').read_text())
        for rel,want in m['files'].items():
            if digest(ROOT/rel)!=want: errors.append('case dependency hash: '+c+':'+rel)
        contract=json.loads((ROOT/'cases'/c/'contract.json').read_text())
        if contract['surface_tolerance_m']!=TOL[c] or contract['triangle_limit']!=LIMITS[c]: errors.append('case contract mismatch: '+c)
        if contract['initial_seconds']!=720 or contract['revision_seconds']!=360: errors.append('case budgets mismatch: '+c)
        for s in ['initial','revised']:
            ref=Mesh.read(ROOT/'cases'/c/f'reference-{s}.obj'); generated=Mesh(*target(c,s))
            a=ref.topology(); b=generated.topology()
            if a['euler']!=b['euler'] or not np.array_equal(ref.f,generated.f) or not np.allclose(ref.v,generated.v,atol=1e-12,rtol=0): errors.append('reference/source mismatch: '+c+':'+s)
    summary=json.loads((ROOT/'control-summary.json').read_text())
    if not summary['passed'] or summary['controls']!=144 or summary['positive_controls']!=48 or summary['negative_controls']!=96: errors.append('control summary totals')
    if len(summary['results'])!=144 or not all(x['matched'] for x in summary['results']): errors.append('control matrix mismatch')
    for c in CASES:
        for s in ['initial','revised']:
            rs=[x for x in summary['results'] if x['case']==c and x['stage']==s]
            if len(rs)!=12 or sum(x['expected_pass'] for x in rs)!=4: errors.append('incomplete stage controls: '+c+':'+s)
    order=json.loads((ROOT/'order.json').read_text())
    if sorted(x['case'] for x in order['order'])!=CASES or sum(x['first_tool']=='kernel' for x in order['order'])!=3: errors.append('order contract')
    for p in ROOT.rglob('*.md'):
        for link in re.findall(r'\]\(([^)]+)\)',p.read_text()):
            if '://' not in link and not (p.parent/link.split('#')[0]).exists(): errors.append('broken markdown link: '+str(p.relative_to(ROOT)))
    result={'passed':not errors,'cases':len(CASES),'stages':12,'controls_passed':summary['passed'],'freeze_sha256':digest(ROOT/'freeze.json'),'errors':errors}
    print(json.dumps(result)); raise SystemExit(0 if not errors else 1)
if __name__=='__main__': main()
