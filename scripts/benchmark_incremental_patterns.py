#!/usr/bin/env python3
"""Paired CPU prototype closed-pattern edits on exact shared native inputs.

One warmup and alternating paired samples in persistent reference sessions. Setup,
load, inspection, hashing and recovery are untimed; transport, execution and JSON
decoding are timed. Cold/load observations are reported separately from medians.
No GPU throughput, peak-memory or general scaling claim is made.
"""
import argparse
import copy
import hashlib
import json
import math
from pathlib import Path
import platform
import statistics
import time

from benchmark_incremental_placement import file_hash, hierarchy, paths, save
from benchmark_mesh_processing import ROOT, Session, digest


class RecordedSession(Session):
    """Preserve complete wire responses; log writing is outside timed work."""
    def __init__(self, binary, log, protocol):
        super().__init__(binary, log)
        self.protocol = protocol
        self.response_dir = Path(protocol.name).parent/'wire-responses'
        self.response_dir.mkdir(exist_ok=True)
        self.last_wire = None

    def encoded(self, text):
        start = time.perf_counter_ns()
        self.process.stdin.write(text)
        self.process.stdin.flush()
        self.last_wire = self.process.stdout.readline()
        if not self.last_wire:
            raise RuntimeError('CLI ended unexpectedly; inspect stderr')
        response = json.loads(self.last_wire)
        elapsed = (time.perf_counter_ns()-start)/1e6
        response_bytes = self.last_wire.encode()
        response_sha256 = hashlib.sha256(response_bytes).hexdigest()
        response_path = self.response_dir/f'{response_sha256}.json'
        if not response_path.exists():
            response_path.write_bytes(response_bytes)
        self.protocol.write(json.dumps(dict(request=json.loads(text),
            response_sha256=response_sha256))+'\n')
        self.protocol.flush()
        if not response.get('ok'):
            raise RuntimeError(response)
        return response['result'], elapsed


def fixture_spec(grid=(6, 10)):
    spec = json.loads((ROOT/'docs/examples/subassemblies/wall.json').read_text())
    literal = lambda value: dict(kind='literal', value=value)
    spec['group_patterns'][0]['pattern'] = dict(kind='grid',
        counts=[literal(value) for value in grid],
        spacing=[[literal(4), literal(0), literal(0)],
                 [literal(0), literal(3), literal(0)]])
    follower = copy.deepcopy(spec['group_instances'][0])
    follower['name'] = 'follower'
    follower['placement'].update(target_instance='service', target_socket='mount')
    follower['placement']['offset']['translation'] = [4, 0, 0]
    spec['group_instances'].append(follower)
    # Preserve the original fixture's authored parameters, bounds and policies.
    for name, value in [('clip_count', 12), ('start_offset', .2)]:
        parameter = spec['parametric']['parameters'][name]
        assert parameter['min'] <= value <= parameter['max']
    return spec


def fixture_commands(spec):
    return ([dict(command='define_part', **part) for part in spec['parts']] + [
        dict(command='set_instances', instances=spec['instances']),
        dict(command='set_patterns', patterns=spec['patterns']),
        dict(command='set_parametric', definition=spec['parametric']),
        dict(command='set_groups', groups=spec['groups']),
        dict(command='set_group_instances', instances=spec['group_instances']),
        dict(command='set_group_patterns', patterns=spec['group_patterns'])])


def fixture(session, checkpoint, spec):
    session.query(dict(command='asset_begin', expected_revision=0))
    session.query(dict(command='asset_apply', expected_revision=0,
        request_id='prototype-pattern-benchmark-source', commands=fixture_commands(spec)))
    session.query(dict(command='asset_save', path=str(checkpoint)))


def clip_node(node):
    leaf = node['path'][-1]
    return leaf.get('kind') == 'pattern_member' and leaf.get('pattern') == 'clips'


def semantic_nodes(output):
    """Resolve positional parent/flat handles to structured paths after expansion."""
    nodes = output['resolved']['nodes']
    result = {}
    for node in nodes:
        value = copy.deepcopy(node)
        if value['parent'] is not None:
            value['parent'] = nodes[value['parent']]['path']
        if value['instance'] is not None and value['instance'].startswith('group_leaf:'):
            value['instance'] = value['path']
        result[json.dumps(value['path'], sort_keys=True)] = value
    return result


