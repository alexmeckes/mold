#!/usr/bin/env python3
"""Bounded paired CPU runtime comparison on two identical native hatch inputs.

One excluded warmup and three alternating paired samples. A measured native load
feeds the first-after-load preview and, after an identical untimed hierarchy
query, the warm preview. Separate reloads feed first-after-load apply and an
initial-fixture warm source edit. Transport, execution and JSON decoding are
timed; encoding, correctness checks, hashing, logging and saves are untimed.
Candidate loading intentionally retains freshly validated current preparation;
the baseline starts cold. No GPU-throughput, memory or general scaling claim.
"""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import statistics
import subprocess
import time

from benchmark_incremental_patterns import fixture, fixture_spec
from benchmark_incremental_placement import file_hash, hierarchy, save
from benchmark_mesh_processing import ROOT, Session, digest


class WireSession(Session):
    """Keep literal stdout bytes, with content-addressed logging after timing."""
    def __init__(self, binary, log, protocol, responses):
        self.process = subprocess.Popen([str(binary), 'run', '--reference'],
            cwd=ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log)
        self.protocol = protocol
        self.responses = responses
        self.last_wire = None

    def encoded(self, text):
        request = text.encode()
        start = time.perf_counter_ns()
        self.process.stdin.write(request)
        self.process.stdin.flush()
        wire = self.process.stdout.readline()
        if not wire:
            raise RuntimeError('CLI ended unexpectedly; inspect stderr')
        response = json.loads(wire)
        elapsed = (time.perf_counter_ns() - start) / 1e6
        self.last_wire = wire
        sha256 = hashlib.sha256(wire).hexdigest()
        path = self.responses / f'{sha256}.json'
        if not path.exists():
            path.write_bytes(wire)
        self.protocol.write(json.dumps(dict(request=json.loads(text),
            response_sha256=sha256)) + '\n')
        self.protocol.flush()
        if not response.get('ok'):
            raise RuntimeError(response)
        return response['result'], elapsed


def parameters(values):
    return [dict(command='set_asset_parameters', values=values)]


def author_inputs(binary, out, responses):
    spec = fixture_spec()
    save(out / 'fixture.json', spec)
    initial, history = [out / f'{name}.native.json' for name in ('initial', 'history')]
    with (out / 'setup.stderr').open('w') as log, (out / 'setup-protocol.jsonl').open('w') as protocol:
        session = WireSession(binary, log, protocol, responses)
        try:
            fixture(session, initial, spec)
            for revision, (name, values) in enumerate([
                    ('count', dict(clip_count=12)), ('offset', dict(start_offset=.2)),
                    ('source', dict(width=2.6))], 1):
                session.query(dict(command='asset_apply', expected_revision=revision,
                    request_id=f'history-{name}', commands=parameters(values)))
            latest = hierarchy(session, 4)
            session.query(dict(command='asset_undo', expected_revision=4))
            current = hierarchy(session, 5)
            assert current['resolved']['assembly']['parts'] != latest['resolved']['assembly']['parts']
            session.query(dict(command='asset_save', path=str(history)))
            payload = json.loads(history.read_bytes())['payload']
            assert payload['revision'] == 5
            assert payload['current'] != payload['records'][-1]['after']
            assert payload['snapshots'][payload['current']]['parametric']['parameters']['width']['value'] == 2.4
            save(out / 'history-current-hierarchy.json', current)
            save(out / 'history-latest-hierarchy.json', latest)
        finally:
            session.close()
    return spec, [('initial', initial, dict(clip_count=12)),
                  ('history', history, dict(start_offset=.3))]


class Comparison:
    def __init__(self, sessions, out):
        self.sessions = sessions
        self.revisions = [0, 0]
        self.out = out
        self.wires = {}
        self.native = {}

    def call(self, index, key, request):
        result, elapsed = self.sessions[index].encoded(json.dumps(request) + '\n')
        wire = self.sessions[index].last_wire
        expected = self.wires.setdefault(key, wire)
        assert wire == expected, (key, index, 'complete raw response mismatch')
        return result, elapsed

    def load(self, index, checkpoint, revision, key):
        result, elapsed = self.call(index, key, dict(command='asset_load',
            expected_revision=self.revisions[index], path=str(checkpoint)))
        self.revisions[index] = revision
        return result, elapsed

    def checkpoint(self, index, key, original=None, source_documents=None):
        path = self.out / f'{key}-{index}.native.json'
        self.sessions[index].query(dict(command='asset_save', path=str(path)))
        blob = path.read_bytes()
        assert blob == self.native.setdefault(key, blob), (key, 'native bytes mismatch')
        if original is not None:
            assert blob == original, (key, 'private preview changed native bytes')
        if source_documents is not None:
            assert json.loads(blob)['payload']['documents'] == source_documents, (
                key, 'placement edit changed source native documents')
        return blob


