#!/usr/bin/env python3
"""Paired CPU spacing/count edits on shared native inputs with exact outputs.

Warm medians exclude setup, checkpoint load, hashing and inspection; transport,
execution and JSON decoding are timed. Cold calls and load are recorded separately.
"""
import argparse
import copy
import json
from pathlib import Path
import platform
import statistics

from benchmark_incremental_placement import file_hash, hierarchy, parts, paths, save
from benchmark_mesh_processing import ROOT, Session, digest


def fixture(session, checkpoint):
    spec = json.loads((ROOT/'docs/examples/subassemblies/wall.json').read_text())
    literal = lambda value: dict(kind='literal', value=value)
    reference = lambda name: dict(kind='reference', name=name)
    definition = spec['parametric']
    definition['parameters'].update(row_spacing=dict(value=4, min=3, max=6),
                                    row_count=dict(value=6, min=0, max=9))
    definition['derived']['row_step'] = dict(kind='multiply', left=reference('row_spacing'),
                                            right=literal(1))
    spec['group_patterns'][0]['pattern'] = dict(
        kind='grid', counts=[reference('row_count'), literal(10)],
        spacing=[[reference('row_step'), literal(0), literal(0)],
                 [literal(0), literal(3), literal(0)]])
    session.query(dict(command='asset_begin', expected_revision=0))
    commands = [dict(command='define_part', **part) for part in spec['parts']]
    commands += [dict(command='set_instances', instances=spec['instances']),
                 dict(command='set_patterns', patterns=spec['patterns']),
                 dict(command='set_parametric', definition=definition),
                 dict(command='set_groups', groups=spec['groups']),
                 dict(command='set_group_instances', instances=spec['group_instances']),
                 dict(command='set_group_patterns', patterns=spec['group_patterns'])]
    session.query(dict(command='asset_apply', expected_revision=0,
                       request_id='parameter-benchmark-source', commands=commands))
    session.query(dict(command='asset_save', path=str(checkpoint)))
    return spec


def check_geometry(before, after, rows, spacing):
    assert digest(before['part_sources']) == digest(after['part_sources'])
    assert digest(before['resolved']['assembly']['parts']) == digest(after['resolved']['assembly']['parts'])
    assert len(after['resolved']['assembly']['instances']) == (rows*10+1)*10+1
    assert len(after['resolved']['nodes']) == (rows*10+1)*12+1
    old, new = paths(before), paths(after)
    changed = unchanged = 0
    for key in old.keys() & new.keys():
        if digest(old[key]) == digest(new[key]):
            unchanged += 1
        else:
            changed += 1
            assert new[key]['path'][0]['kind'] == 'pattern_member'
            assert new[key]['path'][0]['pattern'] == 'row'
    for node in after['resolved']['nodes']:
        root = node['path'][0]
        if root['kind'] != 'pattern_member':
            assert digest(node) == digest(old[json.dumps(node['path'], sort_keys=True)])
        elif len(node['path']) == 1:
            assert root['pattern'] == 'row'
            i, j = root['index']
            assert node['world_frame']['translation'] == [-4+i*spacing, j*3, 0]
    return dict(changed_existing_nodes=changed, unchanged_nodes=unchanged,
                added_nodes=len(new.keys()-old.keys()), removed_nodes=len(old.keys()-new.keys()),
                source_meshes_attributes_and_identities_exact=True,
                unrelated_service_and_wall_exact=True, row_origins_independently_checked=True)


def load(session, checkpoint, revision):
    return session.encoded(json.dumps(dict(command='asset_load', expected_revision=revision,
                                           path=str(checkpoint)))+'\n')[1]


