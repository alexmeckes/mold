"""Freeze one disclosed development candidate; never builds or launches contestants."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[3]
HERE = Path(__file__).resolve().parent
SOURCE = ROOT/'artifacts/local/confirm7-fzm_o7tg'
SCRIPTS = ('archive_case.py','audit.py','blender-source.py','evidence.py','finish_stage.py',
           'freeze.py','host-load.py','independent-case.py','independent-reopen.py',
           'independent-score.py','observe.py','open_case.py','record-review.py',
           'reopen_blender.py','review.py','sign-review.py','trace.py','trace_scope.py')
PRECISE_EXPORTER = ROOT/'benchmarks/agent-modeling/post-v7-modeling/reopen_blender_precise.py'
UNIT_CONTRACT = '''

## Native units and independent re-export

All submitted OBJ positions are world XYZ, Z-up, in metres. Kernel native model
units default to one metre each. If another native-unit convention is authored,
deliver metres_per_model_unit.txt beside the native and OBJ: one finite positive
f64 decimal factor in metres per native model unit. The supervisor uses only this
explicit factor (default 1 when absent), never a factor inferred from surfaces.
Preserve this sidecar's presence and contents from original to revised delivery;
it is frozen and copied with the original native input. Scale declarations do not
authorize changing native identity, origin/frame or physical quality tolerances.

Blender native geometry is independently exported from the evaluated mesh
occurrences in the current view layer, including visible instances and modifiers.
Stored coordinates and transforms are evaluated in world XYZ with Z-up, multiplied
by scene.unit_settings.scale_length metres per Blender unit, and written with
17 significant digits. Mirrored transforms preserve outward triangle orientation.
No six-decimal OBJ quantization, axis conversion, welding or repair is applied.
Author the submitted OBJ in the same physical convention; native identity and
unchanged physical/geometry acceptance requirements apply to both tools.
'''
HANDOFF_DOC = """

## Check and seal the declared handoff

Both tools receive the same complete standard-library SDK and generic checker.
Author a sibling checks.json independently from the intended design requirements,
then run from your delivery directory:

```sh
PYTHONPATH=sdk python3 check_handoff.py --directory . --spec checks.json
```

The specification names obj (triangular OBJ basename), files (explicit sibling
basenames including that OBJ and editable native source), and optional
expected_topology, export_checks and material_probes. See sdk/handoff.md for the
complete general schema and bounded checker contracts; both arms receive identical
documentation and dependencies. No expectations may be inferred from the delivered
output. Use design-relevant independent expectations; do not relax tolerances or
resource limits after a rejection. Exact vertex counts or caller-authored panel
coverage are appropriate only where the design actually requires them; different
valid triangulations remain subject to the unchanged external physical grader.

The checker audits closed oriented manifold topology, positive volume and improper
triangle contacts, retains every requested check result, and hashes the explicit
input set before and after checking. Batched material_probes accept up to 1024
named axis-line probes, each with explicit expected occupied intervals (including
[] for clear space), in logical batches of 32 under one unchanged work budget.
Existing bounded ambiguity and geometry guards still reject.