def check_closed_report(report, count, offset):
    length = report['length']
    assert len(report['stations']) == count
    assert report['authored_offset'] == offset
    assert math.isclose(report['spacing'], length/count, rel_tol=0, abs_tol=1e-12)
    for index, station in enumerate(report['stations']):
        assert station['index'] == index
        assert station['instance'] == f'clips[{index}]'
        expected = (offset+index*length/count) % length
        assert math.isclose(station['distance'], expected, rel_tol=0, abs_tol=1e-12)
    assert math.isclose(sum(report['cyclic_gaps']), length, rel_tol=0, abs_tol=1e-12)
    assert all(math.isclose(gap, length/count, rel_tol=0, abs_tol=1e-12)
               for gap in report['cyclic_gaps'])
    return dict(count=count, offset=offset, uniform_cyclic_station_distances_checked=True)


def check_geometry(before, after, stage, modules=62, clip_count=12):
    assert digest(before['part_sources']) == digest(after['part_sources'])
    old_parts = before['resolved']['assembly']['parts']
    new_parts = after['resolved']['assembly']['parts']
    assert len(new_parts) == 4
    assert digest(old_parts) == digest(new_parts)  # Includes meshes, attributes, pivots and sockets.
    assert len(after['resolved']['assembly']['instances']) == modules*(clip_count+2)+1
    assert len(after['resolved']['nodes']) == modules*(clip_count+4)+1
    old, new = semantic_nodes(before), semantic_nodes(after)
    added, removed = new.keys()-old.keys(), old.keys()-new.keys()
    assert not removed
    assert len(added) == (modules*4 if stage == 'count' else 0)
    assert all(clip_node(new[key]) for key in added)
    changed = unchanged = 0
    for key in old.keys() & new.keys():
        if digest(old[key]) == digest(new[key]):
            unchanged += 1
        else:
            changed += 1
            assert clip_node(new[key]), new[key]['path']
    assert len(old) == len(before['resolved']['nodes'])
    assert len(new) == len(after['resolved']['nodes'])
    assert changed == modules*(7 if stage == 'count' else clip_count), changed
    assert sum(clip_node(node) for node in new.values()) == modules*clip_count
    # Every non-clip path and value survives both edits exactly.
    assert digest({key: value for key, value in old.items() if not clip_node(value)}) == digest({
        key: value for key, value in new.items() if not clip_node(value)})
    # Root positions are derived from the fixture rather than engine diagnostics.
    for node in new.values():
        path = node['path']
        if len(path) != 1:
            continue
        root = path[0]
        if root['kind'] == 'pattern_member':
            assert root['pattern'] == 'row'
            i, j = root['index']
            assert node['world_frame']['translation'] == [-4+4*i, 3*j, 0]
        elif root.get('name') in ('service', 'follower'):
            assert node['world_frame']['translation'] == [
                4 if root['name'] == 'service' else 8, 0, 0]
    return dict(changed_existing_nodes=changed, unchanged_nodes=unchanged,
        added_nodes=len(added), removed_nodes=len(removed),
        leaves=modules*(clip_count+2)+1, nodes=modules*(clip_count+4)+1,
        stable_nonclip_paths_and_values=True,
        positional_handles_compared_as_structured_paths=True, source_mesh_attributes_pivots_sockets_exact=True,
        source_identities_exact=True, root_origins_independently_checked=True,
        part_hashes={name:dict(complete=digest(value), mesh=digest(value['mesh']),
                              pivot=digest(value['pivot']), sockets=digest(value['sockets']))
                     for name,value in new_parts.items()})


def check_direct_move(before, after, modules=62, clip_count=12):
    assert digest(before['part_sources']) == digest(after['part_sources'])
    assert digest(before['resolved']['assembly']['parts']) == digest(after['resolved']['assembly']['parts'])
    old, new = paths(before), paths(after)
    assert old.keys() == new.keys()
    changed = 0
    for key, node in new.items():
        if node['path'][0] in [dict(kind='named', name=n) for n in ('service', 'follower')]:
            before_point = old[key]['world_frame']['translation']
            after_point = node['world_frame']['translation']
            assert all(abs(after_point[axis]-before_point[axis]-(.5 if axis == 1 else 0)) < 1e-5
                       for axis in range(3)), node['path']
            changed += 1
        else:
            assert digest(node) == digest(old[key]), node['path']
    assert changed == 2*(clip_count+4), changed
    assert len(after['resolved']['assembly']['instances']) == modules*(clip_count+2)+1
    return dict(changed_nodes=changed, refreshed_prototypes_and_ordered_snaps=True,
                unrelated_nodes_and_source_data_exact=True)


def load(session, checkpoint, revision):
    return session.encoded(json.dumps(dict(command='asset_load', expected_revision=revision,
                                           path=str(checkpoint)))+'\n')[1]