def run_stage(sessions, revisions, checkpoint, out, name, values, rows, spacing, repeats):
    commands = [dict(command='set_asset_parameters', values=values)]
    base_revision = json.loads(checkpoint.read_text())['payload']['revision']
    preview = dict(command='asset_preview', expected_revision=base_revision, commands=commands)
    apply = dict(command='asset_apply', expected_revision=base_revision,
                 request_id=f'change-{name}', commands=commands)
    row = dict(stage=name, values=values, input_checkpoint_sha256=file_hash(checkpoint),
               load_ms=[], cold_apply_ms=[], cold_preview_ms=[], operations=[])
    cold_apply, cold_preview = [], []
    for index, session in enumerate(sessions):
        row['load_ms'].append(load(session, checkpoint, revisions[index]))
        result, ms = session.encoded(json.dumps(apply)+'\n')
        assert not result['receipt']['parts']
        cold_apply.append(result)
        row['cold_apply_ms'].append(ms)
        load(session, checkpoint, base_revision+1)
        result, ms = session.encoded(json.dumps(preview)+'\n')
        assert result['valid'], result
        cold_preview.append(result)
        row['cold_preview_ms'].append(ms)
        revisions[index] = base_revision
    assert len({digest(value) for value in cold_apply}) == 1
    assert len({digest(value) for value in cold_preview}) == 1
    before = hierarchy(sessions[0], base_revision)
    assert all(digest(hierarchy(session, base_revision)) == digest(before) for session in sessions)
    row['geometry_checks'] = check_geometry(before, cold_preview[0]['changes']['subassemblies'], rows, spacing)
    save(out/f'{name}-before-hierarchy.json', before)
    save(out/f'{name}-preview.json', cold_preview[0])
    output_checkpoint = out/f'{name}.native.json'
    native_expected = None
    for operation, request in [('preview', preview), ('apply', apply)]:
        samples = [[] for _ in sessions]
        result_hash = None
        for repeat in range(repeats+1):
            order = list(range(len(sessions)))
            if repeat % 2:
                order.reverse()
            for index in order:
                session = sessions[index]
                if operation == 'apply':
                    load(session, checkpoint, revisions[index])
                    revisions[index] = base_revision
                    hierarchy(session, base_revision)  # Identical untimed preparation query.
                result, ms = session.encoded(json.dumps(request)+'\n')
                if repeat:
                    samples[index].append(ms)
                result_hash = result_hash or digest(result)
                assert digest(result) == result_hash, (name, operation, 'result mismatch')
                if operation == 'apply':
                    assert not result['receipt']['parts']
                    revisions[index] += 1
                    after = hierarchy(session, revisions[index])
                    check_geometry(before, after, rows, spacing)
                    session.query(dict(command='asset_save', path=str(output_checkpoint)))
                    blob = output_checkpoint.read_bytes()
                    native_expected = blob if native_expected is None else native_expected
                    assert blob == native_expected, (name, 'native mismatch')
        medians = [statistics.median(sample) for sample in samples]
        measurement = dict(operation=operation, milliseconds=samples, median_ms=medians,
                           speedup=medians[0]/medians[1] if len(medians)==2 else None,
                           request_hash=digest(request), result_hash=result_hash, exact_result_match=True)
        row['operations'].append(measurement)
        print(json.dumps(dict(stage=name, **measurement)), flush=True)
        if operation == 'preview':
            for session in sessions:
                path = out/f'{name}-preview-state.native.json'
                session.query(dict(command='asset_save', path=str(path)))
                assert path.read_bytes() == checkpoint.read_bytes()
            row['preview_checkpoint_exact'] = True
    assert json.loads(native_expected)['payload']['documents'] == json.loads(checkpoint.read_bytes())['payload']['documents']
    row.update(output_checkpoint_sha256=file_hash(output_checkpoint), source_native_documents_exact=True)
    return row, output_checkpoint