Only a passing unchanged handoff is sealed. The CLI writes handoff-report.json and
passes already-checked expected hashes to seal_delivery.py; changed bytes reject
before permissions or manifest publication. Existing reports/manifests are protected.
The checker does not launch either geometry application. Native identity, meaningful
retained-model editing and fresh-process native reopening/export equivalence remain
producer and supervisor responsibilities. Include producer reopen evidence in the
explicit file list where required; a listed native or receipt is not proof of it.
"""
SHARED = ('contract.md','blender.md','asset-handoff.md','seal_delivery.py',
          'check_intervals.py','check_intersections.py')
def sha(p): return hashlib.sha256(p.read_bytes()).hexdigest()

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', required=True, type=Path,
                        help='Existing validated current candidate; no compilation occurs')
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    definition = json.loads((HERE/'development-plan.json').read_text())
    assert sha(PRECISE_EXPORTER) == definition['corrected_exporter_source_sha256']
    assert sha(binary) == definition['required_binary_sha256'], 'candidate binary changed'
    assert 'expected_hashes' in (ROOT/'scripts/seal_delivery.py').read_text()
    for relative, digest in definition['files'].items():
        assert sha(ROOT/'benchmarks/agent-modeling'/relative) == digest, relative
    for relative, digest in definition['supervisor_source_files'].items():
        assert sha(SOURCE/relative) == digest, relative
    for name, digest in definition['shared_files'].items():
        assert sha(SOURCE/'common'/name) == digest, name
    parent = ROOT/'artifacts/local'
    parent.mkdir(exist_ok=True)
    run = Path(tempfile.mkdtemp(prefix='checked-handoff-', dir=parent))
    agent_prefix = 'checked_' + run.name.removeprefix('checked-handoff-').replace('-', '_')
    reviewer_name = agent_prefix + '_reviewer'
    common = run/'common'; common.mkdir(); (common/'sdk').mkdir()
    results = run/'results'; results.mkdir()
    for name in SHARED:
        shutil.copy2(SOURCE/'common'/name, common/name)
    (common/'contract.md').chmod(0o644)
    with (common/'contract.md').open('a') as contract:
        contract.write(UNIT_CONTRACT)
    for name in ('check_handoff.py','seal_delivery.py'):
        target=common/name
        if target.exists(): target.chmod(0o644)
        shutil.copy2(ROOT/'scripts'/name,target)
    (common/'asset-handoff.md').chmod(0o644)
    with (common/'asset-handoff.md').open('a') as handoff:
        handoff.write(HANDOFF_DOC)
    for path in (ROOT/'sdk/python').iterdir():
        if path.suffix in ('.py','.md'):
            shutil.copy2(path, common/'sdk'/path.name)
    shutil.copy2(binary, common/'mesh-cli')
    files = {str(p.relative_to(common)):sha(p) for p in sorted(common.rglob('*'))
             if p.is_file() and p.name != 'mesh-cli'}
    for name in SCRIPTS:
        text = PRECISE_EXPORTER.read_text() if name == 'reopen_blender.py' else (SOURCE/name).read_text()
        text = text.replace("W.parents[2]/'benchmarks/agent-modeling/confirmation-results/v7'", "W/'results'")
        text = text.replace("bench/'confirmation-results/v7'", "w/'results'")
        text = text.replace("Path('benchmarks/agent-modeling/confirmation-results/v7/plan.json')", "(base/'results/plan.json')")
        text = text.replace('confirmation7_reviewer', reviewer_name).replace('confirm7', agent_prefix)
        if name == 'freeze.py':
            text = text.replace("for p in (native,out/'model.obj'):",
                "for p in (native,out/'model.obj', *((out/'metres_per_model_unit.txt',) if arm=='kernel' else ())):")
            text = text.replace("    shutil.copyfile(Path('benchmarks/agent-modeling/confirmation-v7/cases')",
                "    scale=out/'metres_per_model_unit.txt'\n    if arm=='kernel' and scale.is_file():\n        shutil.copyfile(scale,arm_dir/'edit'/scale.name)\n        (arm_dir/'edit'/scale.name).chmod(0o444)\n    shutil.copyfile(Path('benchmarks/agent-modeling/confirmation-v7/cases')")
        if name == 'observe.py':
            text = text.replace('import hashlib,json,subprocess,sys', 'import hashlib,json,subprocess,sys,math')
            old = "            scale=src/'metres_per_model_unit.txt'"
            new = """            scale=src/'metres_per_model_unit.txt'
            try:
                if stage!='initial':
                    original_scale=folder/'initial/metres_per_model_unit.txt'
                    if scale.exists()!=original_scale.exists() or (scale.exists() and scale.read_bytes()!=original_scale.read_bytes()):
                        raise ValueError('native unit sidecar presence/contents changed from original')
                factor=float(scale.read_text()) if scale.exists() else 1.
                if not math.isfinite(factor) or factor<=0:
                    raise ValueError('metres_per_model_unit must be finite and positive')
            except (OSError,ValueError,OverflowError) as error:
                evidence.update(finished_utc=now(),exit_status=None,error='invalid native unit declaration: '+str(error),unit_sidecar_sha256=digest(scale),export_path=str(reopened.relative_to(w)),export_sha256=None)
                with report.open('x') as f:json.dump(evidence,f,indent=2);f.write('\\n')
                return
            evidence.update(metres_per_model_unit=factor,unit_sidecar_sha256=digest(scale),unit_source='explicit_sidecar' if scale.exists() else 'default_one_metre')"""
            assert old in text
            text = text.replace(old, new).replace("float(scale.read_text()) if scale.exists() else 1.,'path'", "factor,'path'")
        if name == 'audit.py':
            text = text.replace('def grade(case,stage,src,dst):',
                "def grade(case,stage,src,dst):\n    plan=json.loads((w/'results/plan.json').read_text())\n    for relative,digest in plan['files'].items():\n        assert sha(bench/relative)==digest, 'changed fixed input: '+relative")
        if name == 'independent-score.py':
            text = text.replace("len(plan['order']['order'])==6", "len(plan['order']['order'])==3")
            text = text.replace('all six fixed cases', 'all three disclosed cases')
            text = text.replace('all(n==12 for n in accepted.values())', 'all(n==6 for n in accepted.values())')
            text = text.replace('wins==6', 'wins==3').replace("'confirmation':'v7'", "'confirmation':'checked-handoff-development'")
            text = text.replace('Six frozen matched workflows', 'Three disclosed development workflows')
        if name == 'open_case.py':
            text = text.replace("('check_intervals.py','check_intersections.py')", "('check_intervals.py','check_intersections.py','check_handoff.py')")
            text = text.replace("  if arm=='kernel':", "  (p/'sdk').symlink_to(base/'common/sdk')\n  if arm=='kernel':")
            text = text.replace("for name in ['mesh-cli','sdk']", "for name in ['mesh-cli']")
            text = text.replace("lock=json.loads((base/'candidate-lock.json').read_text())",
                "lock=json.loads((base/'candidate-lock.json').read_text())\nfor relative,digest in plan['files'].items():\n assert hashlib.sha256((Path('benchmarks/agent-modeling')/relative).read_bytes()).hexdigest()==digest, relative")
            text = text.replace("assert (base/'candidate-lock.json').is_file(),'lock verified candidate before disclosure'", "assert (base/'candidate-lock.json').is_file(),'freeze candidate before disclosure'")
        (run/name).write_text(text)
        compile(text, str(run/name), 'exec')
    with tarfile.open(results/'candidate-interface.tar.gz', 'x:gz') as archive:
        for name in files: archive.add(common/name, arcname=name)
    plan = dict(definition, binary_sha256=sha(common/'mesh-cli'), interface_files=files,
                interface_sha256=sha(results/'candidate-interface.tar.gz'),
                source_binary=str(binary), run_dir=str(run),
                supervisor_files={name:sha(run/name) for name in SCRIPTS},
                corrected_exporter_source_sha256=sha(PRECISE_EXPORTER),
                corrected_exporter_generated_sha256=sha(run/'reopen_blender.py'),
                generated_contract_sha256=sha(common/'contract.md'),
                generated_handoff_document_sha256=sha(common/'asset-handoff.md'),
                shared_current_utility_sources={name:sha(ROOT/'scripts'/name)
                    for name in ('check_handoff.py','seal_delivery.py')},
                agent_prefix=agent_prefix, reviewer_role='/root/'+reviewer_name,
                contestant_roles={case:{arm:'/root/'+agent_prefix+case+arm[0]
                    for arm in ('kernel','blender')} for case in ('c01','c02','c05')})
    (results/'plan.json').write_text(json.dumps(plan, indent=2)+'\n')
    (run/'candidate-lock.json').write_text(json.dumps({'plan_sha256':sha(results/'plan.json')}, indent=2)+'\n')
    for path in common.rglob('*'):
        if path.is_file(): path.chmod(0o555 if path.name=='mesh-cli' else 0o444)
    (run/'role-instructions.json').write_text(json.dumps({
        'model':plan['model'],'reasoning':plan['reasoning'],
        'contestant_roles':plan['contestant_roles'],'reviewer_role':plan['reviewer_role'],
        'initial_prompt':'Work only in CASE_ARM_INITIAL_DIR. Read brief.md, contract.md and asset-handoff.md, plus supplied tool docs. Deliver editable native and model.obj with required verification/sealing evidence. Both arms run PYTHONPATH=sdk python3 check_handoff.py --directory . --spec checks.json after independently authoring checks.json; see asset-handoff.md and sdk/handoff.md. Kernel uses explicit CPU --reference. Follow the explicit native unit convention in contract.md. You have 720 seconds including discovery, failed attempts, checks, sealing and final response. No repository, benchmarks, graders, targets, previous work, other cases/arms/phases, communication or subagents. Use the exact frozen contestant role for this case and arm.',
        'edit_prompt':'Continue the same arm agent in CASE_ARM_EDIT_DIR only. Read revision.md, contract.md and asset-handoff.md. Edit supplied frozen native, preserve identity and original input, and retain unit sidecar presence/contents. Deliver revised native and revised.obj plus verification/sealing evidence. Both arms run PYTHONPATH=sdk python3 check_handoff.py --directory . --spec checks.json using unchanged design quality policies; see asset-handoff.md and sdk/handoff.md. Kernel uses explicit CPU --reference. You have 360 seconds including all work and final response. No repository, benchmarks, graders, targets, other cases/arms, communication or subagents.'},indent=2)+'\n')
    print(json.dumps({'run_dir':str(run),'plan':str(results/'plan.json'),
                      'binary_sha256':plan['binary_sha256'],'contestants_launched':False}, indent=2))

if __name__ == '__main__': main()
