#!/usr/bin/env python3
"""Verify one adjustable vent on an already-built CLI; never build or overwrite evidence."""
import argparse
import hashlib
import itertools
import json
import math
from pathlib import Path
import struct

from check import Client, ROOT, save
from verify_environment_cottage import glb_check, write_view
from verify_local_parts import bounds, composed_snapshot, instance_points, match_points
from verify_parametric_asset import retained_definition
from verify_planar_offset_modeling import audit

FIXTURE = ROOT / 'docs/examples/asset-patterns/vent.json'
AFFECTED = ['housing_bottom', 'housing_top', 'louver']


def definition(inspection):
    result = retained_definition(inspection)
    result.update({key: inspection[key] for key in ('patterns', 'pattern_membership', 'authored_instances')})
    return result


def corners(size, center=(0., 0., 0.), tilt=0.):
    """Independent authored box corners, using the specified X-axis rotation."""
    c, s = math.cos(tilt), math.sin(tilt)
    return [[center[0] + x, center[1] + c*y - s*z, center[2] + s*y + c*z]
            for x, y, z in itertools.product(*[(-v/2, v/2) for v in size])]


def geometry_checks(parts, snapshot, resolved, width, count, tilt, tolerance):
    sizes = dict(housing_top=[width, .10, .12], housing_bottom=[width, .10, .12],
                 housing_left=[.12, .10, 1.40], housing_right=[.12, .10, 1.40],
                 louver=[width - .28, .16, .025], mount=[.08, .14, .10])
    audits, source_errors = {}, {}
    for name, size in sizes.items():
        audits[name] = audit(parts[name]['mesh'])
        assert audits[name]['boundary_edges'] == 0 and audits[name]['components'] == 1
        volume = math.prod(size)
        assert volume > 0 and abs(audits[name]['signed_volume'] - volume) < tolerance
        source_errors[name] = match_points(list(parts[name]['mesh']['vertices'].values()), corners(size))
        assert source_errors[name] < tolerance, (name, source_errors[name])
    frames = {i['name']: i['frame'] for i in resolved['instances']}
    centers = dict(housing_top=[0, 0, .64], housing_bottom=[0, 0, -.64],
                   housing_left=[-width/2 + .06, 0, 0], housing_right=[width/2 - .06, 0, 0])
    for name, x, z in [('mount_tl', -.48, .78), ('mount_tr', .48, .78),
                       ('mount_bl', -.48, -.78), ('mount_br', .48, -.78)]:
        centers[name] = [x, .12, z]
    pitch = 1.16 / (count + 1)
    generated = [f'louvers[{i}]' for i in range(count)]
    assert sorted(n for n in frames if n.startswith('louvers[')) == sorted(generated)
    assert len(frames) == count + 8 and len(resolved['parts']) == 6
    expected_rotation = [[1., 0., 0.], [0., math.cos(tilt), -math.sin(tilt)],
                         [0., math.sin(tilt), math.cos(tilt)]]
    errors, actual_angles = {}, {}
    for i, name in enumerate(generated):
        centers[name] = [0., 0., -.58 + (i+1)*pitch]
        frame = frames[name]
        assert max(abs(a-b) for a, b in zip(frame['translation'], centers[name])) < tolerance
        assert max(abs(a-b) for row, expected in zip(frame['rotation'], expected_rotation)
                   for a, b in zip(row, expected)) < tolerance
        actual_angles[name] = math.atan2(frame['rotation'][2][1], frame['rotation'][1][1])
        assert abs(actual_angles[name] - tilt) < tolerance
    for name, center in centers.items():
        part = 'louver' if name in generated else 'mount' if name.startswith('mount_') else name
        errors[name] = match_points(instance_points(snapshot, name),
                                   corners(sizes[part], center, tilt if name in generated else 0.))
        assert errors[name] < tolerance, (name, errors[name])
    for first, second in zip(generated, generated[1:]):
        assert abs(frames[second]['translation'][2] - frames[first]['translation'][2] - pitch) < tolerance
    # For these parallel boxes the translated depth intervals overlap, so the
    # closest adjacent faces are separated along the rotated thickness normal.
    assert pitch * math.sin(tilt) < .16
    adjacent_gap = pitch * math.cos(tilt) - .025
    assert adjacent_gap > .07
    return dict(part_audits=audits, source_corner_errors=source_errors,
                world_corner_errors=errors, louver_angles_radians=actual_angles,
                louver_count=count, pitch=pitch, expected_adjacent_gap=adjacent_gap,
                expected_louver_frame_gap=.02, overall_bounds=bounds(snapshot['positions']),
                position_tolerance=tolerance)


