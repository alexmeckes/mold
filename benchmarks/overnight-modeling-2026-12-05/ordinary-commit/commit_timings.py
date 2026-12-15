"""Time preparation and publication separately on the full editable hatch bead."""
import argparse
import hashlib
import json
import statistics
import sys
import time
from pathlib import Path

root = Path.cwd()
sys.path[:0] = [str(root / 'sdk/python'), str(root / 'benchmarks/overnight-modeling-2026-12-05')]
from mesh_kernel import Client
from measure_hatch_bead import measure

def sha(value):
    data = json.dumps(value, sort_keys=True, separators=(',', ':')).encode()
    return hashlib.sha256(data).hexdigest()

def main(args):
    args.out.mkdir(parents=True, exist_ok=False)
    bins = [args.baseline.resolve(), args.candidate.resolve()]
    prog = root / 'docs/examples/edge-path-sweep/program.json'
    src = (args.out / 'source.native.json').resolve()
    saved = (args.out / 'edited.native.json').resolve()
    with Client(bins[0], reference=True) as client:
        client.apply([dict(command='define_program', program=json.loads(prog.read_bytes()))], request_id='hatch')
        _, initial = measure(client, 2.4, .04)
        client.call(dict(command='save_current', path=str(src)))

    operations = [dict(command='set_parameters', values=dict(width=2.7, bead_radius=.05))]
    executors = {}
    for reference in (True, False):
        expected = {}
        timings = {stage: [[], []] for stage in ('prepare', 'commit', 'combined')}
        for pair in range(-1, args.pairs):
            for side in ([0, 1] if pair % 2 == 0 else [1, 0]):
                with Client(bins[side], reference=reference) as client:
                    backend = client.call(dict(command='capabilities'))['backend']
                    client.call(dict(command='load', path=str(src), expected_revision=0))
                    old = client.call(dict(command='get_mesh'))['mesh']
                    start = time.perf_counter_ns()
                    prep = client.prepare(operations, request_id='bead-edit', detail='compact')
                    mid = time.perf_counter_ns()
                    receipt = prep.commit()
                    stop = time.perf_counter_ns()
                    if pair >= 0:
                        for stage, ns in [('prepare',mid-start), ('commit',stop-mid), ('combined',stop-start)]:
                            timings[stage][side].append(ns / 1e6)
                    mesh, physical = measure(client, 2.7, .05)
                    assert old != mesh
                    replay = client.apply(operations, request_id='bead-edit', detail='compact')
                    assert replay['receipt']['replayed']
                    client.call(dict(command='save', path=str(saved)))
                    # The first token field is a fresh session nonce. Preserve the
                    # embedded document identity, base revision and sequence number.
                    namespace, doc, rev, seq = prep.token.rsplit(':', 3)
                    assert namespace and int(rev) == prep.result['base_revision'] and int(seq) == 0
                    normalized = dict(prep.result, token=f'{doc}:{rev}:{seq}')
                    values = dict(prepare=sha(normalized), receipt=sha(receipt), replay=sha(replay),
                                  mesh=sha(mesh), source_mesh=sha(old), native=hashlib.sha256(saved.read_bytes()).hexdigest())
                    if not expected: expected = values
                    assert expected == values, (side, pair, values, expected)
        executors[backend] = dict(milliseconds=timings, median_ms={name:list(map(statistics.median, v)) for name,v in timings.items()},
                                  unchanged=expected, physical=physical)
    report=dict(scope='Warm CLI prepare+compact commit through SDK decoding, only the process nonce normalized in the prepared token; complete physical and native/replay checks outside timing.',
                warmup_pairs=1, measured_pairs=args.pairs, initial=initial, executors=executors,
                release_sha256=[hashlib.sha256(b.read_bytes()).hexdigest() for b in bins],
                program_sha256=hashlib.sha256(prog.read_bytes()).hexdigest(), source_sha256=hashlib.sha256(src.read_bytes()).hexdigest())
    (args.out/'summary.json').write_text(json.dumps(report,indent=2)+'\n')

if __name__ == '__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ('baseline','candidate','out'): parser.add_argument('--'+name, type=Path, required=True)
    parser.add_argument('--pairs',type=int,default=9)
    main(parser.parse_args())
