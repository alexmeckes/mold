#!/usr/bin/env python3
"""Frozen building/creature acceptance for independent local part documents.

Never builds the engine. Requires a fresh output below artifacts/local; retained
trial evidence is read directly from its archive and never overwritten.
"""
import argparse
import copy
import hashlib
import json
import math
from pathlib import Path
import re
import struct
import tarfile

from check import Client, ROOT, save
from verify_environment_cottage import glb_check, rotate, segment_hits, write_view
from verify_planar_offset_modeling import audit

FIXTURES = ROOT / 'docs/examples/local-parts'
EVIDENCE = ROOT / 'artifacts/asset-modeling-trials/evidence.tar.gz'
TRIALS = dict(building='asset-trial-building-run-20261031-05',
              organic='asset-trial-organic-20261031-e')


def f32(value):
    return struct.unpack('f', struct.pack('f', value))[0]


def snapshot_from_html(html):
    return json.loads(re.search(r'id="mesh-data">(.*?)</script>', html, re.S).group(1))


def old_snapshot(asset, filename):
    member = 'artifacts/local/' + TRIALS[asset] + '/' + filename
    with tarfile.open(EVIDENCE) as archive:
        return snapshot_from_html(archive.extractfile(member).read().decode())


def bounds(points):
    return [[fn(p[k] for p in points) for k in range(3)] for fn in (min, max)]


def match_points(actual, expected):
    """Bijection of physical vertex positions, independent of revision-scoped IDs."""
    assert len(actual) == len(expected), (len(actual), len(expected))
    remaining = list(expected)
    worst = 0.
    for point in actual:
        error, index = min((max(abs(a-b) for a, b in zip(point, q)), i)
                           for i, q in enumerate(remaining))
        worst = max(worst, error)
        remaining.pop(index)
    return worst


def instance_points(snapshot, name):
    slots = {v for tri, fid in zip(snapshot['triangles'], snapshot['triangle_faces'])
             if fid.startswith(name + ':') for v in tri}
    return [snapshot['positions'][v] for v in sorted(slots)]


def composed_snapshot(parts, resolved, backend, revision):
    """Display/diagnostics only, using kernel physical triangulation and frames."""
    result = dict(document='local-parts-asset', revision=revision, backend=backend,
                  positions=[], triangles=[], triangle_faces=[], corner_normals=[],
                  faces=[], edges=[])
    for instance in resolved['instances']:
        name, part = instance['name'], instance['part']
        source, mesh = parts[part]['triangulation'], parts[part]['mesh']
        frame, pivot = instance['frame'], resolved['parts'][part]['pivot']
        offset = len(result['positions'])
        for p in source['positions']:
            local = [a-b for a, b in zip(p, pivot)]
            result['positions'].append([a+b for a, b in zip(rotate(frame['rotation'], local), frame['translation'])])
        for tri, fid in zip(source['triangles'], source['triangle_faces']):
            result['triangles'].append([v+offset for v in tri])
            result['triangle_faces'].append(name + ':' + str(fid))
            a, b, c = [source['positions'][v] for v in tri]
            u, v = [[y-x for x, y in zip(a, q)] for q in (b, c)]
            n = [u[1]*v[2]-u[2]*v[1], u[2]*v[0]-u[0]*v[2], u[0]*v[1]-u[1]*v[0]]
            length = math.sqrt(sum(x*x for x in n))
            assert length > 0
            normal = rotate(frame['rotation'], [x/length for x in n])
            result['corner_normals'].append([normal]*3)
        result['faces'].extend(dict(id=name+':'+fid, material=f['material'],
                                    instance=name, part=part)
                               for fid, f in mesh['faces'].items())
        # Triangulation uses PolyMesh's vertex iteration order, as ordinary view.
        # JSON object keys can sort lexically; Rust's BTreeMap sorts u64 IDs.
        slots = {vid: i+offset for i, vid in enumerate(sorted(mesh['vertices'], key=int))}
        result['edges'].extend([slots[str(v)] for v in edge['vertices']]
                               for edge in mesh['edges'].values())
    result['edge_count'] = len(result['edges'])
    return result


