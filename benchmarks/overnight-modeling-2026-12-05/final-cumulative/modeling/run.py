#!/usr/bin/env python3
"""Small final modeling smoke; existing independent oracles, never a benchmark.

Run from any directory:
  python3 benchmarks/overnight-modeling-2026-12-05/final-cumulative/modeling/run.py \
    --binary /absolute/final/mesh-cli --out /fresh/output/directory

Each oracle runs reference and Metal itself. All remaining cases run after a
failure. No report field is normalized or dropped. Float reports compare bits;
UV/color corner bit proofs also execute inside the original independent oracles.
"""
import argparse
import hashlib
import json
import struct
import subprocess
import sys
from pathlib import Path

D = Path(__file__).resolve().parent
ROOT = D.parents[3]
MANIFEST = D / 'final-modeling-smoke-plan.json'


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def difference(expected, actual, pointer='$'):
    """Return the first exact mismatch, including signed-zero float bits."""
    if type(expected) is not type(actual):
        return f'{pointer}: type {type(expected).__name__} != {type(actual).__name__}'
    if isinstance(expected, dict):
        if expected.keys() != actual.keys():
            return f'{pointer}: key mismatch missing={sorted(expected.keys()-actual.keys())} extra={sorted(actual.keys()-expected.keys())}'
        for key in sorted(expected):
            mismatch = difference(expected[key], actual[key], pointer + '/' + key.replace('~', '~0').replace('/', '~1'))
            if mismatch:
                return mismatch
    elif isinstance(expected, list):
        if len(expected) != len(actual):
            return f'{pointer}: list length {len(expected)} != {len(actual)}'
        for i, (left, right) in enumerate(zip(expected, actual)):
            mismatch = difference(left, right, f'{pointer}/{i}')
            if mismatch:
                return mismatch
    elif isinstance(expected, float):
        if struct.pack('>d', expected) != struct.pack('>d', actual):
            return f'{pointer}: float bits {expected!r} != {actual!r}'
    elif expected != actual:
        return f'{pointer}: {expected!r} != {actual!r}'
    return None


def run(args):
    binary = args.binary.resolve()
    if not binary.is_file():
        raise SystemExit(f'not a binary file: {binary}')
    plan = json.loads(MANIFEST.read_text())
    selected = list(dict.fromkeys(args.case or [row['name'] for row in plan['cases']]))
    unknown = sorted(set(selected) - {row['name'] for row in plan['cases']})
    if unknown:
        raise SystemExit(f'unknown cases: {unknown}')
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    summary = dict(binary=str(binary), binary_sha256=digest(binary), python=sys.version, driver_sha256=digest(Path(__file__)),
                   plan_sha256=digest(MANIFEST), performance_measurement=False,
                   normalization='none; exact full report comparison including float bits',
                   required_executors=['explicit-reference', 'Metal'], requested_cases=selected, complete=False, cases=[], ok=False)
    for case in plan['cases']:
        if case['name'] not in selected:
            continue
        folder = out / case['name']
        folder.mkdir()
        report = folder / 'report.json'
        command = [sys.executable, str(ROOT / case['script']), '--binary', str(binary),
                   '--out', str(report), *[str(ROOT / x) if x.startswith(('artifacts/', 'benchmarks/')) else x for x in case['args']]]
        row = dict(name=case['name'], command=command, expected_controls=case['controls'],
                   retained_evidence=case['evidence'], report=str(report), ok=False)
        try:
            # Pinned evidence and original oracle code cannot silently drift.
            for relative, expected in case['inputs_sha256'].items():
                actual = digest(ROOT / relative)
                if actual != expected:
                    raise AssertionError(f'frozen input changed: {relative}: {actual} != {expected}')
            result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True,
                                    timeout=args.case_timeout, check=False)
            (folder / 'stdout.txt').write_text(result.stdout)
            (folder / 'stderr.txt').write_text(result.stderr)
            row['returncode'] = result.returncode
            if result.returncode:
                raise AssertionError(f'oracle failed (exit {result.returncode}); see stderr.txt; both-executor completion not claimed')
            expected = json.loads((ROOT / case['evidence']).read_text())
            actual = json.loads(report.read_text())
            mismatch = difference(expected, actual)
            if mismatch:
                raise AssertionError(mismatch)
            row.update(ok=True, report_sha256=digest(report), evidence_sha256=digest(ROOT / case['evidence']),
                       outcome='both independent executor oracles passed; entire retained report matches exactly')
        except Exception as error:
            row.update(outcome='failed; independent remaining cases continue', error=f'{type(error).__name__}: {error}')
        summary['cases'].append(row)
        summary['complete'] = len(summary['cases']) == len(selected)
        summary['ok'] = summary['complete'] and all(row['ok'] for row in summary['cases'])
        (out / 'summary.json').write_text(json.dumps(summary, indent=2) + '\n')
        print(f"{case['name']}: {'PASS' if row['ok'] else 'FAIL'}", flush=True)
    summary['complete'] = len(summary['cases']) == len(selected)
    summary['ok'] = summary['complete'] and bool(summary['cases']) and all(row['ok'] for row in summary['cases'])
    (out / 'summary.json').write_text(json.dumps(summary, indent=2) + '\n')
    return 0 if summary['ok'] else 1


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--case', action='append', help='Optional named subset; default runs all six cases.')
    parser.add_argument('--case-timeout', type=float, default=120, help='Per-oracle hang watchdog, not a performance measurement.')
    options = parser.parse_args()
    if options.case_timeout <= 0:
        parser.error('--case-timeout must be positive')
    raise SystemExit(run(options))