def run_stage(sessions, revisions, checkpoint, out, name, values, repeats):
    commands = [dict(command='set_asset_parameters', values=values)]
    base_revision = json.loads(checkpoint.read_text())['payload']['revision']
    requests = dict(preview=dict(command='asset_preview', expected_revision=base_revision,
                                  commands=commands),
        apply=dict(command='asset_apply', expected_revision=base_revision,
                   request_id=f'change-{name}', commands=commands))
    save(out/f'{name}-requests.json', requests)
    row = dict(stage=name, values=values, input_checkpoint_sha256=file_hash(checkpoint),
               load_ms=[], reload_after_cold_apply_ms=[], cold_apply_ms=[], cold_preview_ms=[], operations=[])
    cold, wires = {}, {}
    for index, session in enumerate(sessions):
        row['load_ms'].append(load(session, checkpoint, revisions[index]))
        for operation in ('apply', 'preview'):
            result, ms = session.encoded(json.dumps(requests[operation])+'\n')
            if operation == 'preview':
                assert result['valid'], result
            else:
                assert not result['receipt']['parts']
            row[f'cold_{operation}_ms'].append(ms)
            cold.setdefault(operation, result)
            wires.setdefault(operation, session.last_wire)
            assert result == cold[operation]
            assert session.last_wire == wires[operation], (name, operation, 'complete wire mismatch')
            save(out/f'{name}-cold-{operation}-{index}.json', result)
            if operation == 'apply':
                row['reload_after_cold_apply_ms'].append(load(session, checkpoint, base_revision+1))
        revisions[index] = base_revision
    before = hierarchy(sessions[0], base_revision)
    assert all(digest(hierarchy(session, base_revision)) == digest(before) for session in sessions)
    row['geometry_checks'] = check_geometry(before, cold['preview']['changes']['subassemblies'], name)
    row['closed_pattern_checks'] = check_closed_report(
        cold['preview']['changes']['closed_path_patterns']['clips'], 12, .1 if name == 'count' else .2)
    save(out/f'{name}-before-hierarchy.json', before)
    output_checkpoint = out/f'{name}.native.json'
    native_expected = None
    for operation in ('preview', 'apply'):
        samples = [[] for _ in sessions]
        for repeat in range(repeats+1):
            order = list(range(len(sessions)))
            if repeat % 2:
                order.reverse()
            for index in order:
                session = sessions[index]
                if operation == 'apply':
                    load(session, checkpoint, revisions[index])
                    revisions[index] = base_revision
                    hierarchy(session, base_revision)  # Same untimed preparation on both engines.
                result, ms = session.encoded(json.dumps(requests[operation])+'\n')
                if repeat:
                    samples[index].append(ms)
                assert result == cold[operation]
                assert session.last_wire == wires[operation], (name, operation, 'complete wire mismatch')
                if operation == 'apply':
                    assert not result['receipt']['parts']
                    revisions[index] += 1
                    after = hierarchy(session, revisions[index])
                    check_geometry(before, after, name)
                    save(out/f'{name}-after-hierarchy-{index}.json', after)
                    native = out/f'{name}-after-{index}.native.json'
                    session.query(dict(command='asset_save', path=str(native)))
                    blob = native.read_bytes()
                    native_expected = blob if native_expected is None else native_expected
                    assert blob == native_expected, (name, 'native byte mismatch')
        medians = [statistics.median(sample) for sample in samples]
        measurement = dict(operation=operation, milliseconds=samples, median_ms=medians,
            speedup=medians[0]/medians[1] if len(medians) == 2 else None,
            request_hash=digest(requests[operation]), result_hash=digest(cold[operation]),
            full_response_sha256=hashlib.sha256(wires[operation].encode()).hexdigest(),
            exact_complete_response_match=True)
        row['operations'].append(measurement)
        print(json.dumps(dict(stage=name, **measurement)), flush=True)
        if operation == 'preview':
            for index, session in enumerate(sessions):
                path = out/f'{name}-preview-state-{index}.native.json'
                session.query(dict(command='asset_save', path=str(path)))
                assert path.read_bytes() == checkpoint.read_bytes()
            row['preview_checkpoint_exact'] = True
    output_checkpoint.write_bytes(native_expected)
    original_docs = json.loads(checkpoint.read_text())['payload']['documents']
    assert digest(json.loads(native_expected)['payload']['documents']) == digest(original_docs)
    row.update(output_checkpoint_sha256=file_hash(output_checkpoint), source_native_documents_exact=True,
               source_native_documents_hash=digest(original_docs))
    return row, output_checkpoint