def building_checks(parts, snapshot, height, spec):
    reports = {name: audit(value['mesh']) for name, value in parts.items()}
    assert all(r['boundary_edges'] == 0 and r['components'] == 1 and r['signed_volume'] > 0
               for r in reports.values()), reports
    tolerance = spec['position_tolerance']
    wall = parts['wall']['mesh']
    expected_volume = (5*height-1*2.1-1.2*1.1)*.24
    assert abs(reports['wall']['signed_volume']-expected_volume) < tolerance
    wall_bounds = bounds(list(wall['vertices'].values()))
    assert max(abs(a-b) for p, q in zip(wall_bounds, [[-2.5,-.24,0],[2.5,0,height]])
               for a, b in zip(p, q)) < tolerance
    probes = []
    for x, z, expected in [(-1.2,1,False),(1,1.5,False),(1.4,1.5,False),
                            (0,1,True),(-2,1,True),(1.2,2.5,True)]:
        hits = segment_hits(snapshot, [x,-.5,z], [x,.1,z], prefix='wall:')
        assert bool(hits) == expected, (x, z, hits)
        probes.append(dict(x=x, z=z, wall_hit=bool(hits)))
    door = instance_points(snapshot, 'door_leaf')
    assert any(abs(p[1]+.155) < tolerance for p in door), 'original recessed panel depth'
    dimension_errors = {}
    world_endpoint_checks = {}
    for part in spec['parts']:
        if part['name'] == 'wall':
            continue
        mesh = parts[part['name']]['mesh']
        b = bounds(list(mesh['vertices'].values()))
        size = part['program']['steps'][0]['action']['surface']['size']
        error = max(abs(x-(-s/2 if end == 0 else s/2))
                    for end, p in enumerate(b) for x, s in zip(p, size))
        assert error < tolerance, (part['name'], error)
        dimension_errors[part['name']] = error
        instance = next(i for i in spec['instances'] if i['part'] == part['name'])
        center = list(instance['placement']['frame']['translation'])
        if part['name'] == 'cornice':
            center[2] = height-.06
        expected_bounds = [[c+sign*s/2 for c, s in zip(center, size)] for sign in (-1, 1)]
        actual_bounds = bounds(instance_points(snapshot, instance['name']))
        endpoint_error = max(abs(a-b) for p, q in zip(actual_bounds, expected_bounds)
                             for a, b in zip(p, q))
        assert endpoint_error < tolerance, (part['name'], endpoint_error)
        world_endpoint_checks[part['name']] = dict(authored_center=center,
            authored_bounds=expected_bounds, actual_bounds=actual_bounds,
            max_coordinate_error=endpoint_error)
    return dict(part_audits=reports, wall_bounds=wall_bounds,
                expected_wall_volume=expected_volume, opening_probes=probes,
                door_recess_depth=.025, local_box_bounds_errors=dimension_errors,
                authored_world_box_endpoints=world_endpoint_checks)


def organic_checks(source, muzzle, final, eye, spec):
    pts = list(source['vertices'].values())
    assert bounds(pts) == [[-1.,f32(-.7),0.],[1.,f32(.7),2.]]
    pins = lambda mesh: sorted(p for p in mesh['vertices'].values() if p[2] in (0.,2.))
    assert len(pins(source)) == 32 and pins(source) == pins(muzzle) == pins(final)
    forward = min(p[1] for p in pts)-min(p[1] for p in muzzle['vertices'].values())
    assert forward >= .1
    a, b = audit(muzzle), audit(final)
    relative = abs(a['signed_volume']-b['signed_volume'])/a['signed_volume']
    assert relative <= 2e-6
    points = list(final['vertices'].values())
    symmetry = max(min(math.dist([-p[0],p[1],p[2]], q) for q in points) for p in points)
    assert symmetry <= .0001
    eye_points = list(eye['vertices'].values())
    expected = [[f32(p[0]), f32(p[1]), f32(section['origin'][2])]
                for section in spec['parts'][1]['program']['steps'][0]['action']['sections']
                for p in section['outer']['points']]
    assert match_points(eye_points, expected) == 0
    for mesh in (source, muzzle, final, eye):
        check = audit(mesh)
        assert check['boundary_edges'] == 0 and check['components'] == 1 and check['signed_volume'] > 0
    return dict(source_bounds=bounds(pts), forward_silhouette_displacement=forward,
                exact_pinned_vertices=32, relative_volume_error=relative,
                symmetry_error=symmetry, eye_vertices=len(eye_points),
                local_eye_authored_f32_error=0, eye_bounds=bounds(eye_points))


