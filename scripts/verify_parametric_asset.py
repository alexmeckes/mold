#!/usr/bin/env python3
"""Verify a shared-parameter 13-part building; never builds or overwrites evidence."""
import argparse
import copy
import hashlib
import json
from pathlib import Path
import tarfile

from check import Client, ROOT, save
from verify_environment_cottage import glb_check, segment_hits, write_view
from verify_local_parts import bounds, composed_snapshot, instance_points, match_points
from verify_planar_offset_modeling import audit

FIXTURE = ROOT / 'docs/examples/parametric-assets/building.json'
BASELINE = ROOT / 'docs/examples/local-parts/building.json'
EVIDENCE = ROOT / 'artifacts/local-parts/evidence.tar.gz'
BASELINE_MEMBER = 'runs/building-continuation-2/building/baseline.snapshot.json'
AFFECTED = ['cornice', 'wall', 'window_bottom', 'window_sill', 'window_top']
MOVED = ['cornice', 'window_left_jamb', 'window_right_jamb']


def geometry_checks(parts, snapshot, width, height, baseline):
    """Independent authored arithmetic; no evaluation of the fixture's graph."""
    tolerance = baseline['position_tolerance']
    window_width = width - 3.8
    reports = {name: audit(part['mesh']) for name, part in parts.items()}
    assert all(r['boundary_edges'] == 0 and r['components'] == 1 and r['signed_volume'] > 0
               for r in reports.values()), reports
    expected_volume = (width * height - 1 * 2.1 - window_width * 1.1) * .24
    assert abs(reports['wall']['signed_volume'] - expected_volume) < tolerance
    actual = bounds(list(parts['wall']['mesh']['vertices'].values()))
    expected = [[-width / 2, -.24, 0], [width / 2, 0, height]]
    assert max(abs(a - b) for p, q in zip(actual, expected) for a, b in zip(p, q)) < tolerance
    probes = []
    left, right = 1.2 - window_width / 2, 1.2 + window_width / 2
    for x, z, hit in [(-1.2, 1, False), (1.2, 1.55, False),
                      (left + .02, 1.55, False), (right - .02, 1.55, False),
                      (left - .02, 1.55, True), (right + .02, 1.55, True),
                      (1.2, .98, True), (1.2, 2.12, True), (0, 1, True),
                      (-width / 2 + .05, height - .05, True)]:
        hits = segment_hits(snapshot, [x, -.5, z], [x, .1, z], prefix='wall:')
        assert bool(hits) == hit, (x, z, hit, hits)
        probes.append(dict(x=x, z=z, wall_hit=bool(hits)))
    endpoints = {}
    for part in baseline['parts']:
        name = part['name']
        if name == 'wall':
            continue
        size = list(part['program']['steps'][0]['action']['surface']['size'])
        center = list(next(i for i in baseline['instances'] if i['part'] == name)
                      ['placement']['frame']['translation'])
        if name in ('window_top', 'window_bottom'):
            size[0] = window_width + .16
        elif name == 'window_sill':
            size[0] = window_width + .28
        elif name == 'cornice':
            size[0], center[2] = width + .12, height - .06
        elif name == 'window_left_jamb':
            center[0] = left - .04
        elif name == 'window_right_jamb':
            center[0] = right + .04
        local = bounds(list(parts[name]['mesh']['vertices'].values()))
        local_error = max(abs(a - sign * s / 2) for sign, p in zip((-1, 1), local)
                          for a, s in zip(p, size))
        expected = [[c + sign * s / 2 for c, s in zip(center, size)] for sign in (-1, 1)]
        actual = bounds(instance_points(snapshot, name))
        error = max(abs(a - b) for p, q in zip(actual, expected) for a, b in zip(p, q))
        assert max(local_error, error) < tolerance, (name, local_error, error)
        endpoints[name] = dict(expected_bounds=expected, actual_bounds=actual,
                               local_bound_error=local_error, world_bound_error=error)
    assert any(abs(p[1] + .155) < tolerance for p in instance_points(snapshot, 'door_leaf'))
    return dict(wall_bounds=bounds(list(parts['wall']['mesh']['vertices'].values())),
                expected_wall_volume=expected_volume, window_width=window_width,
                opening_probes=probes, part_audits=reports, authored_endpoints=endpoints,
                position_tolerance=tolerance)


