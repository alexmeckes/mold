#!/usr/bin/env python3
"""Compare one-module placement edits on identical native inputs and policies.

CPU reference sessions; setup, load, hashing and correctness queries are outside
warm timings. Load and first preview latency are reported separately. Timed calls
include JSONL transport, execution and response decoding.
"""
import argparse
import copy
import hashlib
import json
from pathlib import Path
import platform
import statistics
import subprocess

from benchmark_asset_runtime import setup
from benchmark_mesh_processing import ROOT, Session, digest


def save(path, value):
    path.write_text(json.dumps(value, indent=2) + '\n')


def file_hash(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def hierarchy(session, revision):
    return session.query(dict(command='asset_inspect_subassemblies',
                              expected_revision=revision))


def parts(session, names):
    result = {}
    for name in names:
        value = session.query(dict(command='asset_get_mesh', part=name))
        value.pop('revision')  # Outer asset revision, not source document revision.
        result[name] = value
    return result


def paths(output):
    return {json.dumps(node['path'], sort_keys=True): node
            for node in output['resolved']['nodes']}


def check_move(before, after, expected_leaves):
    assert before['part_sources'] == after['part_sources']
    assert before['resolved']['assembly']['parts'] == after['resolved']['assembly']['parts']
    assert len(after['resolved']['assembly']['instances']) == expected_leaves
    old, new = paths(before), paths(after)
    assert old.keys() == new.keys()
    affected = []
    for key, node in new.items():
        root = node['path'][0]
        if root == dict(kind='named', name='service'):
            assert node['world_frame'] != old[key]['world_frame']
            affected.append(key)
        else:
            assert digest(node) == digest(old[key]), ('unrelated hierarchy node changed', key)
    # Service root + nested hatch group + ten leaves.
    assert len(affected) == 12, len(affected)
    return dict(changed_nodes=len(affected), unchanged_nodes=len(old)-len(affected),
                source_identities_exact=True, source_meshes_and_attributes_exact=True,
                unrelated_nodes_exact=True)


def rss_kib(session):
    return int(subprocess.check_output(
        ['ps', '-p', str(session.process.pid), '-o', 'rss='], text=True).strip())


def run_case(binaries, out, case, repeats):
    checkpoint = out / f'{case}.native.json'
    with (out / f'{case}-setup.stderr').open('w') as log:
        source = Session(binaries[0], log)
        try:
            meta = setup(source, case, checkpoint)
        finally:
            source.close()
    spec = json.loads((ROOT / 'docs/examples/subassemblies/wall.json').read_text())
    commands = [dict(command='set_group_instances', instances=spec['edited_group_instances'])]
    preview = dict(command='asset_preview', expected_revision=1, commands=commands)
    apply = dict(command='asset_apply', expected_revision=1, request_id='move-service', commands=commands)
    sessions, logs, revisions = [], [], []
    row = dict(case=case, modules=meta['modules'], leaves=meta['baseline_leaves'],
               checkpoint_sha256=file_hash(checkpoint), operations=[])
    try:
        load_ms, before, source_parts = [], [], []
        for index, binary in enumerate(binaries):
            log = (out / f'{case}-{index}.stderr').open('w')
            logs.append(log)
            session = Session(binary, log)
            sessions.append(session)
            session.query(dict(command='asset_begin', expected_revision=0))
            _, ms = session.encoded(json.dumps(dict(command='asset_load', expected_revision=0,
                                                     path=str(checkpoint))) + '\n')
            load_ms.append(ms)
            revisions.append(1)
        # Cold apply is measured before inspection, then reload restores a cold
        # document for the first-preview measurement. Load cost stays visible.
        cold_apply_results, cold_apply_ms, reload_ms = [], [], []
        for session in sessions:
            result, ms = session.encoded(json.dumps(apply) + '\n')
            assert not result['receipt']['parts']
            cold_apply_results.append(result)
            cold_apply_ms.append(ms)
            _, ms = session.encoded(json.dumps(dict(command='asset_load', expected_revision=2,
                                                     path=str(checkpoint))) + '\n')
            reload_ms.append(ms)
        assert all(digest(result) == digest(cold_apply_results[0]) for result in cold_apply_results)
        row.update(first_apply_ms=cold_apply_ms, reload_after_first_apply_ms=reload_ms,
                   first_apply_result_hash=digest(cold_apply_results[0]))
        # First preview precedes any inspection that could populate runtime caches.
        cold_results, cold_ms = [], []
        for session in sessions:
            result, ms = session.encoded(json.dumps(preview) + '\n')
            assert result['valid'], result
            cold_results.append(result)
            cold_ms.append(ms)
        assert all(digest(result) == digest(cold_results[0]) for result in cold_results)
        row.update(load_ms=load_ms, first_preview_ms=cold_ms,
                   first_preview_result_hash=digest(cold_results[0]))
        for session in sessions:
            before.append(hierarchy(session, 1))
            source_parts.append(parts(session, before[-1]['part_sources']))
        assert all(digest(value) == digest(before[0]) for value in before)
        assert all(digest(value) == digest(source_parts[0]) for value in source_parts)
        save(out / f'{case}-before-hierarchy.json', before[0])
        save(out / f'{case}-source-parts.json', source_parts[0])
        row['source_parts_hash'] = digest(source_parts[0])
        row['move_checks'] = check_move(before[0], cold_results[0]['changes']['subassemblies'], meta['baseline_leaves'])

        for operation, request in [('preview', preview), ('apply', apply)]:
            samples = [[] for _ in sessions]
            expected_result = None
            expected_native = None
            for repeat in range(repeats + 1):
                order = list(range(len(sessions)))
                if repeat % 2:
                    order.reverse()
                for index in order:
                    session = sessions[index]
                    if operation == 'apply':
                        session.query(dict(command='asset_load', expected_revision=revisions[index],
                                           path=str(checkpoint)))
                        revisions[index] = 1
                        # Warm current preparation equally with the same untimed query.
                        hierarchy(session, 1)
                    result, ms = session.encoded(json.dumps(request) + '\n')
                    if repeat:
                        samples[index].append(ms)
                    if expected_result is None:
                        expected_result = result
                    assert digest(result) == digest(expected_result), (case, operation, 'result mismatch')
                    if operation == 'preview':
                        assert result['valid']
                    else:
                        revisions[index] = 2
                        assert not result['receipt']['parts'], result
                        after = hierarchy(session, 2)
                        check_move(before[index], after, meta['baseline_leaves'])
                        native = out / f'{case}-after.native.json'
                        session.query(dict(command='asset_save', path=str(native)))
                        blob = native.read_bytes()
                        if expected_native is None:
                            expected_native = blob
                        assert blob == expected_native, 'native bytes differ'
            medians = [statistics.median(values) for values in samples]
            entry = dict(operation=operation, milliseconds=samples, median_ms=medians,
                         speedup=medians[0]/medians[1] if len(medians)==2 else None,
                         exact_result_match=True, result_hash=digest(expected_result),
                         request_hash=digest(request), native_sha256=(
                             hashlib.sha256(expected_native).hexdigest() if expected_native else None))
            row['operations'].append(entry)
            print(json.dumps(dict(case=case, **entry)), flush=True)
            if operation == 'preview':
                for session in sessions:
                    native = out / f'{case}-preview-state.native.json'
                    session.query(dict(command='asset_save', path=str(native)))
                    assert native.read_bytes() == checkpoint.read_bytes()
                row['preview_source_checkpoint_exact'] = True

        # One real edit sequence checks history/recovery and observes retained RSS.
        histories, memory = [], []
        for index, session in enumerate(sessions):
            assert digest(parts(session, source_parts[index])) == digest(source_parts[index])
            memory_row = dict(after_first_edit_kib=rss_kib(session))
            for step in range(8):
                edit = copy.deepcopy(commands)
                edit[0]['instances'][0]['placement']['offset']['translation'][1] = 0.30 + step * 0.02
                result = session.query(dict(command='asset_apply', expected_revision=revisions[index],
                                             request_id=f'sequence-{step}', commands=edit))
                assert not result['receipt']['parts']
                revisions[index] += 1
            memory_row['after_nine_edits_kib'] = rss_kib(session)
            memory.append(memory_row)
            final = hierarchy(session, revisions[index])
            check_move(before[index], final, meta['baseline_leaves'])
            assert digest(parts(session, source_parts[index])) == digest(source_parts[index])
            native = out / f'{case}-history-{index}.native.json'
            session.query(dict(command='asset_save', path=str(native)))
            payload = json.loads(native.read_text())['payload']
            original = json.loads(checkpoint.read_text())['payload']
            assert digest(payload['documents']) == digest(original['documents'])
            histories.append(native.read_bytes())
            session.query(dict(command='asset_undo', expected_revision=revisions[index]))
            revisions[index] += 1
            session.query(dict(command='asset_redo', expected_revision=revisions[index]))
            revisions[index] += 1
            restored = hierarchy(session, revisions[index])
            assert digest(restored['resolved']) == digest(final['resolved'])
            session.query(dict(command='asset_load', expected_revision=revisions[index], path=str(native)))
            revisions[index] = payload['revision']
            assert digest(hierarchy(session, revisions[index])) == digest(final)
        assert all(blob == histories[0] for blob in histories)
        row.update(history_native_sha256=hashlib.sha256(histories[0]).hexdigest(),
                   source_native_documents_exact=True, undo_redo_native=True,
                   rss_observations_kib=memory,
                   rss_scope='Live process RSS observations, not peak or isolated cache allocation measurements')
        return row
    finally:
        for session in sessions:
            session.close()
        for log in logs:
            log.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline', type=Path, required=True)
    parser.add_argument('--candidate', type=Path)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--repeats', type=int, default=3)
    parser.add_argument('--case', choices=['hatch_3', 'hatch_61'], action='append', dest='cases')
    args = parser.parse_args()
    assert 1 <= args.repeats <= 9
    out = args.out.resolve()
    assert out.is_relative_to((ROOT/'artifacts/local').resolve())
    out.mkdir(parents=True, exist_ok=False)
    binaries = [args.baseline.resolve()] + ([args.candidate.resolve()] if args.candidate else [])
    report = dict(status='running', platform=platform.platform(), repeats=args.repeats, warmups=1,
                  scope=__doc__, order='alternating; first preview and load reported separately',
                  driver_sha256=file_hash(Path(__file__)),
                  binaries=[dict(path=str(binary), sha256=file_hash(binary)) for binary in binaries], cases=[])
    try:
        for case in args.cases or ['hatch_3', 'hatch_61']:
            report['cases'].append(run_case(binaries, out, case, args.repeats))
            save(out/'summary.json', report)
        report['status'] = 'pass'
    except Exception as error:
        report.update(status='fail', error=str(error))
        raise
    finally:
        save(out/'summary.json', report)
    print(json.dumps(dict(status=report['status'], out=str(out))))


if __name__ == '__main__':
    main()