def compare_retained(asset, label, snapshot, spec, record_differences=False):
    old = old_snapshot(asset, label+'-assembled.html' if asset == 'building' else 'creature-assembled.html')
    errors = {i['name']: match_points(instance_points(snapshot, i['name']),
                                      instance_points(old, i['name']))
              for i in spec['instances']}
    assert len(snapshot['triangles']) == len(old['triangles'])
    if asset == 'building':
        passed = max(errors.values()) < spec['position_tolerance']
        if not record_differences:
            assert passed, errors
        return dict(comparison_pass=passed, position_tolerance=spec['position_tolerance'],
                    per_instance_max_coordinate_error=errors,
                    rendered_triangles=len(snapshot['triangles']))
    assert errors['head'] == 0, errors
    # The old eye was authored at z=-.5. Bound precisely that changed f32
    # conversion, rather than requiring its avoidable staging error to persist.
    sections = spec['parts'][1]['program']['steps'][0]['action']['sections']
    bound = max(abs(f32(s['origin'][2])-(f32(s['origin'][2]-.5)+.5)) for s in sections)
    assert max(errors.values()) <= bound+1e-12, (errors, bound)
    return dict(per_instance_max_coordinate_error=errors,
                original_eye_staging_f32_difference_bound=bound,
                source_controls_and_final_instance_frames_preserved=True,
                rendered_triangles=len(snapshot['triangles']))


