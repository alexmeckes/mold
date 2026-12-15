"""Untimed replay of disclosed v7 failures through the current public SDK.

Run from the repository root with PYTHONPATH=sdk/python.
All exports and grade reports go into a fresh ignored artifacts/local directory.
"""
from copy import deepcopy
import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile

from mesh import build_drawing, check_delivery_receipt, move_indexed_regions, patch_source
from mesh_kernel import Client
from mesh_source_edit import ProgramSourceDocument

ROOT = Path(__file__).resolve().parents[3]
BENCH = ROOT / 'benchmarks/agent-modeling'
GRADER = BENCH / 'confirmation-v7/grade.py'


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def recorded(case, filename):
    archive = BENCH / 'confirmation-results/v7' / (case + '-kernel.tar.gz')
    with tarfile.open(archive) as source:
        return json.load(source.extractfile('initial/' + filename))


def check(case, folder, built, edited):
    assert built['document_id'] == edited['document_id']
    assert edited['revision'] == built['revision'] + 1
    evidence = {'same_document': True, 'revision_delta': 1,
                'drawing_changes': edited['edit_receipt']['drawing_changes'],
                'backend': edited['verification']['backend'],
                'adapter': edited['verification']['adapter']}
    for stage, result in [('initial', built), ('revised', edited)]:
        assert check_delivery_receipt(result['paths']['receipt'])['ok']
        assert result['verification']['submitted_export_from_second_fresh_process']
        assert result['export_checks']['self_intersections']['issue_count'] == 0
        obj = Path(result['paths']['obj'])
        grade = folder / (stage + '-grade.json')
        subprocess.run([sys.executable, GRADER, '--case', case, '--stage', stage,
                        '--input', obj, '--out', grade], check=True, stdout=subprocess.DEVNULL)
        assert json.loads(grade.read_bytes())['passed']
        evidence[stage] = {'passed': True, 'receipt_checked': True, 'second_process_export': True,
                           'contacts': 0, 'obj_sha256': digest(obj),
                           'triangles': result['verification']['obj_topology']['counts']['triangles']}
    return evidence


def handwheel(folder, options):
    envelope = recorded('c01', 'drawing.json')
    spec = envelope['drawing']
    built = build_drawing(spec, parameter_bounds=envelope['parameter_bounds'], out=folder/'initial', **options)
    source = Path(built['paths']['native'])
    frozen_hash = digest(source)
    with Client(**options) as client:
        original = ProgramSourceDocument(client).load(source)
    step = original['program']['steps'][0]
    holes = step['action']['params']['holes']
    matches = [i for i, hole in enumerate(holes) if hole['name'] == 'aperture1']
    assert len(matches) == 1
    hole_index = matches[0]
    revised_target = deepcopy(spec)
    patches = []
    angle = math.radians(45)
    for index in (0, 7):
        before = holes[hole_index]['points'][index]
        after = deepcopy(before)
        for axis, coefficient in enumerate((math.cos(angle), math.sin(angle))):
            after[axis]['scale'] = coefficient
            revised_target['holes'][hole_index]['points'][index][axis]['scale'] = coefficient
        patches.append(dict(step=step['name'], path=['action','params','holes',hole_index,'points',index],
                            expected=before, value=after))
    edited = patch_source(source, patches, dimension_policy=revised_target,
                          verify=True, receipt=True, out=folder/'revised', **options)
    assert digest(source) == frozen_hash
    assert edited['edit_receipt']['drawing_changes']['total_changes'] == 4
    return check('c01', folder, built, edited)


def impeller(folder, options):
    authored = recorded('c02', 'authored-cage.json')
    spec = dict(kind='indexed_cage', positions=authored['positions'], faces=authored['faces'],
                face_groups=authored['face_groups'], vertex_groups=authored['vertex_groups'],
                tolerance=1e-6, volume_tolerance=1e-7, max_triangles=4000,
                max_rounding_error=1e-7)
    built = build_drawing(spec, out=folder/'initial', **options)
    angle = math.radians(62)
    moves = []
    for index, (x, y) in enumerate(authored['base_corners']):
        before = authored['positions'][8+index]
        after = (x*math.cos(angle)-y*math.sin(angle), x*math.sin(angle)+y*math.cos(angle))
        for axis, value in zip('xy', after):
            moves.append(dict(group='section_2', where=dict(zip('xyz', before)),
                              axis=axis, to=value, count=1))
    source = Path(built['paths']['native'])
    frozen_hash = digest(source)
    edited = move_indexed_regions(source, step='body', moves=moves, tolerance=spec['tolerance'],
                                  out=folder/'revised', **options)
    assert digest(source) == frozen_hash
    assert edited['edit_receipt']['drawing_changes']['total_changes'] == 8
    return check('c02', folder, built, edited)


if __name__ == '__main__':
    work = Path(tempfile.mkdtemp(prefix='post-v7-replay-', dir=ROOT/'artifacts/local'))
    print(work, flush=True)
    report = {'scope': 'Untimed disclosed v7 workflow replay; no agent speed claim.',
              'binary_sha256': digest(ROOT/'target/release/mesh-cli'),
              'grader_sha256': digest(GRADER), 'runs': {}}
    for executor in ('reference', 'metal'):
        options = dict(binary=ROOT/'target/release/mesh-cli', reference=executor == 'reference')
        report['runs'][executor] = {}
        for case, driver in [('handwheel', handwheel), ('impeller', impeller)]:
            folder = work/executor/case
            folder.mkdir(parents=True)
            report['runs'][executor][case] = driver(folder, options)
            print(executor, case, 'passed', flush=True)
    for case in ('handwheel', 'impeller'):
        for stage in ('initial', 'revised'):
            assert report['runs']['reference'][case][stage] == report['runs']['metal'][case][stage]
    (work/'result.json').write_text(json.dumps(report, indent=2)+'\n')
    print(work/'result.json')