def run(binaries, out, repeats):
    checkpoint = out/'initial.native.json'
    spec = fixture_spec()
    save(out/'fixture.json', spec)
    with (out/'setup.stderr').open('w') as log, (out/'setup-protocol.jsonl').open('w') as protocol:
        source = RecordedSession(binaries[0], log, protocol)
        try:
            fixture(source, checkpoint, spec)
        finally:
            source.close()
    report = dict(status='running', platform=platform.platform(), modules=62, initial_leaves=621,
        final_leaves=869, repeats=repeats, warmups=1, scope=__doc__,
        sample_order='alternating baseline/candidate; warmup excluded',
        driver_sha256=file_hash(Path(__file__)), fixture_sha256=file_hash(out/'fixture.json'),
        binaries=[dict(path=str(b), sha256=file_hash(b)) for b in binaries], stages=[])
    sessions, logs, revisions = [], [], []
    try:
        for index, binary in enumerate(binaries):
            log = (out/f'{index}.stderr').open('w')
            protocol = (out/f'{index}-protocol.jsonl').open('w')
            logs += [log, protocol]
            session = RecordedSession(binary, log, protocol)
            sessions.append(session)
            capabilities = session.query(dict(command='capabilities'))
            assert capabilities['backend'] == 'explicit-reference', capabilities
            save(out/f'{index}-capabilities.json', capabilities)
            session.query(dict(command='asset_begin', expected_revision=0))
            revisions.append(0)
        original_docs = json.loads(checkpoint.read_text())['payload']['documents']
        for name, values in [('count', dict(clip_count=12)), ('offset', dict(start_offset=.2))]:
            row, checkpoint = run_stage(sessions, revisions, checkpoint, out, name, values, repeats)
            report['stages'].append(row)
            save(out/'summary.json', report)
        final_hashes, move_results, move_wires = [], [], []
        for index, session in enumerate(sessions):
            before = hierarchy(session, revisions[index])
            moved = copy.deepcopy(spec['group_instances'])
            moved[0]['placement']['offset']['translation'] = [0, .5, 0]
            result = session.query(dict(command='asset_apply', expected_revision=revisions[index],
                request_id='service-after-patterns', commands=[dict(command='set_group_instances', instances=moved)]))
            move_results.append(result)
            move_wires.append(session.last_wire)
            assert not result['receipt']['parts']
            revisions[index] += 1
            after = hierarchy(session, revisions[index])
            report['direct_move_checks'] = check_direct_move(before, after)
            save(out/f'final-hierarchy-{index}.json', after)
            path = out/f'final-{index}.native.json'
            session.query(dict(command='asset_save', path=str(path)))
            final_hashes.append(file_hash(path))
            payload = json.loads(path.read_text())['payload']
            assert digest(payload['documents']) == digest(original_docs)
            session.query(dict(command='asset_undo', expected_revision=revisions[index]))
            revisions[index] += 1
            assert digest(hierarchy(session, revisions[index])['resolved']) == digest(before['resolved'])
            session.query(dict(command='asset_redo', expected_revision=revisions[index]))
            revisions[index] += 1
            assert digest(hierarchy(session, revisions[index])['resolved']) == digest(after['resolved'])
            load(session, path, revisions[index])
            revisions[index] = payload['revision']
            assert digest(hierarchy(session, revisions[index])) == digest(after)
        assert all(value == move_results[0] for value in move_results)
        assert len(set(move_wires)) == 1
        assert len(set(final_hashes)) == 1
        report.update(status='pass', source_documents_hash=digest(original_docs),
            final_native_sha256=final_hashes[0], subsequent_direct_placement_exact=True,
            exact_direct_move_complete_response=True, undo_redo_native=True)
    except Exception as error:
        report.update(status='fail', error=repr(error))
        raise
    finally:
        for session in sessions:
            session.close()
        for log in logs:
            log.close()
        save(out/'summary.json', report)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline', type=Path, required=True)
    parser.add_argument('--candidate', type=Path)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--repeats', type=int, default=3)
    args = parser.parse_args()
    assert 1 <= args.repeats <= 9
    out = args.out.resolve()
    assert out.is_relative_to((ROOT/'artifacts/local').resolve())
    out.mkdir(parents=True, exist_ok=False)
    binaries = [args.baseline.resolve()]+([args.candidate.resolve()] if args.candidate else [])
    report = run(binaries, out, args.repeats)
    print(json.dumps(dict(status=report['status'], out=str(out))))


if __name__ == '__main__':
    main()