def export_check(path, resolved, parts, tolerance):
    """Decode actual GLB POSITION streams and transforms, including shared mesh reuse."""
    report = glb_check(path, resolved)
    data = path.read_bytes()
    size = struct.unpack_from('<I', data, 12)[0]
    document = json.loads(data[20:20+size])
    binary = 28 + size
    nodes = {n['name']: n for n in document['nodes'] if 'mesh' in n}
    errors = {}
    for mesh in document['meshes']:
        positions = set()
        for primitive in mesh['primitives']:
            accessor = document['accessors'][primitive['attributes']['POSITION']]
            assert accessor['componentType'] == 5126 and accessor['type'] == 'VEC3'
            view = document['bufferViews'][accessor['bufferView']]
            offset = binary + view.get('byteOffset', 0) + accessor.get('byteOffset', 0)
            for i in range(accessor['count']):
                positions.add(struct.unpack_from('<fff', data, offset + i*view.get('byteStride', 12)))
        errors[mesh['name']] = match_points(list(positions), list(parts[mesh['name']]['mesh']['vertices'].values()))
        assert errors[mesh['name']] < tolerance
    for instance in resolved['instances']:
        frame, node = instance['frame'], nodes[instance['name']]
        r, t = frame['rotation'], frame['translation']
        expected = [r[0][0], r[1][0], r[2][0], 0., r[0][1], r[1][1], r[2][1], 0.,
                    r[0][2], r[1][2], r[2][2], 0., *t, 1.]
        assert node['matrix'] == expected
    reused = {node['mesh'] for name, node in nodes.items() if name.startswith('louvers[')}
    assert len(reused) == 1
    report.update(source_position_errors=errors, shared_louver_mesh=next(iter(reused)),
                  louver_nodes=sum(name.startswith('louvers[') for name in nodes))
    return report


