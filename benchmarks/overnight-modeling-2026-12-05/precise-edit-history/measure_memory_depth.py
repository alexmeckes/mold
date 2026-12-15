"""Measure reference process RSS at two real precise shell edit history depths."""
import argparse
import hashlib
import json
import re
import statistics
import sys
from pathlib import Path

BENCH = Path.cwd() / 'benchmarks/overnight-modeling-2026-12-05'
sys.path[:0] = [str(BENCH / 'native-ledger'), str(BENCH / 'precise-authoring')]
from measure_memory import protocol
from shell_edits import measure

def run(args):
    out = args.out
    out.mkdir(parents=True, exist_ok=False)
    binaries = [args.baseline.resolve(), args.candidate.resolve()]
    fixture = Path('docs/examples/precise-feature-stack.jsonl')
    prefix = [json.loads(s) for s in fixture.read_text().splitlines()[:3]]
    records = {}
    for count in (4, 32):
        rows = list(prefix)
        for step in range(count):
            thickness = .12 if step % 2 == 0 else .1
            rows.append(dict(command='precise_apply', expected_revision=1+step, request_id=f'edit-{step}',
                             commands=[dict(command='precise_feature_stack', action=dict(
                                 action='edit_shell', name='shell', thickness=thickness))]))
            rows.append(dict(command='precise_get_mesh'))
        peaks = [[], []]
        control = None
        for pair in range(args.pairs):
            for side in ([0, 1] if pair % 2 == 0 else [1, 0]):
                _, responses, trace = protocol(binaries[side], rows, timed=True)
                # A new precise session receives a random document identity.
                identity = responses[1]['result'].pop('document_id')
                assert re.fullmatch(r'[0-9a-f]{32}', identity)
                digest = hashlib.sha256(json.dumps(responses, sort_keys=True,
                    separators=(',', ':')).encode()).hexdigest()
                if control is None:
                    control = digest
                assert control == digest
                for step, response in enumerate(responses[len(prefix)+1::2]):
                    measure(response['result']['mesh'], .12 if step % 2 == 0 else .1)
                match = re.search(r'(\d+)\s+maximum resident set size', trace)
                assert match, trace
                peaks[side].append(int(match.group(1)))
        records[count] = dict(response_sha256=control, rss_bytes=peaks,
                              median_rss_bytes=[statistics.median(v) for v in peaks])
    (out/'summary.json').write_text(json.dumps(dict(
        scope='Fresh reference CLI process, frozen sheet/precise-stack seed and alternating shell thickness edits. Only the new session document ID is normalized. All receipts and mesh responses matched with physical bounds checked.',
        pairs=args.pairs, release_sha256=[hashlib.sha256(p.read_bytes()).hexdigest() for p in binaries],
        fixture_sha256=hashlib.sha256(fixture.read_bytes()).hexdigest(), history_depths=records), indent=2)+'\n')

if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    for name in ('baseline', 'candidate', 'out'):
        p.add_argument('--'+name, type=Path, required=True)
    p.add_argument('--pairs', type=int, default=5)
    run(p.parse_args())
