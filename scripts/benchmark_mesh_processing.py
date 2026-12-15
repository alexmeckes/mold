#!/usr/bin/env python3
"""Bounded, persistent-session CPU JSONL latency; identical requests and result hashes.

Run before and after with separate binary paths and fresh --out directories. Startup,
fixture creation and JSON encoding are outside timings; transport, engine work and
response decoding are included. Does not benchmark GPU kernel execution.
"""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import statistics
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]

DEFAULT_CASES = [('quality', 16), ('quality', 40), ('qem', 1), ('qem', 2),
                 ('quad_aware', 8), ('quad_aware', 16), ('remesh', 4), ('remesh', 8)]
# Multi-level cases are deliberately opt-in via --case; existing default requests
# and reduction policies remain unchanged for comparisons with retained runs.
CHAIN_CASES = [('qem_chain', 2), ('quad_aware_chain', 16)]


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(',', ':')).encode()).hexdigest()


class Session:
    def __init__(self, binary, log):
        self.process = subprocess.Popen([str(binary), 'run', '--reference'], cwd=ROOT,
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=log, text=True)

    def query(self, request):
        return self.encoded(json.dumps(request) + '\n')[0]

    def encoded(self, text):
        start = time.perf_counter_ns()
        self.process.stdin.write(text)
        self.process.stdin.flush()
        line = self.process.stdout.readline()
        if not line:
            raise RuntimeError('CLI ended unexpectedly; inspect stderr')
        result = json.loads(line)
        elapsed = (time.perf_counter_ns() - start) / 1e6
        if not result.get('ok'):
            raise RuntimeError(result)
        return result['result'], elapsed

    def close(self):
        self.process.stdin.close()
        self.process.stdout.close()
        try:
            self.process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()


def setup(session, family, size):
    chain = family.endswith('_chain')
    family = family.removesuffix('_chain')
    surface = ({'kind': 'icosphere', 'radius': 1, 'subdivisions': size}
               if family == 'qem' else
               {'kind': 'grid', 'size': [4, 4], 'divisions': [size, size]})
    session.query({'command': 'apply', 'request_id': 'source', 'expected_revision': 0,
                   'commands': [{'command': 'operation', 'operation': {
                       'kind': 'game', 'parameters': {'kind': 'create', 'surface': surface,
                                                     'origin': [0, 0, 0], 'material': 0}},
                                 'output_prefix': 'source'}]})
    revision = 1
    role = 'source.faces'
    if family == 'remesh':
        session.query({'command': 'apply', 'request_id': 'triangulate', 'expected_revision': 1,
                       'commands': [{'command': 'apply_to_selection', 'name': role,
                                     'operation': {'kind': 'triangulate_faces'},
                                     'output_prefix': 'triangles'}]})
        revision = 2
        role = 'triangles.faces'
    mesh = session.query({'command': 'get_mesh'})['mesh']
    if family == 'quality':
        reference = json.loads(json.dumps(mesh))
        for point in reference['vertices'].values():
            point[2] += 0.125
        request = {'command': 'inspect_mesh_quality', 'expected_revision': revision,
                   'reference': reference, 'options': {'max_samples_per_direction': 256}}
    elif family in ('qem', 'quad_aware'):
        triangles = 20 * 4 ** size if family == 'qem' else 2 * size * size
        targets = [triangles - offset for offset in (8, 16, 24)] if chain else [triangles - 8]
        request = {'command': 'generate_lods', 'targets': targets, 'max_error': 1,
                   'options': {'method': family}}
    else:
        reference = {'mesh': mesh, 'faces': sorted(map(int, mesh['faces'])), 'max_distance': 1}
        params = {'target_length': 4 / size, 'iterations': 1, 'max_edits': 4,
                  'relaxation': 0.2,
                  'quality': {'edge_flips': True, 'curvature': {
                      'min_target_length': 2 / size, 'max_target_length': 4 / size,
                      'max_normal_angle': 0.3}}}
        request = {'command': 'character_surface', 'expected_revision': revision,
                   'request': {'kind': 'inspect_remesh', 'selection': role,
                               'reference': reference, 'params': params}}
    return mesh, request