def retained_baseline_check(snapshot, tolerance):
    with tarfile.open(EVIDENCE) as archive:
        old = json.load(archive.extractfile(BASELINE_MEMBER))
    errors = {name: match_points(instance_points(snapshot, name), instance_points(old, name))
              for name in {f['instance'] for f in snapshot['faces']}}
    assert len(snapshot['triangles']) == len(old['triangles'])
    assert max(errors.values()) < tolerance, errors
    return dict(archive=str(EVIDENCE.relative_to(ROOT)), member=BASELINE_MEMBER,
                sha256=hashlib.sha256(EVIDENCE.read_bytes()).hexdigest(),
                per_instance_coordinate_errors=errors, position_tolerance=tolerance)


def retained_definition(inspection):
    """Native recovery must preserve authored graph and evaluated f64 values exactly."""
    result = {key: inspection[key] for key in
              ('parametric', 'evaluated_parameters', 'dependency_graph', 'instances')}
    result['parts'] = {name: {key: part[key] for key in ('program', 'sockets')}
                       for name, part in inspection['parts'].items()}
    return result


def run(binary, output, reference):
    spec = json.loads(FIXTURE.read_text())
    original = json.loads(BASELINE.read_text())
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
        for name in ('asset_begin', 'asset_apply', 'asset_preview', 'asset_inspect',
                     'asset_get_mesh', 'asset_assemble', 'asset_undo', 'asset_redo',
                     'asset_save', 'asset_load', 'asset_export_glb'):
            assert client.call(dict(command='describe_command', command_name=name))['request_schema']
        client.call(dict(command='asset_begin', expected_revision=0))

        def inspect():
            return client.call(dict(command='asset_inspect'))

        def apply(request_id, commands, ok=True, expected_revision=None):
            revision = inspect()['revision'] if expected_revision is None else expected_revision
            return client.call(dict(command='asset_apply', expected_revision=revision,
                                    request_id=request_id, commands=commands), ok=ok)

        def meshes():
            return {p['name']: client.call(dict(command='asset_get_mesh', part=p['name']))
                    for p in spec['parts']}

        def assembly():
            return client.call(dict(command='asset_assemble'))['assembly']

        def export(label, parts):
            resolved = assembly()
            assert len(resolved['parts']) == len(resolved['instances']) == 13
            snapshot = composed_snapshot(parts, resolved, caps['backend'], inspect()['revision'])
            save(output / (label + '.snapshot.json'), snapshot)
            write_view(output / (label + '.html'), snapshot, spec['materials'])
            html = output / (label + '.html')
            html.write_text(html.read_text().replace('Cottage environment', 'Parametric building ' + label))
            client.call(dict(command='asset_export_glb', path=str(output / (label + '.glb')),
                             options=dict(materials=spec['materials'])))
            report['checks'][label + '_glb'] = glb_check(output / (label + '.glb'), resolved)
            return snapshot, resolved

        apply('define-parametric-building', [dict(command='define_part', **p) for p in spec['parts']] +
              [dict(command='set_instances', instances=spec['instances']),
               dict(command='set_parametric', definition=spec['parametric'])])
        initial = meshes()
        baseline_inspect = inspect()
        assert len({v['document_id'] for v in initial.values()}) == 13
        assert baseline_inspect['evaluated_parameters']['window_width'] == 5.0 - 3.8
        snapshot, initial_assembly = export('baseline', initial)
        report['checks']['baseline'] = geometry_checks(initial, snapshot, 5., 3., original)
        report['checks']['retained_local_baseline'] = retained_baseline_check(snapshot, original['position_tolerance'])
        client.call(dict(command='asset_save', path=str(output / 'baseline.native.json')))
        edits = [dict(command='set_asset_parameters', values=spec['edited_parameters'])]
        preview = client.call(dict(command='asset_preview', expected_revision=baseline_inspect['revision'],
                                   commands=edits))
        assert preview['valid'] and preview['diagnostic'] is None, preview
        assert sorted(preview['changes']['affected_parts']) == AFFECTED, preview
        assert sorted(preview['changes']['moved_instances']) == MOVED, preview
        assert preview['changes']['changed_sockets'] == ['wall.cornice_anchor'], preview
        assert preview['changes']['socket_changes'] == [dict(part='wall', socket='cornice_anchor')], preview
        assert inspect() == baseline_inspect and assembly() == initial_assembly
        assert {n: p['mesh'] for n, p in meshes().items()} == {n: p['mesh'] for n, p in initial.items()}
        report['checks']['preview_no_publication'] = preview
        apply('shared-width-height', edits, expected_revision=preview['revision'])
        changed, changed_inspect = meshes(), inspect()
        snapshot, changed_assembly = export('edited', changed)
        report['checks']['edited'] = geometry_checks(changed, snapshot, 5.6, 3.3, original)
        untouched = sorted(set(initial) - set(AFFECTED))
        for name in untouched:
            assert all(initial[name][k] == changed[name][k] for k in
                       ('document_id', 'part_revision', 'mesh', 'triangulation')), name
        before_instances = {i['name']: i for i in initial_assembly['instances']}
        after_instances = {i['name']: i for i in changed_assembly['instances']}
        for name in before_instances.keys() - set(MOVED):
            assert before_instances[name] == after_instances[name], name
        for name in initial:
            assert (initial[name]['mesh'] != changed[name]['mesh']) == (name in AFFECTED), name
        assert next(i for i in changed_inspect['instances'] if i['name'] == 'cornice')['placement']['kind'] == 'snap'
        assert after_instances['cornice']['frame']['translation'][2] != before_instances['cornice']['frame']['translation'][2]
        report['checks']['unchanged_sources_exact'] = untouched
        report['checks']['unchanged_instance_frames_exact'] = sorted(before_instances.keys() - set(MOVED))
        report['checks']['socket_follow'] = dict(
            before=before_instances['cornice']['frame'], after=after_instances['cornice']['frame'],
            placement=next(i for i in changed_inspect['instances'] if i['name'] == 'cornice')['placement'])

        # Both rejected candidates must leave the entire published asset untouched.
        cycle = copy.deepcopy(spec['parametric'])
        cycle['derived']['window_width'] = dict(kind='reference', name='window_half_width')
        invalid = [
            ('cycle', [dict(command='set_parametric', definition=cycle)]),
            ('geometry', [dict(command='set_asset_parameters', values=spec['invalid_geometry_parameters'])])]
        for label, commands in invalid:
            preview = client.call(dict(command='asset_preview', expected_revision=changed_inspect['revision'],
                                       commands=commands))
            assert not preview['valid'] and preview['diagnostic'] and preview['changes'] is None, preview
            if label == 'geometry':
                assert preview['diagnostic']['part'] == 'wall', preview
                assert preview['diagnostic']['source']['step'] == 'wall_outline', preview
            rejected = apply('reject-' + label, commands, ok=False,
                             expected_revision=changed_inspect['revision'])
            assert inspect() == changed_inspect and assembly() == changed_assembly
            assert all(p['mesh'] == changed[n]['mesh'] for n, p in meshes().items())
            report['checks'][label + '_rejection_no_publication'] = dict(preview=preview, apply=rejected)

        client.call(dict(command='asset_undo', expected_revision=inspect()['revision']))
        assert all(p['mesh'] == initial[n]['mesh'] for n, p in meshes().items())
        assert assembly() == initial_assembly
        assert retained_definition(inspect()) == retained_definition(baseline_inspect)
        client.call(dict(command='asset_redo', expected_revision=inspect()['revision']))
        assert all(p['mesh'] == changed[n]['mesh'] for n, p in meshes().items())
        assert assembly() == changed_assembly
        assert retained_definition(inspect()) == retained_definition(changed_inspect)
        report['checks']['one_undo_redo_exact'] = True
        client.call(dict(command='asset_load', expected_revision=inspect()['revision'],
                         path=str(output / 'baseline.native.json')))
        assert all(p['mesh'] == initial[n]['mesh'] for n, p in meshes().items())
        assert assembly() == initial_assembly
        assert retained_definition(inspect()) == retained_definition(baseline_inspect)
        apply('reopened-shared-width-height', edits)
        final = meshes()
        assert all(p['mesh'] == changed[n]['mesh'] for n, p in final.items())
        assert assembly() == changed_assembly
        assert retained_definition(inspect()) == retained_definition(changed_inspect)
        report['checks']['one_reopen_and_same_guarded_edit_exact'] = True
        save(output / 'final.parts.json', final)
        save(output / 'final.inspection.json', inspect())
        report['limitations'] = [
            'Independent overlapping parts; no weld, union, or all-parts clearance certificate.',
            'Ordinary represented f32 meshes; authored expressions remain f64.',
            'One building fixture, undo/redo pair, and native reopen; no performance measurements.']
        if reference:
            report['limitations'].append('CPU reference only; this run makes no GPU claim.')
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
    parser.add_argument('--gpu', action='store_true', help='Use the actual configured GPU; no fallback')
    args = parser.parse_args()
    output = args.out.resolve()
    assert output.is_relative_to((ROOT / 'artifacts/local').resolve()), 'Use fresh artifacts/local output'
    output.mkdir(parents=True, exist_ok=False)
    report = run(args.binary.resolve(), output, not args.gpu)
    print(json.dumps(dict(output=str(output), status=report['status'], backend=report['backend'])))


if __name__ == '__main__':
    main()