def discovery(comparison):
    requests = [dict(command='capabilities'), dict(command='schema')]
    requests += [dict(command='describe_command', command_name=name) for name in
        ('asset_load', 'asset_preview', 'asset_apply', 'asset_get_mesh', 'asset_assemble')]
    for request in requests:
        for index in range(2):
            result, _ = comparison.call(index, f'discovery:{digest(request)}', request)
            if request['command'] == 'capabilities':
                assert result['backend'] == 'explicit-reference'


def check_current(comparison, name, checkpoint, spec):
    payload = json.loads(checkpoint.read_bytes())['payload']
    revision = payload['revision']
    for index in range(2):
        comparison.load(index, checkpoint, revision, f'{name}:load')
        for part in spec['parts']:
            comparison.call(index, f'{name}:mesh:{part["name"]}',
                dict(command='asset_get_mesh', part=part['name']))
        assembly, _ = comparison.call(index, f'{name}:assemble', dict(command='asset_assemble'))
        assert len(assembly['assembly']['instances']) == (621 if name == 'initial' else 869)
        comparison.checkpoint(index, f'{name}-loaded', original=checkpoint.read_bytes())
    return payload


def measure_fixture(comparison, name, checkpoint, values, payload, repeats):
    revision = payload['revision']
    commands = parameters(values)
    preview = dict(command='asset_preview', expected_revision=revision, commands=commands)
    apply = dict(command='asset_apply', expected_revision=revision,
        request_id=f'{name}-placement', commands=commands)
    source_apply = dict(command='asset_apply', expected_revision=revision,
        request_id=f'{name}-source', commands=parameters(dict(width=2.7)))
    labels = ['native-load', 'first-after-load-preview', 'warm-preview', 'first-after-load-apply']
    if name == 'initial':
        labels.append('warm-source-geometry-apply')
    samples = {label: [[], []] for label in labels}
    original = checkpoint.read_bytes()
    requests = dict(preview=preview, apply=apply)
    if name == 'initial':
        requests['source_apply'] = source_apply
    save(comparison.out / f'{name}-requests.json', requests)
    for repeat in range(repeats + 1):
        order = [0, 1] if repeat % 2 == 0 else [1, 0]
        for index in order:
            session = comparison.sessions[index]
            _, load_ms = comparison.load(index, checkpoint, revision, f'{name}:load')
            result, first_ms = comparison.call(index, f'{name}:preview', preview)
            assert result['valid'], result
            hierarchy(session, revision)  # Identical explicit untimed warm query.
            result, warm_ms = comparison.call(index, f'{name}:preview', preview)
            assert result['valid'], result
            comparison.checkpoint(index, f'{name}-preview', original=original)
            observed = dict(zip(labels, [load_ms, first_ms, warm_ms]))

            comparison.load(index, checkpoint, revision, f'{name}:load')
            result, elapsed = comparison.call(index, f'{name}:apply', apply)
            assert not result['receipt']['parts']
            comparison.revisions[index] = revision + 1
            observed['first-after-load-apply'] = elapsed
            comparison.checkpoint(index, f'{name}-placement',
                source_documents=payload['documents'])
            comparison.call(index, f'{name}:placement-assemble', dict(command='asset_assemble'))

            if name == 'initial':
                comparison.load(index, checkpoint, revision, f'{name}:load')
                hierarchy(session, revision)
                result, elapsed = comparison.call(index, f'{name}:source-apply', source_apply)
                assert result['receipt']['parts'], 'source edit must take geometry regeneration'
                comparison.revisions[index] = revision + 1
                observed['warm-source-geometry-apply'] = elapsed
                blob = comparison.checkpoint(index, f'{name}-source')
                assert json.loads(blob)['payload']['documents'] != payload['documents']
                comparison.call(index, f'{name}:source-assemble', dict(command='asset_assemble'))
            if repeat:
                for label, elapsed in observed.items():
                    samples[label][index].append(elapsed)
    operations = []
    for label in labels:
        medians = [statistics.median(group) for group in samples[label]]
        row = dict(operation=label, milliseconds=samples[label], median_ms=medians,
            speedup=medians[0] / medians[1], exact_complete_response_match=True)
        operations.append(row)
        print(json.dumps(dict(fixture=name, **row)), flush=True)
    return dict(fixture=name, revision=revision, checkpoint_sha256=file_hash(checkpoint),
        current_differs_from_latest=(name == 'history'), operations=operations,
        preview_native_unchanged=True, placement_source_native_documents_unchanged=True,
        native_bytes_exact=True, get_mesh_and_assemble_full_responses_exact=True)


