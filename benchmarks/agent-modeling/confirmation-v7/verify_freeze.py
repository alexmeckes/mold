#!/usr/bin/env python3
"""Read-only manifest, full stage-control and independent reference consistency checks."""
import hashlib,json,re,sys
from pathlib import Path
import numpy as np
ROOT=Path(__file__).resolve().parent
sys.path.insert(0,str(ROOT))
from targets import CASES,TOL,LIMITS,EXPECTED_EULER,target
from grade import Mesh

def digest(path): return hashlib.sha256(path.read_bytes()).hexdigest()
def main():
    manifest=json.loads((ROOT/'freeze.json').read_text()); errors=[]
    if manifest.get('cases')!=CASES or manifest.get('contestants_run') is not False or manifest.get('conditional') is not False: errors.append('frozen holdout state')
    for rel,want in manifest['files'].items():
        p=ROOT/rel
        if not p.is_file() or digest(p)!=want: errors.append('file hash: '+rel)
    actual={str(p.relative_to(ROOT)) for p in ROOT.rglob('*') if p.is_file() and '__pycache__' not in p.parts and p!=ROOT/'freeze.json'}
    if actual!=set(manifest['files']): errors.append('unmanifested/missing package files')
    for rel,want in manifest['generic_input_hashes'].items():
        p=ROOT.parent/rel
        if not p.is_file() or digest(p)!=want: errors.append('generic source hash: '+rel)
    reused=manifest['reused_grader']
    if reused['byte_identical'] is not True or digest(ROOT/'grade.py')!=reused['sha256'] or digest(ROOT.parent/reused['source'])!=reused['sha256']: errors.append('physical grader reuse mismatch')
    if manifest['generic_input_hashes']['effectiveness-target.md']!='52050583fc6972e870e4a2233985b90e6ad5de33b2cf712537a714b878f2b9b2': errors.append('effectiveness target changed')
    families=set()
    for c in CASES:
        m=json.loads((ROOT/'cases'/c/'freeze.json').read_text())
        if m['case']!=c: errors.append('case identity mismatch: '+c)
        for rel,want in m['files'].items():
            if digest(ROOT/rel)!=want: errors.append('case dependency hash: '+c+':'+rel)
        contract=json.loads((ROOT/'cases'/c/'contract.json').read_text()); families.add(contract['family'])
        if contract['surface_tolerance_m']!=TOL[c] or contract['triangle_limit']!=LIMITS[c]: errors.append('case physical contract mismatch: '+c)
        if contract['initial_seconds']!=720 or contract['revision_seconds']!=360: errors.append('case budgets mismatch: '+c)
        if contract['connected_meshes']!=1 or contract['closed_material_boundary'] is not True: errors.append('delivery contract mismatch: '+c)
        for s in ['initial','revised']:
            ref=Mesh.read(ROOT/'cases'/c/f'reference-{s}.obj'); generated=Mesh(*target(c,s))
            a=ref.topology(); b=generated.topology()
            if a['euler']!=EXPECTED_EULER[c] or b['euler']!=EXPECTED_EULER[c] or len(ref.f)>LIMITS[c]: errors.append('reference topology/limits: '+c+':'+s)
            if not np.array_equal(ref.f,generated.f) or not np.allclose(ref.v,generated.v,atol=1e-12,rtol=0): errors.append('reference/source mismatch: '+c+':'+s)
    if len(families)<3: errors.append('family coverage')
    summary=json.loads((ROOT/'control-summary.json').read_text())
    if not summary['passed'] or summary['controls']!=144 or summary['positive_controls']!=48 or summary['negative_controls']!=96: errors.append('control summary totals')
    if len(summary['results'])!=144 or not all(x['matched'] and x['expected_pass']==x['actual_pass'] for x in summary['results']): errors.append('control matrix outcomes')
    positive={'exact','alternate_diagonals','subdivided_permuted','within_tolerance'}
    negative={'wrong_stage','filled_bounds','missing_face','duplicate_face','reversed_face','nested_internal_shell','out_of_tolerance','triangle_budget'}
    for c in CASES:
        for s in ['initial','revised']:
            rs=[x for x in summary['results'] if x['case']==c and x['stage']==s]
            if len(rs)!=12 or {x['control'] for x in rs if x['expected_pass']}!=positive or {x['control'] for x in rs if not x['expected_pass']}!=negative: errors.append('incomplete stage controls: '+c+':'+s)
    checks=json.loads((ROOT/'check-summary.json').read_text())
    if checks['unit_tests_passed'] is not True or checks['unit_tests_run']!=8: errors.append('unit check record')
    order=json.loads((ROOT/'order.json').read_text())
    if order['seed']!=72061105 or sorted(x['case'] for x in order['order'])!=CASES or sum(x['first_tool']=='kernel' for x in order['order'])!=3 or sum(x['first_tool']=='blender' for x in order['order'])!=3: errors.append('order contract')
    unchanged=json.loads((ROOT/'unaffected-input-verification.json').read_text())
    if unchanged['passed'] is not True or unchanged['unaffected_reference_count']!=11: errors.append('unaffected input evidence')
    for row in unchanged['references']:
        current=digest(ROOT/'cases'/row['case']/f"reference-{row['stage']}.obj")
        if current!=row['original_full_run_exact_sha256'] or current!=row['current_reference_sha256']: errors.append('unaffected reference changed')
    for row in unchanged['contracts']:
        if digest(ROOT/'cases'/row['case']/'contract.json')!=row['original_authoring_expression_sha256']: errors.append('contract changed after authoring')
    for p in ROOT.rglob('*.md'):
        for link in re.findall(r'\]\(([^)]+)\)',p.read_text()):
            if '://' not in link and not (p.parent/link.split('#')[0]).exists(): errors.append('broken markdown link: '+str(p.relative_to(ROOT)))
    result={'passed':not errors,'cases':len(CASES),'stages':12,'families':len(families),'controls_passed':summary['passed'],'freeze_sha256':digest(ROOT/'freeze.json'),'errors':errors}
    print(json.dumps(result)); raise SystemExit(0 if not errors else 1)
if __name__=='__main__': main()