def run(binaries, out, repeats):
    checkpoint = out/'initial.native.json'
    with (out/'setup.stderr').open('w') as log:
        session = Session(binaries[0], log)
        try:
            spec = fixture(session, checkpoint)
        finally:
            session.close()
    save(out/'fixture.json', spec)
    report = dict(status='running', platform=platform.platform(), repeats=repeats, warmups=1,
                  scope=__doc__, order='alternating per repetition; cold calls reported separately',
                  driver_sha256=file_hash(Path(__file__)), fixture_sha256=file_hash(out/'fixture.json'),
                  binaries=[dict(path=str(binary),sha256=file_hash(binary)) for binary in binaries], stages=[])
    sessions, logs, revisions = [], [], []
    try:
        for index, binary in enumerate(binaries):
            log = (out/f'{index}.stderr').open('w');logs.append(log)
            session = Session(binary, log);sessions.append(session)
            session.query(dict(command='asset_begin', expected_revision=0));revisions.append(0)
        source_documents = json.loads(checkpoint.read_text())['payload']['documents']
        source_hashes = []
        for name, values, rows, spacing in [('spacing', dict(row_spacing=4.5), 6, 4.5),
                                            ('count', dict(row_count=7), 7, 4.5)]:
            row, checkpoint = run_stage(sessions, revisions, checkpoint, out, name, values, rows, spacing, repeats)
            report['stages'].append(row)
            assert digest(json.loads(checkpoint.read_text())['payload']['documents']) == digest(source_documents)
            source_hashes.append(digest(source_documents))
            save(out/'summary.json', report)
        # Subsequent direct placement must use refreshed parameter-generated roots.
        final_hashes = []
        for index, session in enumerate(sessions):
            before = hierarchy(session, revisions[index])
            original_parts = parts(session, before['part_sources'])
            move = dict(command='set_group_instances', instances=spec['edited_group_instances'])
            result = session.query(dict(command='asset_apply', expected_revision=revisions[index],
                                         request_id='service-after-parameters', commands=[move]))
            assert not result['receipt']['parts'];revisions[index] += 1
            after = hierarchy(session, revisions[index])
            old_nodes, new_nodes = paths(before), paths(after)
            assert old_nodes.keys() == new_nodes.keys()
            for key, node in new_nodes.items():
                if node['path'][0] != dict(kind='named',name='service'):
                    assert digest(node) == digest(old_nodes[key])
            assert digest(parts(session, before['part_sources'])) == digest(original_parts)
            path = out/f'final-{index}.native.json'
            session.query(dict(command='asset_save',path=str(path)));final_hashes.append(file_hash(path))
            assert digest(json.loads(path.read_text())['payload']['documents']) == digest(source_documents)
            session.query(dict(command='asset_undo',expected_revision=revisions[index]));revisions[index] += 1
            assert digest(hierarchy(session,revisions[index])['resolved']) == digest(before['resolved'])
            session.query(dict(command='asset_redo',expected_revision=revisions[index]));revisions[index] += 1
            assert digest(hierarchy(session,revisions[index])['resolved']) == digest(after['resolved'])
            load(session,path,revisions[index]);revisions[index] = 4
            assert digest(hierarchy(session,revisions[index])) == digest(after)
        assert len(set(final_hashes)) == 1
        report.update(status='pass', source_documents_hash=source_hashes[0], final_native_sha256=final_hashes[0],
                      subsequent_direct_placement_exact=True, undo_redo_native=True)
    except Exception as error:
        report.update(status='fail', error=str(error))
        raise
    finally:
        for session in sessions:session.close()
        for log in logs:log.close()
        save(out/'summary.json', report)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline', type=Path, required=True)
    parser.add_argument('--candidate', type=Path)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--repeats', type=int, default=3)
    args = parser.parse_args();assert 1 <= args.repeats <= 9
    out = args.out.resolve();assert out.is_relative_to((ROOT/'artifacts/local').resolve())
    out.mkdir(parents=True, exist_ok=False)
    binaries = [args.baseline.resolve()] + ([args.candidate.resolve()] if args.candidate else [])
    report = run(binaries, out, args.repeats)
    print(json.dumps(dict(status=report['status'], out=str(out))))


if __name__ == '__main__':
    main()
