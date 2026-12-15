"""Replay the four-hole plate's recorded resize, inspect, rays and overlap rejection."""
import argparse
import hashlib
import json
import platform
import statistics
import sys
from pathlib import Path

sys.path.insert(0, str(Path.cwd() / 'scripts'))
from benchmark_deep_runtime import WireSession

fixture = Path("artifacts/mounting-plate")
requests = (fixture / 'commands.jsonl').read_text().splitlines(keepends=True)
expected = json.loads((fixture / 'report.json').read_text())['evidence']['resized_profile_regenerated']


def digest(path):
    hasher = hashlib.sha256()
    with path.open('rb') as contents:
        for block in iter(lambda: contents.read(1024*1024), b''):
            hasher.update(block)
    return hasher.hexdigest()


def native_signature(path, index, native_proofs):
    # The release adds operation capabilities to its ordered native header.
    # Compare every other signed field and enforce an append-only capability list.
    envelope = json.loads(path.read_bytes())
    capabilities = envelope['payload'].pop('capabilities')
    envelope.pop('checksum')
    signature = hashlib.sha256(json.dumps(envelope,sort_keys=True,separators=(',',':')).encode()).hexdigest()
    release = str(index)
    identity = dict(native_sha256=digest(path), capabilities=capabilities, common_content_sha256=signature)
    assert native_proofs.setdefault(release, identity) == identity
    if '0' in native_proofs and '1' in native_proofs:
        old = native_proofs['0']['capabilities']
        assert native_proofs['1']['capabilities'][:len(old)] == old
        assert native_proofs['0']['common_content_sha256'] == native_proofs['1']['common_content_sha256']
    return signature


def exercise(session, seed, checkpoint, comparable, index, native_proofs):
    session.query(dict(command='load', expected_revision=0, path=str(seed)))
    # Identical untimed full geometry read on the same source/native identity.
    session.encoded(requests[2])
    _, elapsed = session.encoded(requests[10])
    def record(key):
        sha = hashlib.sha256(session.last_wire).hexdigest()
        assert comparable.setdefault(key, sha) == sha, key
    record('resized_receipt')
    state, _ = session.encoded(requests[11])
    record('inspect')
    mesh = state['mesh']
    for k, value in expected['topology'].items():
        assert mesh[k] == value, (k, mesh[k], value)
    assert abs(mesh['signed_volume'] - expected['analytic_volume']) < 2e-4
    assert mesh['bounds'] == expected['bounds']
    for i in range(12, 18):
        query, _ = session.encoded(requests[i])
        record(f'witness_{i+1}')
        if i < 16:
            assert query['hit'] is None
        elif i == 16:
            assert abs(query['hit']['point'][2] - 1.2) < 1e-5
        else:
            assert abs(query['hit']['distance'] - expected['expected_wall_distance']) < 2e-5
    session.query(dict(command='get_mesh'))
    record('final_mesh')
    try:
        session.encoded(requests[20])
    except RuntimeError:
        error = json.loads(session.last_wire)
        assert not error['ok'] and error['diagnostic']['step'] == 'sketch'
    else:
        raise AssertionError('overlapping holes accepted')
    record('overlap_rejection')
    session.query(dict(command='get_mesh'))
    record('final_mesh')
    session.query(dict(command='save', path=str(checkpoint)))
    sha = native_signature(checkpoint, index, native_proofs)
    # The normal reader independently verifies the saved checksum and complete history.
    session.query(dict(command='load',expected_revision=state['revision'],path=str(checkpoint),detail='compact'))
    session.query(dict(command='get_mesh'))
    record('final_mesh')
    assert comparable.setdefault('checkpoint',sha) == sha
    return elapsed


def run(args):
    args.out.mkdir(parents=True, exist_ok=False)
    responses = args.out/'responses'
    responses.mkdir()
    seed = (args.out/'source.native.json').resolve()
    binaries = [args.baseline.resolve(), args.candidate.resolve()]
    medians = [[], []]
    equality = {}
    native_proofs = {}
    with (args.out/'stderr.log').open('w') as stderr, (args.out/'protocol.jsonl').open('w') as protocol:
        setup = WireSession(binaries[0], stderr, protocol, responses)
        try:
            setup.encoded(requests[1])
            setup.query(dict(command='save',path=str(seed)))
        finally:
            setup.close()
        for pair in range(args.pairs+1):
            for index in ([0,1] if pair%2==0 else [1,0]):
                session = WireSession(binaries[index],stderr,protocol,responses)
                try:
                    elapsed = exercise(session,seed,(args.out/'edited.native.json').resolve(),equality,index,native_proofs)
                finally:
                    session.close()
                if pair:
                    medians[index].append(elapsed)
    result = dict(scope='Reference JSONL resize elapsed through complete receipt decoding. Fresh loaded processes; same full geometry read before resize.',platform=platform.platform(),
                  warmups=1,alternating_pairs=args.pairs,binary_sha256=[digest(p) for p in binaries],
                  commands_sha256=digest(fixture/'commands.jsonl'),driver_sha256=digest(Path(__file__)),
                  source_sha256=digest(seed),milliseconds=medians,median_ms=[statistics.median(v) for v in medians],
                  exact_receipt_mesh_reads_rejection_and_canonical_checkpoint=equality,native_proofs=native_proofs,
                  topology=expected['topology'],analytic_volume=expected['analytic_volume'])
    (args.out/'summary.json').write_text(json.dumps(result,indent=2)+'\n')


if __name__=='__main__':
    p=argparse.ArgumentParser()
    for name in ('baseline','candidate','out'):
        p.add_argument('--'+name,type=Path,required=True)
    p.add_argument('--pairs',type=int,default=6)
    args=p.parse_args()
    if args.pairs < 1: p.error('at least one pair required')
    run(args)
