#!/usr/bin/env python3
"""Compare full preview+apply with prepare+commit on one candidate executable.

The exact retained 62-module width fixture and live-width request ID are preserved.
One warmup and three alternating pairs reload and warm identically. Only JSONL
transport/execution/decode stage times are summed; setup, inspection, verification,
and user think time are excluded. --metal-correctness runs one untimed pair.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess

from benchmark_deep_runtime import Comparison, WireSession, parameters
from benchmark_incremental_placement import file_hash, save
from benchmark_live_shape_edit import INITIAL_SHA256, physical_checks
from benchmark_mesh_processing import ROOT


class MetalSession(WireSession):
    def __init__(self, binary, log, protocol, responses):
        self.process = subprocess.Popen([str(binary), 'run'], cwd=ROOT,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log)
        self.protocol, self.responses, self.last_wire = protocol, responses, None


def preview_wire(wire):
    """Extract the literal embedded preview without re-encoding authored floats."""
    text = wire.decode()
    start = text.index('"preview":') + len('"preview":')
    _, end = json.JSONDecoder().raw_decode(text, start)
    return b'{"ok":true,"result":' + text[start:end].encode() + b'}\n'


def run(binary, fixture, out, metal=False):
    if any(os.environ.get(name) for name in ('MESH_STAGE_TIMING', 'MESH_ASSET_LOAD_TIMING')):
        raise ValueError('clear stage timing variables for the paired run')
    assert file_hash(fixture) == INITIAL_SHA256, 'requires exact retained initial fixture'
    checkpoint = out / 'initial.native.json'
    checkpoint.write_bytes(fixture.read_bytes())
    payload = json.loads(checkpoint.read_bytes())['payload']
    revision = payload['revision']
    assert revision == 1
    assert payload['snapshots'][payload['current']]['parametric']['parameters']['width']['value'] == 2.4
    responses = out / 'wire-responses'; responses.mkdir()
    report = dict(status='running', scope=__doc__, platform=platform.platform(),
        candidate=dict(path=str(binary), sha256=file_hash(binary)),
        fixture_sha256=INITIAL_SHA256, driver_sha256=file_hash(Path(__file__)),
        warmups=0 if metal else 1, repeats=1 if metal else 3,
        timed=not metal, order='alternating full/prepared pairs', samples=[])
    sessions, handles = [], []
    try:
        for index in range(2):
            log = (out / f'{index}.stderr').open('w')
            protocol = (out / f'{index}-protocol.jsonl').open('w')
            handles.extend([log, protocol])
            sessions.append((MetalSession if metal else WireSession)(binary, log, protocol, responses))
        comparison = Comparison(sessions, out)
        for index in range(2):
            caps, _ = comparison.call(index, 'capabilities', dict(command='capabilities'))
            if metal:
                assert caps['backend'] != 'explicit-reference' and 'metal' in json.dumps(caps['adapter']).lower(), caps
            else:
                assert caps['backend'] == 'explicit-reference', caps
            report['executor'] = {key: caps[key] for key in ('backend', 'adapter') if key in caps}
        commands = parameters(dict(width=2.7))
        preview = dict(command='asset_preview', expected_revision=revision, commands=commands)
        prepare = dict(command='asset_prepare', expected_revision=revision, commands=commands)
        apply = dict(command='asset_apply', expected_revision=revision, request_id='live-width', commands=commands)
        save(out / 'requests.json', dict(full=[preview, apply], prepared=[prepare,
            dict(command='asset_commit', token='<returned token>', request_id='live-width')]))
        expected_preview = None
        totals = [[], []]
        for repeat in range(1 if metal else 4):
            for index in ([0, 1] if repeat % 2 == 0 else [1, 0]):
                session = sessions[index]
                comparison.load(index, checkpoint, revision, 'initial:load')
                before, _ = comparison.call(index, 'initial:hierarchy', dict(
                    command='asset_inspect_subassemblies', expected_revision=revision))
                if repeat == 0:
                    physical_checks(before, 2.4)
                first, first_ms = session.encoded(json.dumps(preview if index == 0 else prepare) + '\n')
                wire = session.last_wire if index == 0 else preview_wire(session.last_wire)
                expected_preview = expected_preview or wire
                assert wire == expected_preview, 'complete preview bytes differ'
                candidate = first if index == 0 else first['preview']
                assert candidate['valid'], candidate
                physical_checks(candidate['changes']['subassemblies'], 2.7)
                # Private candidate must leave every persisted byte unchanged.
                comparison.checkpoint(index, 'private', original=checkpoint.read_bytes())
                commit = apply if index == 0 else dict(command='asset_commit', token=first['token'], request_id='live-width')
                receipt, second_ms = comparison.call(index, 'applied', commit)
                assert set(receipt['receipt']['parts']) == {'seal', 'plate'}
                comparison.revisions[index] = revision + 1
                # Direct replay marks the receipt; prepared retry retains it exactly.
                if index == 0:
                    retry, _ = session.encoded(json.dumps(commit) + '\n')
                    assert retry['receipt']['replayed'] is True, retry
                    retry['receipt']['replayed'] = receipt['receipt']['replayed']
                    assert retry == receipt, 'direct replay changed fields besides replayed'
                else:
                    comparison.call(index, 'applied', commit)
                for part in ('wall', 'seal', 'plate', 'clip'):
                    comparison.call(index, f'mesh:{part}', dict(command='asset_get_mesh', part=part))
                comparison.call(index, 'assembly', dict(command='asset_assemble'))
                after, _ = comparison.call(index, 'hierarchy', dict(command='asset_inspect_subassemblies', expected_revision=revision + 1))
                report['physical_checks'] = physical_checks(after, 2.7)
                for part in ('wall', 'clip'):
                    assert after['part_sources'][part] == before['part_sources'][part]
                    assert after['resolved']['assembly']['parts'][part] == before['resolved']['assembly']['parts'][part]
                blob = comparison.checkpoint(index, 'applied')
                comparison.load(index, out / f'applied-{index}.native.json', revision + 1, 'reopened:load')
                comparison.call(index, 'hierarchy', dict(command='asset_inspect_subassemblies', expected_revision=revision + 1))
                comparison.call(index, 'assembly', dict(command='asset_assemble'))
                comparison.checkpoint(index, 'reopened', original=blob)
                if not metal and repeat:
                    totals[index].append(first_ms + second_ms)
                    report['samples'].append(dict(pair=repeat, sequence='full' if index == 0 else 'prepared',
                        stage_ms=[first_ms, second_ms], total_ms=first_ms + second_ms))
        report.update(status='pass', exact_preview_receipt_mesh_assembly_native_and_reopen=True,
            private_native_exact=True, prepared_retry_receipt_exact=True,
            direct_retry_only_replayed_changed=True,
            preview_response_sha256=hashlib.sha256(expected_preview).hexdigest(),
            native_file_sha256={key: hashlib.sha256(blob).hexdigest() for key, blob in comparison.native.items()},
            complete_response_sha256={key: hashlib.sha256(wire).hexdigest() for key, wire in comparison.wires.items()})
        if not metal:
            medians = [statistics.median(samples) for samples in totals]
            report.update(milliseconds=totals, median_ms=medians, speedup=medians[0] / medians[1])
    except Exception as error:
        report.update(status='fail', error=repr(error))
        raise
    finally:
        for session in sessions: session.close()
        for handle in handles: handle.close()
        save(out / 'summary.json', report)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--candidate', type=Path, required=True)
    parser.add_argument('--fixture', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--metal-correctness', action='store_true', help='Actual Metal correctness only; no latency report')
    args = parser.parse_args()
    out = args.out.resolve()
    assert out.is_relative_to((ROOT / 'artifacts/local').resolve())
    out.mkdir(parents=True, exist_ok=False)
    report = run(args.candidate.resolve(), args.fixture.resolve(), out, args.metal_correctness)
    print(json.dumps(dict(status=report['status'], out=str(out))))


if __name__ == '__main__':
    main()