def run(asset, binary, output, reference, record_differences=False):
    output.mkdir()
    spec = json.loads((FIXTURES/(asset+'.json')).read_text())
    report = dict(status='running', asset=asset, optimization='paused', checks={},
                  record_comparison_differences=record_differences,
                  binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                  fixture_sha256=hashlib.sha256((FIXTURES/(asset+'.json')).read_bytes()).hexdigest(),
                  retained_evidence_sha256=hashlib.sha256(EVIDENCE.read_bytes()).hexdigest())
    client = Client(binary, output, reference, recording_mode='jsonl', response_timeout=180)
    try:
        caps = client.call(dict(command='capabilities'))
        assert (caps['backend'] == 'explicit-reference') == reference
        if not reference:
            assert caps['adapter']
        report['backend'] = dict(name=caps['backend'], adapter=caps.get('adapter'))
        # Discover just the envelopes consumed here, once per session.
        for name in ('asset_begin','asset_apply','asset_get_mesh','asset_assemble',
                     'asset_save','asset_load','asset_export_glb'):
            description = client.call(dict(command='describe_command', command_name=name))
            assert description['request_schema']
        client.call(dict(command='asset_begin', expected_revision=0))

        def inspect():
            return client.call(dict(command='asset_inspect'))

        def apply(request_id, commands):
            return client.call(dict(command='asset_apply', expected_revision=inspect()['revision'],
                                    request_id=request_id, commands=commands))

        def get_parts():
            return {part['name']: client.call(dict(command='asset_get_mesh', part=part['name']))
                    for part in spec['parts']}

        def export(label, parts):
            current = inspect()
            resolved = client.call(dict(command='asset_assemble'))['assembly']
            assert len(resolved['parts']) == len(spec['parts'])
            assert len(resolved['instances']) == len(spec['instances'])
            snapshot = composed_snapshot(parts, resolved, caps['backend'], current['revision'])
            save(output/(label+'.snapshot.json'), snapshot)
            save(output/(label+'.resolved.json'), resolved)
            write_view(output/(label+'.html'), snapshot, spec['materials'])
            html = output/(label+'.html')
            html.write_text(html.read_text().replace('Cottage environment', asset.title()+' local parts'))
            client.call(dict(command='asset_export_glb', path=str(output/(label+'.glb')),
                             options=dict(materials=spec['materials'])))
            report['checks'][label+'-export'] = glb_check(output/(label+'.glb'), resolved)
            report['checks'][label+'-retained-comparison'] = compare_retained(
                asset, label, snapshot, spec, record_differences)
            return snapshot, resolved

        apply('define-local-parts', [dict(command='define_part', **p) for p in spec['parts']]+
              [dict(command='set_instances', instances=spec['instances'])])
        initial = get_parts()
        assert len({p['document_id'] for p in initial.values()}) == len(initial)
        report['checks']['independent_documents'] = len(initial)
        if asset == 'building':
            snapshot, baseline = export('baseline', initial)
            report['checks']['baseline'] = building_checks(initial, snapshot, 3., spec)
            client.call(dict(command='asset_save', path=str(output/'baseline.native.json')))
            instances = copy.deepcopy(spec['instances'])
            next(i for i in instances if i['name'] == 'cornice')['placement']['frame']['translation'][2] = spec['changed_height']-.06
            edits = [dict(command='edit_part', part='wall', commands=[
                dict(command='set_parameters', values=dict(wall_height=spec['changed_height']))]),
                dict(command='set_instances', instances=instances)]
            apply('isolated-wall-height', edits)
            changed = get_parts()
            untouched = [name for name in initial if name != 'wall']
            assert all(initial[n]['mesh'] == changed[n]['mesh'] and
                       initial[n]['part_revision'] == changed[n]['part_revision'] for n in untouched)
            report['checks']['isolated_edit_unchanged_parts'] = untouched
            snapshot, assembled = export('taller', changed)
            report['checks']['taller'] = building_checks(changed, snapshot, 3.3, spec)
            reopen_meshes, reopen_assembly = initial, baseline
            save_label = 'baseline'
        else:
            apply('head-muzzle', [dict(command='edit_part', part='head', commands=[
                dict(command='replace_program', program=spec['head_muzzle'])])])
            muzzle = get_parts()
            client.call(dict(command='asset_save', path=str(output/'muzzle.native.json')))
            reopen_assembly = client.call(dict(command='asset_assemble'))['assembly']
            edits = [dict(command='edit_part', part='head', commands=[
                dict(command='replace_program', program=spec['head_relax'])])]
            apply('isolated-head-relax', edits)
            changed = get_parts()
            assert initial['eye']['mesh'] == changed['eye']['mesh']
            assert initial['eye']['part_revision'] == changed['eye']['part_revision']
            report['checks']['organic'] = organic_checks(initial['head']['mesh'], muzzle['head']['mesh'],
                changed['head']['mesh'], changed['eye']['mesh'], spec)
            report['checks']['isolated_edit_unchanged_parts'] = ['eye']
            _, assembled = export('final', changed)
            eyes = [i for i in assembled['instances'] if i['part'] == 'eye']
            assert len(eyes) == 2 and [i['frame']['translation'] for i in eyes] == [
                [f32(x) for x in c] for c in spec['brief']['eyes']['centers']]
            report['checks']['eye_part_reused_instances'] = [i['name'] for i in eyes]
            reopen_meshes, save_label = muzzle, 'muzzle'
        client.call(dict(command='asset_load', expected_revision=inspect()['revision'],
                         path=str(output/(save_label+'.native.json'))))
        reopened = get_parts()
        assert all(reopened[n]['mesh'] == value['mesh'] for n, value in reopen_meshes.items())
        assert client.call(dict(command='asset_assemble'))['assembly'] == reopen_assembly
        apply('reopened-same-edit', edits)
        after = get_parts()
        assert all(after[n]['mesh'] == value['mesh'] for n, value in changed.items())
        assert client.call(dict(command='asset_assemble'))['assembly'] == assembled
        client.call(dict(command='asset_save', path=str(output/'final.native.json')))
        report['checks']['one_native_reopen_and_same_edit_exact'] = True
        save(output/'final.parts.json', after)
        report['limitations'] = [
            'Separate overlapping rigid instances; no welding, union, or clearance certification.',
            'Coarse sampled ordinary f32 polygons; no analytic or limit-surface claim.',
            'No performance measurements; topology planning and publication validation remain CPU work.',
            'One native reopen per asset; no exhaustive history matrix.']
        if reference:
            report['limitations'].append('CPU reference execution only; this run makes no GPU claim.')
        comparison_difference = any(isinstance(check, dict) and check.get('comparison_pass') is False
                                    for check in report['checks'].values())
        report['status'] = 'authored_geometry_pass_comparison_difference' if comparison_difference else 'pass'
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
            save(output/'report.json', report)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--asset', choices=['all','building','organic'], default='all')
    parser.add_argument('--gpu', action='store_true', help='Actual configured GPU executor; no fallback')
    parser.add_argument('--record-comparison-differences', action='store_true',
                        help='Record failed retained-building comparisons and continue independent authored checks')
    args = parser.parse_args()
    output = args.out.resolve()
    assert output.is_relative_to((ROOT/'artifacts/local').resolve()), 'Use a fresh artifacts/local directory'
    output.mkdir(parents=True, exist_ok=False)
    names = ['building','organic'] if args.asset == 'all' else [args.asset]
    reports = {name: run(name, args.binary.resolve(), output/name, not args.gpu,
                         args.record_comparison_differences) for name in names}
    status = 'pass' if all(r['status'] == 'pass' for r in reports.values()) else 'authored_geometry_pass_comparison_difference'
    save(output/'summary.json', dict(status=status, assets={name: r['status'] for name, r in reports.items()},
                                    executor='actual-gpu' if args.gpu else 'explicit-reference'))
    print(json.dumps(dict(output=str(output), assets=names, status=status)))


if __name__ == '__main__':
    main()