def recovery(comparison, checkpoint):
    current = latest = None
    for index, session in enumerate(comparison.sessions):
        comparison.load(index, checkpoint, 5, 'history:load')
        before = hierarchy(session, 5)['resolved']
        session.query(dict(command='asset_redo', expected_revision=5))
        after = hierarchy(session, 6)['resolved']
        assert before['assembly']['parts'] != after['assembly']['parts']
        session.query(dict(command='asset_undo', expected_revision=6))
        assert hierarchy(session, 7)['resolved'] == before
        comparison.revisions[index] = 7
        blob = comparison.checkpoint(index, 'recovered')
        path = comparison.out / 'recovered-0.native.json'
        comparison.load(index, path, 7, 'recovery:load')
        assert hierarchy(session, 7)['resolved'] == before
        comparison.checkpoint(index, 'recovered-roundtrip', original=blob)
        current = before if current is None else current
        latest = after if latest is None else latest
        assert before == current and after == latest
    return dict(undo_redo_native_roundtrip=True, current_and_latest_geometry_distinct=True,
        recovered_native_sha256=hashlib.sha256(comparison.native['recovered']).hexdigest())


def run(binaries, out, repeats):
    responses = out / 'wire-responses'
    responses.mkdir()
    report = dict(status='running', platform=platform.platform(), modules=62,
        executor='explicit-reference', repeats=repeats, warmups=1, scope=__doc__,
        sample_order='alternating baseline/candidate; excluded warmup first',
        driver_sha256=file_hash(Path(__file__)),
        binaries=[dict(path=str(binary), sha256=file_hash(binary)) for binary in binaries],
        invalid_diagnostics='Not compared: loaded current caches can select historical warm-path diagnostic precedence for multiply invalid edits.',
        fixtures=[])
    sessions, handles = [], []
    try:
        spec, fixtures = author_inputs(binaries[0], out, responses)
        for index, binary in enumerate(binaries):
            log = (out / f'{index}.stderr').open('w')
            protocol = (out / f'{index}-protocol.jsonl').open('w')
            handles += [log, protocol]
            sessions.append(WireSession(binary, log, protocol, responses))
        comparison = Comparison(sessions, out)
        discovery(comparison)
        report['discovery_complete_raw_responses_exact'] = True
        for name, checkpoint, values in fixtures:
            payload = check_current(comparison, name, checkpoint, spec)
            report['fixtures'].append(measure_fixture(
                comparison, name, checkpoint, values, payload, repeats))
            save(out / 'summary.json', report)
        report.update(recovery(comparison, fixtures[1][1]))
        report['complete_response_sha256'] = {key: hashlib.sha256(wire).hexdigest()
            for key, wire in comparison.wires.items()}
        report['fixture_sha256'] = file_hash(out / 'fixture.json')
        report['status'] = 'pass'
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
    parser.add_argument('--repeats', type=int, default=3)
    args = parser.parse_args()
    assert 1 <= args.repeats <= 3
    out = args.out.resolve()
    assert out.is_relative_to((ROOT / 'artifacts/local').resolve())
    out.mkdir(parents=True, exist_ok=False)
    report = run([args.baseline.resolve(), args.candidate.resolve()], out, args.repeats)
    print(json.dumps(dict(status=report['status'], out=str(out))), flush=True)


if __name__ == '__main__':
    main()
