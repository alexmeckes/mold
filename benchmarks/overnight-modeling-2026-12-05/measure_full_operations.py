#!/usr/bin/env python3
"""Matched release JSONL replay of six retained agent discovery requests.

No builds. Each cold sample starts a fresh explicit-reference process and replays
exactly six requests; its first request includes CLI startup. Each warm sample
starts a separate fresh process, replays one identical warmup trace, then measures
resident traces. Baseline/candidate run order alternates in every paired series.
Raw response bytes must match for every request across binaries and repetitions.
Compact replays are a separately labeled guard; only detail is changed there.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import selectors
import statistics
import subprocess
import time

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = Path(__file__).with_name('full-operation-requests.jsonl')
EXPECTED = ['append_profile', 'extrude_profile', 'transform', 'inset', 'extrude', 'game_surface']


def digest(data):
    return hashlib.sha256(data).hexdigest()


def alternating(pair):
    return ['baseline', 'candidate'] if pair % 2 == 0 else ['candidate', 'baseline']


def requests(path, detail):
    raw = path.read_bytes()
    result = [json.loads(line) for line in raw.splitlines() if line.strip()]
    if result != [dict(command='describe_operation', operation=name) for name in EXPECTED]:
        raise ValueError('requires the exact retained six-call discovery trace')
    if detail == 'compact':
        result = [dict(q, detail='compact') for q in result]
    encoded = [json.dumps(q, separators=(',', ':')).encode() + b'\n' for q in result]
    return raw, encoded


def rss_kib(pid):
    # Outside all request/trace timers. ps reports KiB on the supported Unix hosts.
    text = subprocess.check_output(['ps', '-o', 'rss=', '-p', str(pid)], text=True)
    return int(text.strip())


def peak_rss(usage):
    raw = usage.ru_maxrss
    return dict(raw=raw, raw_units='bytes' if platform.system() == 'Darwin' else 'KiB',
                kib=raw / 1024 if platform.system() == 'Darwin' else raw)


class Session:
    def __init__(self, binary, folder, timeout):
        self.folder, self.timeout = folder, timeout
        self.stderr = (folder / 'stderr.log').open('xb')
        self.process = subprocess.Popen([str(binary), 'run', '--reference'], cwd=ROOT,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.stderr, bufsize=0)
        self.selector = selectors.DefaultSelector()
        self.selector.register(self.process.stdout, selectors.EVENT_READ)
        self.pending = bytearray()
        self.finished = False

    def line(self):
        deadline = time.monotonic() + self.timeout
        while b'\n' not in self.pending:
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not self.selector.select(remaining):
                raise TimeoutError('JSONL response deadline exceeded')
            chunk = os.read(self.process.stdout.fileno(), 65536)
            if not chunk:
                raise EOFError('mesh-cli closed stdout before a complete response')
            self.pending.extend(chunk)
        split = self.pending.index(b'\n') + 1
        line = bytes(self.pending[:split])
        del self.pending[:split]
        return line

    def trace(self, encoded, label):
        lines, decoded, elapsed = [], [], []
        begin = time.perf_counter_ns()
        for q in encoded:
            start = time.perf_counter_ns()
            self.process.stdin.write(q)
            self.process.stdin.flush()
            line = self.line()
            decoded.append(json.loads(line))
            elapsed.append(time.perf_counter_ns() - start)
            lines.append(line)
        wall = time.perf_counter_ns() - begin
        # Hashing, file writes, assertions and RSS sampling stay outside timers.
        wire = b''.join(lines)
        (self.folder / f'{label}.requests.jsonl').write_bytes(b''.join(encoded))
        (self.folder / f'{label}.responses.jsonl').write_bytes(wire)
        for index, response in enumerate(decoded):
            if response.get('ok') is not True:
                raise AssertionError(f'{label} request {index} rejected: {response}')
        row = dict(label=label, request_ns=elapsed, request_sum_ns=sum(elapsed),
            trace_wall_ns=wall, response_sha256=digest(wire), response_bytes=len(wire),
            per_response_sha256=[digest(line) for line in lines], rss_kib=rss_kib(self.process.pid))
        return row, lines

    def finish(self):
        if self.finished:
            return
        self.process.stdin.close()
        deadline = time.monotonic() + self.timeout
        timed_out = False
        while True:
            pid, status, usage = os.wait4(self.process.pid, os.WNOHANG)
            if pid:
                break
            if time.monotonic() >= deadline:
                self.process.kill()
                pid, status, usage = os.wait4(self.process.pid, 0)
                timed_out = True
                break
            time.sleep(0.01)
        self.process.returncode = os.waitstatus_to_exitcode(status)
        self.finished = True
        self.selector.close()
        extra = bytes(self.pending) + self.process.stdout.read()
        self.process.stdout.close()
        self.stderr.close()
        if timed_out:
            raise TimeoutError('mesh-cli did not exit after EOF')
        if extra:
            raise AssertionError('unexpected extra stdout after the trace')
        if self.process.returncode:
            raise AssertionError(f'mesh-cli exit {self.process.returncode}')
        return peak_rss(usage)

    def abort(self):
        if not self.finished:
            try:
                self.process.kill()
            except ProcessLookupError:
                pass
            _, status, _ = os.wait4(self.process.pid, 0)
            self.process.returncode = os.waitstatus_to_exitcode(status)
            self.finished = True
            self.selector.close()
            self.process.stdin.close()
            self.process.stdout.close()
            self.stderr.close()


def run_sample(binary, folder, encoded, warm, repeats, timeout):
    folder.mkdir()
    session = Session(binary, folder, timeout)
    try:
        warmup = session.trace(encoded, 'warmup')[0] if warm else None
        rows, wires = [], []
        for repeat in range(repeats if warm else 1):
            row, wire = session.trace(encoded, f'measured-{repeat}')
            rows.append(row)
            wires.append(wire)
        peak = session.finish()
        return dict(warmup=warmup, measured=rows, process_peak_rss=peak), wires
    except BaseException:
        session.abort()
        raise


def compare_wire(expected, actual, detail):
    for wire in actual:
        if detail not in expected:
            expected[detail] = wire
        if wire != expected[detail]:
            raise AssertionError(f'raw {detail} responses differ between matched runs')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline', type=Path, required=True)
    parser.add_argument('--candidate', type=Path, required=True)
    parser.add_argument('--requests', type=Path, default=FIXTURE)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--pairs', type=int, default=4)
    parser.add_argument('--warm-repeats', type=int, default=3)
    parser.add_argument('--timeout', type=float, default=120)
    parser.add_argument('--build-settings-json', type=Path, required=True,
        help='shared recorded toolchain/release env/locked build settings for both executables')
    args = parser.parse_args()
    if args.pairs < 2 or args.warm_repeats < 1 or args.timeout <= 0:
        parser.error('need at least two alternating pairs, one warm repeat and positive timeout')
    if not hasattr(os, 'wait4'):
        parser.error('per-process RSS requires Unix wait4')
    if any(os.environ.get(name) for name in ('MESH_STAGE_TIMING', 'MESH_ASSET_LOAD_TIMING')):
        parser.error('clear runtime stage timing variables for matched replay')
    binaries = {name: getattr(args, name).resolve() for name in ['baseline', 'candidate']}
    for binary in binaries.values():
        if not binary.is_file() or not os.access(binary, os.X_OK):
            parser.error(f'not an executable: {binary}')
    source, _ = requests(args.requests, 'full')
    settings = json.loads(args.build_settings_json.read_text())
    if settings.get('profile') != 'release' or settings.get('locked') is not True:
        parser.error('shared build settings must declare profile=release and locked=true')
    args.out.mkdir(parents=True, exist_ok=False)
    (args.out / 'trace.requests.jsonl').write_bytes(source)
    report = dict(status='running', executor='explicit-reference', platform=platform.platform(),
        script_sha256=digest(Path(__file__).read_bytes()), fixture_sha256=digest(source),
        binaries={name: dict(path=str(path), sha256=digest(path.read_bytes()), bytes=path.stat().st_size)
                  for name, path in binaries.items()}, build_settings=settings,
        build_settings_sha256=digest(args.build_settings_json.read_bytes()),
        scope='six read-only retained ordinary discovery requests; transport, execution and JSON decode; no modeling or GPU claim',
        method='fresh process per binary/pair/mode; cold first request includes startup; warm has one unmeasured identical trace; raw hashing/file IO/RSS excluded from request timers; AB/BA order alternates',
        pairs=args.pairs, warm_repeats=args.warm_repeats, samples=[])
    expected = {}
    try:
        for detail in ['full', 'compact']:
            _, encoded = requests(args.requests, detail)
            for mode in ['cold', 'warm']:
                for pair in range(args.pairs):
                    for name in alternating(pair):
                        folder = args.out / f'{detail}-{mode}-{pair}-{name}'
                        result, wires = run_sample(binaries[name], folder, encoded,
                            mode == 'warm', args.warm_repeats, args.timeout)
                        compare_wire(expected, wires, detail)
                        report['samples'].append(dict(detail=detail, mode=mode,
                            pair=pair, binary=name, execution_order=alternating(pair), **result))
        summary = {}
        for detail in ['full', 'compact']:
            for mode in ['cold', 'warm']:
                summary[f'{detail}_{mode}'] = {}
                for name in binaries:
                    rows = [s for s in report['samples'] if (s['detail'], s['mode'], s['binary']) == (detail, mode, name)]
                    summary[f'{detail}_{mode}'][name] = dict(
                        median_request_sum_ns=statistics.median(v['request_sum_ns'] for s in rows for v in s['measured']),
                        median_peak_rss_kib=statistics.median(s['process_peak_rss']['kib'] for s in rows),
                        peak_rss_kib=[s['process_peak_rss']['kib'] for s in rows])
        report.update(status='passed_raw_wire_equality', summary=summary,
            expected_trace_sha256={detail: digest(b''.join(lines)) for detail, lines in expected.items()},
            memory_acceptance='raw and peak RSS recorded; no implicit memory threshold or tolerance relaxation')
    except BaseException as error:
        report.update(status='failed', error=repr(error))
        raise
    finally:
        (args.out / 'report.json').write_text(json.dumps(report, indent=2) + '\n')
    print(args.out / 'report.json')


if __name__ == '__main__':
    main()