def run(binary, output, reference):
    spec = json.loads(FIXTURE.read_text())
    tolerance = spec['position_tolerance']
    report = dict(status='running', optimization='paused', checks={},
                  binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                  fixture_sha256=hashlib.sha256(FIXTURE.read_bytes()).hexdigest())
    client = Client(binary, output, reference, recording_mode='jsonl', response_timeout=180)
    try:
        caps = client.call(dict(command='capabilities'))
        assert (caps['backend'] == 'explicit-reference') == reference
        if not reference:
            assert caps['adapter']
        report['backend'] = dict(name=caps['backend'], adapter=caps.get('adapter'))
        for command in ('asset_apply', 'asset_preview', 'asset_inspect', 'asset_inspect_clearance',
                        'asset_export_glb', 'asset_save', 'asset_load'):
            assert client.call(dict(command='describe_command', command_name=command))['request_schema']
        client.call(dict(command='asset_begin', expected_revision=0))

        def inspect():
            return client.call(dict(command='asset_inspect'))

        def meshes():
            # The asset revision advances during edits/history; the complete
            # source identity, part revision and physical geometry must match.
            result = {}
            for part in spec['parts']:
                value = client.call(dict(command='asset_get_mesh', part=part['name']))
                del value['revision']
                result[part['name']] = value
            return result

        def assembly():
            return client.call(dict(command='asset_assemble'))['assembly']

        def apply(request_id, commands, revision):
            return client.call(dict(command='asset_apply', expected_revision=revision,
                                    request_id=request_id, commands=commands))

        def export(label, parts, width, count, tilt):
            resolved = assembly()
            inspection = inspect()
            assert inspection['patterns'] == spec['patterns']
            assert inspection['pattern_membership'] == {
                f'louvers[{i}]': dict(pattern='louvers', index=[i]) for i in range(count)}
            snapshot = composed_snapshot(parts, resolved, caps['backend'], inspection['revision'])
            save(output / f'{label}.snapshot.json', snapshot)
            save(output / f'{label}.assembly.json', resolved)
            write_view(output / f'{label}.html', snapshot, spec['materials'])
            html = output / f'{label}.html'
            html.write_text(html.read_text().replace('Cottage environment', 'Adjustable vent ' + label))
            client.call(dict(command='asset_export_glb', path=str(output / f'{label}.glb'),
                             options=dict(materials=spec['materials'])))
            report['checks'][label + '_geometry'] = geometry_checks(parts, snapshot, resolved,
                                                                   width, count, tilt, tolerance)
            report['checks'][label + '_glb'] = export_check(output / f'{label}.glb', resolved, parts, tolerance)
            return resolved

        def clearance(label, geometry):
            before = inspect()
            pairs = [dict(first='louvers[0]', second='louvers[1]', minimum_clearance=.07),
                     dict(first='louvers[0]', second='housing_left', minimum_clearance=.01)]
            result = client.call(dict(command='asset_inspect_clearance', expected_revision=before['revision'],
                                      params=dict(pairs=pairs)))
            assert result['revision'] == before['revision'] and result['asset_id'] == before['asset_id']
            diagnostic = result['report']
            assert diagnostic['executor'] == 'cpu_diagnostic' and diagnostic['all_clear']
            expected = [geometry['expected_adjacent_gap'], .02]
            for pair, gap in zip(diagnostic['pairs'], expected):
                assert pair['classification'] == 'separated' and pair['clearance_pass'] is True
                assert abs(pair['minimum_surface_distance'] - gap) < tolerance
            threshold = client.call(dict(command='asset_inspect_clearance', expected_revision=before['revision'],
                                         params=dict(pairs=[dict(first='louvers[0]', second='housing_left',
                                                                 minimum_clearance=.03)])))
            failed = threshold['report']['pairs'][0]
            assert not threshold['report']['all_clear'] and failed['classification'] == 'separated'
            assert failed['clearance_pass'] is False and abs(failed['minimum_surface_distance'] - .02) < tolerance
            assert inspect() == before
            report['checks'][label + '_selected_clearance'] = dict(passing=result, threshold_failure=threshold)

        commands = [dict(command='define_part', **p) for p in spec['parts']] + [
            dict(command='set_instances', instances=spec['instances']),
            dict(command='set_patterns', patterns=spec['patterns']),
            dict(command='set_parametric', definition=spec['parametric'])]
        apply('define-adjustable-vent', commands, 0)
        initial, initial_inspect = meshes(), inspect()
        assert len({p['document_id'] for p in initial.values()}) == 6
        initial_assembly = export('baseline', initial, 1.4, 5, .2)
        clearance('baseline', report['checks']['baseline_geometry'])
        client.call(dict(command='asset_save', path=str(output / 'baseline.native.json')))
        edits = [dict(command='set_asset_parameters', values=spec['edited_parameters'])]
        preview = client.call(dict(command='asset_preview', expected_revision=initial_inspect['revision'], commands=edits))
        assert preview['valid'] and preview['diagnostic'] is None
        assert sorted(preview['changes']['affected_parts']) == AFFECTED
        assert sorted(preview['changes']['added_instances']) == ['louvers[5]', 'louvers[6]']
        assert preview['changes']['removed_instances'] == []
        assert inspect() == initial_inspect and assembly() == initial_assembly and meshes() == initial
        report['checks']['growth_preview_no_publication'] = preview
        apply('width-count-tilt', edits, initial_inspect['revision'])
        changed, changed_inspect = meshes(), inspect()
        assert changed_inspect['evaluated_parameters']['pitch'] == 1.16/(7+1)
        assert changed_inspect['evaluated_parameters']['louver_width'] == 1.8-.28
        changed_assembly = export('edited', changed, 1.8, 7, .45)
        clearance('edited', report['checks']['edited_geometry'])
        for name in initial:
            if name not in AFFECTED:
                assert initial[name] == changed[name], name
            assert (initial[name]['mesh'] != changed[name]['mesh']) == (name in AFFECTED), name
        old_frames = {i['name']: i for i in initial_assembly['instances']}
        new_frames = {i['name']: i for i in changed_assembly['instances']}
        for name in ('housing_top', 'housing_bottom', 'mount_tl', 'mount_tr', 'mount_bl', 'mount_br'):
            assert old_frames[name] == new_frames[name], name
        report['checks']['unchanged_sources_exact'] = sorted(set(initial) - set(AFFECTED))
        report['checks']['fixed_mount_instances_exact'] = True
        shrink = client.call(dict(command='asset_preview', expected_revision=changed_inspect['revision'],
                                  commands=[dict(command='set_asset_parameters', values=dict(louver_count=3))]))
        assert shrink['valid'] and shrink['changes']['added_instances'] == []
        assert sorted(shrink['changes']['removed_instances']) == [f'louvers[{i}]' for i in range(3, 7)]
        assert inspect() == changed_inspect and assembly() == changed_assembly and meshes() == changed
        report['checks']['shrink_preview_no_publication'] = shrink
        client.call(dict(command='asset_undo', expected_revision=inspect()['revision']))
        assert meshes() == initial and assembly() == initial_assembly
        assert definition(inspect()) == definition(initial_inspect)
        client.call(dict(command='asset_redo', expected_revision=inspect()['revision']))
        assert meshes() == changed and assembly() == changed_assembly
        assert definition(inspect()) == definition(changed_inspect)
        report['checks']['one_undo_redo_exact'] = True
        client.call(dict(command='asset_load', expected_revision=inspect()['revision'],
                         path=str(output / 'baseline.native.json')))
        assert meshes() == initial and assembly() == initial_assembly
        assert definition(inspect()) == definition(initial_inspect)
        apply('reopened-width-count-tilt', edits, inspect()['revision'])
        assert meshes() == changed and assembly() == changed_assembly
        assert definition(inspect()) == definition(changed_inspect)
        report['checks']['one_reopen_same_edit_exact'] = True
        save(output / 'final.parts.json', meshes())
        save(output / 'final.inspection.json', inspect())
        report['limitations'] = [
            'One vent fixture and two selected instance pairs; no all-parts or swept-motion certificate.',
            'Housing overlaps are intentional independent parts; no weld or union.',
            'Ordinary f32 meshes and frames, authored f64 expressions; no performance measurements.',
            'Construction executor is recorded separately from CPU clearance diagnostics.']
        if reference:
            report['limitations'].append('Explicit CPU reference only; no actual GPU check.')
        report['status'] = 'pass'
    except Exception as error:
        report.update(status='fail', error=str(error))
        raise
    finally:
        report['commands'] = len(client.records)
        report['binary_unchanged'] = hashlib.sha256(binary.read_bytes()).hexdigest() == report['binary_sha256']
        try:
            client.close()
        except Exception as error:
            report.update(status='fail', shutdown_error=str(error))
            raise
        finally:
            save(output / 'report.json', report)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--gpu', action='store_true', help='Use actual configured GPU construction; no fallback')
    args = parser.parse_args()
    output = args.out.resolve()
    assert output.is_relative_to((ROOT / 'artifacts/local').resolve()), 'Use fresh artifacts/local output'
    output.mkdir(parents=True, exist_ok=False)
    report = run(args.binary.resolve(), output, not args.gpu)
    print(json.dumps(dict(output=str(output), status=report['status'], backend=report['backend'])))


if __name__ == '__main__':
    main()
