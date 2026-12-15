"""Check and seal retained terrain submissions through one public runner."""
from copy import deepcopy
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[3]
RETAINED = ROOT/'benchmarks/agent-modeling/post-v7-modeling/development-results'
RUNNER = ROOT/'scripts/check_handoff.py'
GRADER = ROOT/'benchmarks/agent-modeling/confirmation-v7/grade.py'


def read_member(arm, name):
    with tarfile.open(RETAINED/f'c05-{arm}.tar.gz') as archive:
        return archive.extractfile(name).read()


def read_json(arm, name):
    return json.loads(read_member(arm, name))


def probe_spec(arm, phase):
    if arm == 'blender' and phase == 'edit':
        result = {'tolerance': None, 'probes': {}}
        for index in range(1, 5):
            batch = read_json(arm, f'edit/interval-spec-{index}.json')
            if result['tolerance'] is not None:
                assert result['tolerance'] == batch['tolerance']
            result['tolerance'] = batch['tolerance']
            assert not result['probes'].keys() & batch['probes'].keys()
            result['probes'].update(batch['probes'])
        return result
    return read_json(arm, f'{phase}/interval-spec.json')


def main():
    out = Path(tempfile.mkdtemp(prefix='checked-handoff-replay-', dir=ROOT/'artifacts/local'))
    cage = read_json('kernel', 'initial/authored-cage.json')
    result = {'scope': 'Untimed replay of archived submissions and independently authored expectations.',
              'runs': {}}
    for arm in ('kernel', 'blender'):
        for phase in ('initial', 'edit'):
            destination = out/f'{arm}-{phase}'
            destination.mkdir()
            prefix = '' if phase == 'initial' else 'revised-'
            native = prefix + ('native.mesh.json' if arm == 'kernel' else 'native.blend')
            obj = 'model.obj' if phase == 'initial' else 'revised.obj'
            receipt = ('original-receipt.json' if phase == 'initial' else 'revised-receipt.json') if arm == 'kernel' else 'receipt.json'
            names = [native, obj, receipt]
            original_hashes = {}
            for name in names:
                data = read_member(arm, f'{phase}/{name}')
                (destination/name).write_bytes(data)
                original_hashes[name] = hashlib.sha256(data).hexdigest()
            target = deepcopy(cage)
            if phase == 'edit':
                changed = [p for p in target['positions'] if p[0] == -.16 and p[2] in (.16, .30)]
                assert len(changed) == 4
                for point in changed:
                    point[0] = -.26
            probes = probe_spec(arm, phase)
            specification = {'obj': obj, 'files': names,
                'expected_topology': {'counts': {'components': 1, 'boundary_edges': 0},
                                      'topology': {'euler_characteristic': 0}},
                'material_probes': probes}
            if arm == 'kernel':
                # Source-panel checks retain this source's vertex correspondence.
                specification['export_checks'] = {'panels': {'vertices': target['positions'],
                    'faces': target['faces'], 'tolerance': probes['tolerance']}}
            (destination/'checks.json').write_text(json.dumps(specification, indent=2) + '\n')
            completed = subprocess.run([sys.executable, RUNNER, '--directory', destination,
                '--spec', 'checks.json'], capture_output=True, text=True)
            (out/f'{arm}-{phase}.log').write_text(completed.stdout + completed.stderr)
            assert completed.returncode == 0, completed.stderr + completed.stdout
            report = json.loads((destination/'handoff-report.json').read_text())
            assert report['ok'] and json.loads(completed.stdout)['sealed']
            assert len(report['checks']['material_probes']['probes']) == len(probes['probes'])
            assert all(hashlib.sha256((destination/name).read_bytes()).hexdigest() == value
                       for name, value in original_hashes.items())
            grade_path = out/f'{arm}-{phase}-grade.json'
            subprocess.run([sys.executable, GRADER, '--case', 'c05', '--stage',
                'initial' if phase == 'initial' else 'revised', '--input', destination/obj,
                '--out', grade_path], check=True, stdout=subprocess.DEVNULL)
            grade = json.loads(grade_path.read_text())
            assert grade['passed']
            result['runs'][f'{arm}-{phase}'] = {'passed': True, 'sealed': True,
                'all_input_hashes_preserved': True, 'input_sha256': original_hashes,
                'probe_count': len(probes['probes']),
                'batch_count': report['checks']['material_probes']['batch_count'],
                'source_panel_check': report['checks'].get('export_panels', {}).get('ok'),
                'external_geometry_grade': grade,
                'triangle_contacts': report['checks']['self_intersections']['issue_count'],
                'native_reopen': 'Retained producer evidence only; this runner checks exported geometry and input hashes.'}
    (out/'result.json').write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({'output': str(out), 'passed': True}))


if __name__ == '__main__':
    main()
