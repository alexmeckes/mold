#!/usr/bin/env python3
"""Paired native reopen + first-preview CPU latency on frozen retained fixtures.

One excluded warmup followed by three alternating paired samples per fixture,
interleaving initial/history each round. Load and preview transport, execution and
JSON decoding are timed; startup, encoding, logging, hashing and checks are not.
Each preview immediately follows its load, without an intervening query. This is
an explicit-reference measurement, not GPU throughput or a general scaling claim.
"""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import statistics
import tarfile

from benchmark_deep_runtime import Comparison, WireSession, check_current, discovery, recovery
from benchmark_incremental_placement import file_hash, save
from benchmark_mesh_processing import ROOT

ARCHIVE = ROOT / 'benchmarks/mesh-deep-runtime-2026-11-01-evidence.tar.gz'


def retained_inputs(out):
    """Copy exact member bytes without regenerating or modifying retained evidence."""
    names = ['fixture.json'] + [f'{name}{suffix}' for name in ('initial', 'history')
        for suffix in ('.native.json', '-requests.json')]
    with tarfile.open(ARCHIVE, 'r:gz') as archive:
        for name in names:
            member = archive.getmember(f'paired/{name}')
            if not member.isfile():
                raise ValueError(f'Not a regular retained member: {member.name}')
            with archive.extractfile(member) as source:
                (out / name).write_bytes(source.read())
    fixtures = []
    for name in ('initial', 'history'):
        checkpoint = out / f'{name}.native.json'
        payload = json.loads(checkpoint.read_bytes())['payload']
        requests = json.loads((out / f'{name}-requests.json').read_bytes())
        assert requests['preview']['expected_revision'] == payload['revision']
        fixtures.append((name, checkpoint, payload, requests['preview']))
    history = fixtures[1][2]
    assert history['revision'] == 5
    assert history['current'] != history['records'][-1]['after']
    return json.loads((out / 'fixture.json').read_bytes()), fixtures


def run(binaries, out):
    responses = out / 'wire-responses'
    responses.mkdir()
    report = dict(status='running', executor='explicit-reference', platform=platform.platform(),
        scope=__doc__, warmups=1, samples=3,
        order='rounds interleave initial/history; baseline/candidate order reverses each round',
        archive=dict(path=str(ARCHIVE), sha256=file_hash(ARCHIVE)),
        driver_sha256=file_hash(Path(__file__)),
        binaries=[dict(path=str(binary), sha256=file_hash(binary)) for binary in binaries])
    sessions, handles = [], []
    try:
        spec, fixtures = retained_inputs(out)
        for index, binary in enumerate(binaries):
            log = (out / f'{index}.stderr').open('w')
            protocol = (out / f'{index}-protocol.jsonl').open('w')
            handles.extend([log, protocol])
            sessions.append(WireSession(binary, log, protocol, responses))
        comparison = Comparison(sessions, out)
        discovery(comparison)
        for name, checkpoint, _, _ in fixtures:
            check_current(comparison, name, checkpoint, spec)
        samples = {name: {metric: [[], []] for metric in
            ('native-load', 'first-after-load-preview', 'load-plus-first-preview')}
            for name, *_ in fixtures}
        report['sample_sequence'] = []
        for repeat in range(4):
            for name, checkpoint, payload, preview in fixtures:
                for index in ([0, 1] if repeat % 2 == 0 else [1, 0]):
                    _, load_ms = comparison.load(index, checkpoint, payload['revision'], f'{name}:load')
                    result, preview_ms = comparison.call(index, f'{name}:preview', preview)
                    assert result['valid'], result
                    comparison.checkpoint(index, f'{name}-preview', original=checkpoint.read_bytes())
                    observed = dict(zip(samples[name], (load_ms, preview_ms, load_ms + preview_ms)))
                    report['sample_sequence'].append(dict(round=repeat, warmup=repeat == 0,
                        fixture=name, binary=index, milliseconds=observed))
                    if repeat:
                        for metric, elapsed in observed.items():
                            samples[name][metric][index].append(elapsed)
                    print(json.dumps(report['sample_sequence'][-1]), flush=True)
            save(out / 'summary.json', report)
        report['fixtures'] = []
        for name, checkpoint, payload, _ in fixtures:
            operations = []
            for metric, groups in samples[name].items():
                medians = [statistics.median(group) for group in groups]
                operations.append(dict(operation=metric, milliseconds=groups, median_ms=medians,
                    speedup=medians[0] / medians[1]))
            report['fixtures'].append(dict(name=name, revision=payload['revision'],
                checkpoint_sha256=file_hash(checkpoint), operations=operations))
        report.update(recovery(comparison, fixtures[1][1]))
        report.update(status='pass', successful_complete_raw_responses_exact=True,
            preview_native_bytes_unchanged=True, native_bytes_exact_between_binaries=True,
            get_mesh_and_assemble_full_responses_exact=True,
            discovery_complete_raw_responses_exact=True,
            complete_response_sha256={key: hashlib.sha256(wire).hexdigest()
                for key, wire in comparison.wires.items()})
    except Exception as error:
        report.update(status='fail', error=repr(error))
        raise
    finally:
        for session in sessions:
            session.close()
        for handle in handles:
            handle.close()
        save(out / 'summary.json', report)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline', type=Path, required=True)
    parser.add_argument('--candidate', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    out = args.out.resolve()
    if not out.is_relative_to((ROOT / 'artifacts/local').resolve()):
        parser.error('--out must be a fresh directory under artifacts/local/')
    binaries = [args.baseline.resolve(), args.candidate.resolve()]
    for binary in binaries:
        if not binary.is_file():
            parser.error(f'Binary does not exist: {binary}')
    out.mkdir(parents=True, exist_ok=False)
    report = run(binaries, out)
    print(json.dumps(dict(status=report['status'], out=str(out))), flush=True)


if __name__ == '__main__':
    main()
