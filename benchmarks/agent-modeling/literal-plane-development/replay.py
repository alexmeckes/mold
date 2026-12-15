"""Replay a disclosed edit on a literal drawing and compare against the graded dimension edit.

From the repository root: PYTHONPATH=sdk/python python3 -B benchmarks/agent-modeling/literal-plane-development/replay.py
"""
from copy import deepcopy
import hashlib
import json
from pathlib import Path
import subprocess
import sys
from tempfile import mkdtemp

from mesh import build_drawing, check_delivery_receipt, edit_box_faces

BENCH = Path(__file__).resolve().parents[1]
ROOT = BENCH.parents[1]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def replay(directory):
    baseline = json.loads((BENCH / 'stock-cut-development/block-replay.json').read_bytes())
    grader = BENCH / 'confirmation-v3/grade.py'
    assert digest(grader) == baseline['grader_sha256']
    drawing = deepcopy(baseline['drawing'])
    del drawing['dimensions']
    changes = []
    expected_paths = {}
    for index, axis in enumerate('xy'):
        for side, sign in [('min', -1), ('max', 1)]:
            old, value = sign * 0.10, sign * 0.13
            drawing['cutters'][index][side][index] = old
            changes.append(dict(operand='cutters', axis=axis, side=side,
                                old=old, value=value, count=1))
            expected_paths[('cutters', index, side, index)] = (old, value)
    report = {'scope': 'Untimed disclosed junction-block replay. Compare the literal edit against the independently graded parameter edit.',
              'grader_sha256': digest(grader), 'drawing': drawing, 'changes': changes, 'runs': {}}
    for executor in ('reference', 'metal'):
        folder = directory / executor
        folder.mkdir()
        options = {'binary': ROOT / 'target/release/mesh-cli', 'reference': executor == 'reference'}
        built = build_drawing(drawing, out=folder / 'initial', **options)
        native = Path(built['paths']['native'])
        original_hash = digest(native)
        edited = edit_box_faces(native, changes=changes, out=folder / 'revised', **options)
        assert digest(native) == original_hash
        assert built['document_id'] == edited['document_id'] and edited['revision'] == built['revision'] + 1
        changes_report = edited['edit_receipt']['drawing_changes']
        assert changes_report['total_changes'] == 4
        assert {tuple(c['path']): (c['old'], c['new']) for c in changes_report['changes']} == expected_paths
        run = {'one_native_revision': True, 'drawing_changes': changes_report['changes'],
               'backend': edited['verification']['backend'], 'adapter': edited['verification']['adapter']}
        for stage, delivery in [('initial', built), ('revised', edited)]:
            obj = Path(delivery['paths']['obj'])
            grade = folder / (stage + '-grade.json')
            subprocess.run([sys.executable, grader, '--case', 'c05', '--stage', stage,
                            '--input', obj, '--out', grade], check=True, stdout=subprocess.DEVNULL)
            assert json.loads(grade.read_bytes())['passed']
            assert check_delivery_receipt(delivery['paths']['receipt'])['ok']
            assert delivery['verification']['submitted_export_from_second_fresh_process']
            assert delivery['export_checks']['self_intersections']['issue_count'] == 0
            assert digest(obj) == baseline['runs'][executor][stage]['obj_sha256']
            run[stage] = {'grade_passed': True, 'verified_reopen': True, 'receipt_checked': True,
                          'obj_sha256': digest(obj), 'identical_to_graded_parameter_edit': True,
                          'triangles': delivery['verification']['obj_topology']['counts']['triangles']}
        report['runs'][executor] = run
    return report


if __name__ == '__main__':
    directory = Path(mkdtemp(prefix='literal-cutter-replay-', dir=ROOT / 'artifacts/local'))
    report = replay(directory)
    output = directory / 'result.json'
    output.write_text(json.dumps(report, indent=2) + '\n')
    print(output)