def semantic(result, family):
    # Session IDs are incidental. LODs include complete meshes (positions, topology,
    # UVs and other attributes), as well as every report field and counter.
    if family == 'remesh':
        return result['result']['report']
    return result['report'] if family == 'quality' else result['lods']


def reduction_evidence(result, path):
    """Retain complete LODs and expose mesh/report hashes outside timed work."""
    lods = result['lods']
    evidence = []
    for lod in lods:
        mesh = lod['mesh']
        evidence.append({
            'mesh_hash': digest(mesh),
            'report_hash': digest({key: value for key, value in lod.items() if key != 'mesh'}),
            'game_attributes_hash': digest(mesh.get('game_attributes', {})),
            'vertices': len(mesh['vertices']), 'edges': len(mesh['edges']),
            'faces': len(mesh['faces']),
        })
    path.write_text(json.dumps(lods, indent=2) + '\n')
    return evidence


def paired_case(binary, baseline, out, family, size, repeats):
    name = f'{family}_{size}'
    logs = [(out / f'{name}-{mode}-stderr.txt').open('w') for mode in ('baseline', 'candidate')]
    sessions = [Session(baseline, logs[0]), Session(binary, logs[1])]
    try:
        inputs = [setup(session, family, size) for session in sessions]
        assert inputs[0] == inputs[1], f'{name}: fixture mismatch'
        mesh, request = inputs[0]
        encoded = json.dumps(request) + '\n'
        warmups = [session.encoded(encoded)[0] for session in sessions]
        expected = [digest(semantic(result, family)) for result in warmups]
        assert expected[0] == expected[1], f'{name}: semantic output changed'
        times = [[], []]
        for repeat in range(repeats):
            for index in ([0, 1] if repeat % 2 == 0 else [1, 0]):
                result, elapsed = sessions[index].encoded(encoded)
                assert digest(semantic(result, family)) == expected[index], f'{name}: nondeterminism'
                times[index].append(elapsed)
        verification = {}
        if family.removesuffix('_chain') in ('qem', 'quad_aware'):
            files = [out / f'{name}-{mode}-lods.json' for mode in ('baseline', 'candidate')]
            evidence = [reduction_evidence(result, path) for result, path in zip(warmups, files)]
            assert evidence[0] == evidence[1], f'{name}: LOD mesh/report mismatch'
            for session in sessions:
                assert session.query({'command': 'get_mesh'})['mesh'] == mesh, f'{name}: source changed'
            verification = {'lod_evidence': evidence[0], 'source_unchanged': True,
                            'lod_result_files': [path.name for path in files]}
        mesh_hashes = []
        native_replay_equal = None
        if family == 'remesh':
            req = request['request']
            for session in sessions:
                session.query({'command': 'apply', 'request_id': 'materialize',
                               'expected_revision': request['expected_revision'],
                               'commands': [{'command': 'apply_to_selection', 'name': req['selection'],
                                             'operation': {'kind': 'remesh_triangles',
                                                           'reference': req['reference'], 'params': req['params']}}]})
                mesh_hashes.append(digest(session.query({'command': 'get_mesh'})['mesh']))
            assert mesh_hashes[0] == mesh_hashes[1], f'{name}: materialized output changed'
            if size == 4:
                checkpoint = (out / 'baseline-remesh.native.json').resolve()
                sessions[0].query({'command': 'save', 'path': str(checkpoint)})
                sessions[1].query({'command': 'load', 'path': str(checkpoint),
                                   'expected_revision': request['expected_revision'] + 1})
                assert digest(sessions[1].query({'command': 'get_mesh'})['mesh']) == mesh_hashes[0]
                native_replay_equal = True
        medians = [statistics.median(values) for values in times]
        return {'name': name, 'source_hash': digest(mesh), 'request_hash': digest(request),
                'result_hash': expected[0], 'exact_result_match': True,
                'materialized_mesh_hash': mesh_hashes[0] if mesh_hashes else None,
                'baseline_native_replay_equal': native_replay_equal,
                'baseline_ms': times[0], 'candidate_ms': times[1],
                'baseline_median_ms': medians[0], 'candidate_median_ms': medians[1],
                'speedup': medians[0] / medians[1], **verification}
    finally:
        for session in sessions:
            session.close()
        for log in logs:
            log.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--compare', type=Path, help='Preserved baseline executable; alternate paired timings')
    parser.add_argument('--repeats', type=int, default=3)
    parser.add_argument('--case', action='append', dest='cases',
                        choices=[f'{family}_{size}' for family, size in DEFAULT_CASES + CHAIN_CASES],
                        help='Select cases; qem_chain_2 and quad_aware_chain_16 are opt-in')
    args = parser.parse_args()
    if not 1 <= args.repeats <= 9:
        parser.error('--repeats requires 1..9')
    binary = args.binary.resolve()
    args.out.mkdir(parents=True, exist_ok=False)
    cases = DEFAULT_CASES + CHAIN_CASES if args.cases else DEFAULT_CASES
    report = {'binary_sha256': hashlib.sha256(binary.read_bytes()).hexdigest(),
              'platform': platform.platform(), 'machine': platform.machine(),
              'repository_head': subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip(),
              'driver_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
              'scope': 'CPU persistent-session JSONL latency; startup/setup/encoding excluded',
              'warmups': 1, 'repeats': args.repeats, 'cases': []}
    if args.compare:
        report['baseline_sha256'] = hashlib.sha256(args.compare.read_bytes()).hexdigest()
        report['order'] = 'alternating baseline/candidate; identical warmups and policies'
    for family, size in cases:
        name = f'{family}_{size}'
        if args.cases and name not in args.cases:
            continue
        if args.compare:
            case = paired_case(binary, args.compare.resolve(), args.out, family, size, args.repeats)
            report['cases'].append(case)
            (args.out / 'summary.json').write_text(json.dumps(report, indent=2) + '\n')
            print(json.dumps(case), flush=True)
            continue
        with (args.out / f'{name}-stderr.txt').open('w') as log:
            session = Session(binary, log)
            try:
                mesh, request = setup(session, family, size)
                encoded = json.dumps(request) + '\n'
                warmup, _ = session.encoded(encoded)
                expected = digest(semantic(warmup, family))
                times = []
                for _ in range(args.repeats):
                    result, elapsed = session.encoded(encoded)
                    assert digest(semantic(result, family)) == expected, name
                    times.append(elapsed)
                verification = {}
                if family.removesuffix('_chain') in ('qem', 'quad_aware'):
                    result_path = args.out / f'{name}-lods.json'
                    evidence = reduction_evidence(warmup, result_path)
                    assert session.query({'command': 'get_mesh'})['mesh'] == mesh, f'{name}: source changed'
                    verification = {'lod_evidence': evidence, 'source_unchanged': True,
                                    'lod_result_files': [result_path.name]}
                # A remesh inspector reports planning. Independently compare its
                # materialized output between binaries once, outside timed work.
                mesh_hash = None
                if family == 'remesh':
                    req = request['request']
                    session.query({'command': 'apply', 'request_id': 'materialize',
                                   'expected_revision': request['expected_revision'],
                                   'commands': [{'command': 'apply_to_selection',
                                                 'name': req['selection'], 'operation': {
                                                     'kind': 'remesh_triangles',
                                                     'reference': req['reference'],
                                                     'params': req['params']}}]})
                    mesh_hash = digest(session.query({'command': 'get_mesh'})['mesh'])
                case = {'name': name, 'source_hash': digest(mesh), 'request_hash': digest(request),
                        'result_hash': expected, 'materialized_mesh_hash': mesh_hash,
                        'milliseconds': times, 'median_ms': statistics.median(times), **verification}
                report['cases'].append(case)
                (args.out / 'summary.json').write_text(json.dumps(report, indent=2) + '\n')
                print(json.dumps(case), flush=True)
            finally:
                session.close()
    if not report['cases']:
        raise RuntimeError('no selected cases')


if __name__ == '__main__':
    main()
