#!/usr/bin/env python3
"""One CPU reference curved asset-pattern workflow; never builds or replaces evidence."""
import argparse
import hashlib
import itertools
import json
import math
from pathlib import Path
import struct
import traceback

from check import Client, ROOT, save
from verify_asset_patterns import definition
from verify_environment_cottage import glb_check, write_view
from verify_local_parts import bounds, composed_snapshot, instance_points, match_points
from verify_planar_offset_modeling import audit

FIXTURE = ROOT / 'docs/examples/curve-asset-patterns/railing.json'


def norm(vector):
    length = math.sqrt(sum(x*x for x in vector))
    assert length > 0
    return [x/length for x in vector]


def curve_points(bend):
    """Independent authored cubic evaluation, with exactly 24 fixed intervals."""
    controls = [[0., 0., 1.25], [1.2, bend, 1.25], [2.8, bend, 1.25], [4., 0., 1.25]]
    return [[sum(weight*p[k] for weight, p in zip(
        [(1-t)**3, 3*(1-t)**2*t, 3*(1-t)*t*t, t**3], controls)) for k in range(3)]
        for t in (i/24 for i in range(25))]


def station_oracle(bend, spacing):
    """Distance over authored cubic samples, without consulting kernel planners."""
    points = curve_points(bend)
    chords = [[b-a for a, b in zip(first, second)] for first, second in zip(points, points[1:])]
    lengths = [math.sqrt(sum(x*x for x in chord)) for chord in chords]
    total = sum(lengths)
    count = math.floor((total-.50)/spacing)+1
    stations = []
    for i in range(count):
        distance = .25+i*spacing
        accumulated = 0.
        for segment, length in enumerate(lengths):
            if distance <= accumulated+length or segment == len(lengths)-1:
                tangent = [x/length for x in chords[segment]]
                position = [p+(distance-accumulated)*t for p, t in zip(points[segment], tangent)]
                # Source X follows the chord, local Z remains global Z; roll is zero.
                x, y, _ = tangent
                rotation = [[x, -y, 0.], [y, x, 0.], [0., 0., 1.]]
                stations.append(dict(index=i, distance=distance, position=position,
                                     tangent=tangent, rotation=rotation))
                break
            accumulated += length
    assert stations[-1]['distance'] <= total-.25
    assert stations[-1]['distance']+spacing > total-.25
    return points, total, stations


def rail_oracle(points):
    """Planar square rings use unit-chord bisectors, distinct from post frames."""
    directions = [norm([b-a for a, b in zip(first, second)])
                  for first, second in zip(points, points[1:])]
    tangents = [directions[0]] + [norm([a+b for a, b in zip(first, second)])
                                for first, second in zip(directions, directions[1:])] + [directions[-1]]
    rings, left, right = [], [], []
    for point, tangent in zip(points, tangents):
        normal = [-tangent[1], tangent[0], 0.]
        left.append([point[k]+.05*normal[k] for k in range(2)])
        right.append([point[k]-.05*normal[k] for k in range(2)])
        rings.extend([[point[k]+side*.05*normal[k]+(height*.05 if k == 2 else 0.)
                       for k in range(3)] for side, height in itertools.product((-1, 1), repeat=2)])
    polygon = left+right[::-1]
    area = abs(sum(a[0]*b[1]-a[1]*b[0] for a, b in zip(polygon, polygon[1:]+polygon[:1])))/2
    return rings, .1*area


def post_corners(station=None):
    local = [[x, y, -.65+z] for x, y, z in itertools.product((-.035, .035),
                                                          (-.035, .035), (-.55, .55))]
    if station is None:
        return local
    return [[station['position'][k]+sum(station['rotation'][k][j]*p[j] for j in range(3))
             for k in range(3)] for p in local]


def square(station):
    return [[station['position'][k]+sum(station['rotation'][k][j]*p[j] for j in range(2))
             for k in range(2)] for p in [(-.035, -.035), (.035, -.035), (.035, .035), (-.035, .035)]]


def selected_post_gap(first, second):
    """Independent 2D convex-square distance; fixture squares are disjoint."""
    def point_segment(p, a, b):
        delta = [y-x for x, y in zip(a, b)]
        t = max(0., min(1., sum((p[k]-a[k])*delta[k] for k in range(2))/sum(x*x for x in delta)))
        return math.sqrt(sum((p[k]-a[k]-t*delta[k])**2 for k in range(2)))
    a, b = square(first), square(second)
    # These particular squares are strictly separated on X; no segment crossing.
    assert max(p[0] for p in a) < min(p[0] for p in b)
    return min(point_segment(p, q, r) for vertices, edges in ((a, b), (b, a))
               for p in vertices for q, r in zip(edges, edges[1:]+edges[:1]))


def geometry_checks(parts, snapshot, resolved, path_report, bend, spacing, spec):
    tolerance, station_tolerance = spec['position_tolerance'], spec['station_tolerance']
    points, length, expected = station_oracle(bend, spacing)
    assert len(expected) == (5 if bend == .5 else 7)
    assert path_report['source_document_id'] == parts['rail']['document_id']
    assert path_report['source_revision'] == parts['rail']['part_revision']
    assert path_report['instance_part'] == 'post'
    assert path_report['instance_document_id'] == parts['post']['document_id']
    assert path_report['instance_revision'] == parts['post']['part_revision']
    assert path_report['resource'] == spec['patterns'][0]['pattern']['resource']
    assert abs(path_report['length']-length) < station_tolerance
    assert len(path_report['stations']) == len(expected)
    frames = {i['name']: i['frame'] for i in resolved['instances']}
    assert set(frames) == {'handrail'} | {f'posts[{i}]' for i in range(len(expected))}
    station_errors, world_errors, up_errors = {}, {}, {}
    for wanted, actual in zip(expected, path_report['stations']):
        i = wanted['index']
        name = f'posts[{i}]'
        assert actual['index'] == i and actual['instance'] == name
        error = max(abs(actual['distance']-wanted['distance']),
                    *(abs(a-b) for key in ('position', 'tangent') for a, b in zip(actual[key], wanted[key])))
        assert error < station_tolerance, (name, error)
        station_errors[name] = error
        assert actual['frame'] == frames[name]
        assert max(abs(a-b) for a, b in zip(frames[name]['translation'], wanted['position'])) < tolerance
        assert max(abs(a-b) for row, expected_row in zip(frames[name]['rotation'], wanted['rotation'])
                   for a, b in zip(row, expected_row)) < tolerance
        # Every local Z axis is upright, and the expected full matrix checks zero roll.
        up_errors[name] = max(abs(row[2]-axis) for row, axis in zip(
            frames[name]['rotation'], [0., 0., 1.]))
        assert up_errors[name] < tolerance
        world_errors[name] = match_points(instance_points(snapshot, name), post_corners(wanted))
        assert world_errors[name] < tolerance
    audits = {name: audit(part['mesh']) for name, part in parts.items()}
    assert all(value['components'] == 1 and value['boundary_edges'] == 0
               and value['euler_characteristic'] == 2 for value in audits.values())
    rail_points, rail_volume = rail_oracle(points)
    rail_error = match_points(list(parts['rail']['mesh']['vertices'].values()), rail_points)
    post_error = match_points(list(parts['post']['mesh']['vertices'].values()), post_corners())
    assert max(rail_error, post_error) < tolerance
    volumes = dict(rail=rail_volume, post=.07*.07*1.10)
    volume_errors = {name: abs(audits[name]['signed_volume']-volume) for name, volume in volumes.items()}
    assert max(volume_errors.values()) < spec['volume_tolerance']
    gap = selected_post_gap(expected[0], expected[1])
    assert gap > .45
    return dict(count=len(expected), authored_sample_stations=25, length=length,
                station_errors=station_errors, post_world_corner_errors=world_errors,
                upright_axis_errors=up_errors, maximum_upright_axis_error=max(up_errors.values()),
                source_corner_errors=dict(rail=rail_error, post=post_error), volume_errors=volume_errors,
                part_audits=audits, selected_adjacent_gap=gap, selected_post_rail_gap=.05,
                overall_bounds=bounds(snapshot['positions']), position_tolerance=tolerance,
                station_tolerance=station_tolerance, volume_tolerance=spec['volume_tolerance'])


def export_check(path, resolved, parts, tolerance):
    report = glb_check(path, resolved)
    data = path.read_bytes()
    size = struct.unpack_from('<I', data, 12)[0]
    document = json.loads(data[20:20+size])
    binary = 28+size
    nodes = {n['name']: n for n in document['nodes'] if 'mesh' in n}
    errors = {}
    for mesh in document['meshes']:
        positions = set()
        for primitive in mesh['primitives']:
            accessor = document['accessors'][primitive['attributes']['POSITION']]
            assert accessor['componentType'] == 5126 and accessor['type'] == 'VEC3'
            view = document['bufferViews'][accessor['bufferView']]
            offset = binary+view.get('byteOffset', 0)+accessor.get('byteOffset', 0)
            for i in range(accessor['count']):
                positions.add(struct.unpack_from('<fff', data, offset+i*view.get('byteStride', 12)))
        errors[mesh['name']] = match_points(list(positions), list(parts[mesh['name']]['mesh']['vertices'].values()))
        assert errors[mesh['name']] < tolerance
    for instance in resolved['instances']:
        r, t = instance['frame']['rotation'], instance['frame']['translation']
        assert nodes[instance['name']]['matrix'] == [r[0][0], r[1][0], r[2][0], 0.,
            r[0][1], r[1][1], r[2][1], 0., r[0][2], r[1][2], r[2][2], 0., *t, 1.]
    reused = {node['mesh'] for name, node in nodes.items() if name.startswith('posts[')}
    assert len(reused) == 1
    assert len(document['meshes']) == 2
    report.update(source_position_errors=errors, shared_post_mesh=next(iter(reused)),
                  post_nodes=sum(name.startswith('posts[') for name in nodes))
    return report


def run(binary, output):
    spec = json.loads(FIXTURE.read_text())
    report = dict(status='running', optimization='paused', checks={},
                  binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                  fixture_sha256=hashlib.sha256(FIXTURE.read_bytes()).hexdigest(),
                  driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                  gates={key: spec[key] for key in ('position_tolerance', 'station_tolerance', 'volume_tolerance')})
    save(output/'frozen-fixture.json', spec)
    save(output/'report.json', report)
    client = Client(binary, output, True, recording_mode='jsonl', response_timeout=180)
    try:
        caps = client.call(dict(command='capabilities'))
        assert caps['backend'] == 'explicit-reference'
        report['backend'] = dict(name=caps['backend'], adapter=caps.get('adapter'))
        for command in ('asset_apply', 'asset_preview', 'asset_inspect_path_pattern', 'asset_inspect_clearance',
                        'asset_export_glb', 'asset_save', 'asset_load'):
            assert client.call(dict(command='describe_command', command_name=command))['request_schema']
        client.call(dict(command='schema'))
        client.call(dict(command='asset_begin', expected_revision=0))

        def inspect():
            return client.call(dict(command='asset_inspect'))

        def meshes():
            result = {}
            for part in ('rail', 'post'):
                value = client.call(dict(command='asset_get_mesh', part=part))
                del value['revision']
                result[part] = value
            return result

        def assembly():
            return client.call(dict(command='asset_assemble'))['assembly']

        def apply(request_id, commands, revision):
            return client.call(dict(command='asset_apply', expected_revision=revision,
                                    request_id=request_id, commands=commands))

        def stations():
            before = inspect()
            value = client.call(dict(command='asset_inspect_path_pattern',
                                     expected_revision=before['revision'], pattern='posts'))
            assert value['revision'] == before['revision'] and value['asset_id'] == before['asset_id']
            assert value['entity_scope'] == 'published_asset'
            assert before['path_patterns'] == {'posts': value}
            assert inspect() == before
            return value

        def export(label, parts, bend, spacing):
            inspection, resolved, current_stations = inspect(), assembly(), stations()
            assert inspection['patterns'] == spec['patterns']
            count = len(current_stations['stations'])
            assert inspection['pattern_membership'] == {
                f'posts[{i}]': dict(pattern='posts', index=[i]) for i in range(count)}
            snapshot = composed_snapshot(parts, resolved, caps['backend'], inspection['revision'])
            save(output/f'{label}.snapshot.json', snapshot)
            save(output/f'{label}.assembly.json', resolved)
            save(output/f'{label}.stations.json', current_stations)
            write_view(output/f'{label}.html', snapshot, spec['materials'])
            viewer = output/f'{label}.html'
            viewer.write_text(viewer.read_text().replace('Cottage environment', 'Curved railing '+label))
            report['checks'][label+'_geometry'] = geometry_checks(parts, snapshot, resolved, current_stations,
                                                                 bend, spacing, spec)
            client.call(dict(command='asset_export_glb', path=str(output/f'{label}.glb'),
                             options=dict(materials=spec['materials'])))
            report['checks'][label+'_glb'] = export_check(output/f'{label}.glb', resolved, parts,
                                                         spec['position_tolerance'])
            return resolved, current_stations

        def clearance(label):
            before = inspect()
            pairs = [dict(first='posts[0]', second='posts[1]', minimum_clearance=.45),
                     dict(first='posts[0]', second='handrail', minimum_clearance=.04)]
            value = client.call(dict(command='asset_inspect_clearance', expected_revision=before['revision'],
                                     params=dict(pairs=pairs)))
            assert value['revision'] == before['revision'] and value['asset_id'] == before['asset_id']
            diagnostic = value['report']
            assert diagnostic['executor'] == 'cpu_diagnostic' and diagnostic['all_clear']
            geometry = report['checks'][label+'_geometry']
            expected = [geometry['selected_adjacent_gap'], geometry['selected_post_rail_gap']]
            for pair, gap in zip(diagnostic['pairs'], expected):
                assert pair['classification'] == 'separated' and pair['clearance_pass'] is True
                assert abs(pair['minimum_surface_distance']-gap) < spec['position_tolerance']
            assert inspect() == before
            report['checks'][label+'_selected_clearance'] = value

        commands = [dict(command='define_part', **p) for p in spec['parts']] + [
            dict(command='set_instances', instances=spec['instances']),
            dict(command='set_patterns', patterns=spec['patterns']),
            dict(command='set_parametric', definition=spec['parametric'])]
        apply('define-curved-railing', commands, 0)
        initial, initial_inspect = meshes(), inspect()
        assert initial['rail']['document_id'] != initial['post']['document_id']
        initial_assembly, initial_stations = export('baseline', initial, .5, .8)
        clearance('baseline')
        client.call(dict(command='asset_save', path=str(output/'baseline.native.json')))
        edits = [dict(command='set_asset_parameters', values=spec['edited_parameters'])]
        preview = client.call(dict(command='asset_preview', expected_revision=initial_inspect['revision'], commands=edits))
        assert preview['valid'] and preview['diagnostic'] is None
        assert preview['changes']['affected_parts'] == ['rail']
        assert sorted(preview['changes']['added_instances']) == ['posts[5]', 'posts[6]']
        assert preview['changes']['removed_instances'] == []
        # Existing change reporting includes added members in moved_instances.
        assert sorted(preview['changes']['moved_instances']) == [f'posts[{i}]' for i in range(7)]
        candidate_stations = preview['changes']['path_patterns']['posts']
        assert candidate_stations['entity_scope'] == 'unpublished_asset_candidate'
        assert len(candidate_stations['stations']) == 7
        _, candidate_length, expected_stations = station_oracle(1., .6)
        assert abs(candidate_stations['length']-candidate_length) < spec['station_tolerance']
        for actual, expected in zip(candidate_stations['stations'], expected_stations):
            assert abs(actual['distance']-expected['distance']) < spec['station_tolerance']
            assert max(abs(a-b) for a, b in zip(actual['position'], expected['position'])) < spec['station_tolerance']
        assert all(old['position'] != candidate['position'] for old, candidate in zip(
            initial_stations['stations'], candidate_stations['stations']))
        assert inspect() == initial_inspect and assembly() == initial_assembly and meshes() == initial
        assert stations() == initial_stations
        report['checks']['bend_spacing_preview_no_publication'] = preview
        apply('bend-and-spacing', edits, initial_inspect['revision'])
        changed, changed_inspect = meshes(), inspect()
        changed_assembly, changed_stations = export('edited', changed, 1., .6)
        clearance('edited')
        assert initial['post'] == changed['post']
        assert initial['rail']['mesh'] != changed['rail']['mesh']
        assert initial['rail']['document_id'] == changed['rail']['document_id']
        assert initial['rail']['part_revision'] < changed['rail']['part_revision']
        assert all(old['position'] != new['position'] for old, new in zip(
            initial_stations['stations'], changed_stations['stations']))
        assert next(i for i in initial_assembly['instances'] if i['name'] == 'handrail') == next(
            i for i in changed_assembly['instances'] if i['name'] == 'handrail')
        report['checks']['unchanged_post_source_mesh_ids_revision_exact'] = True
        assert len(station_oracle(1., .8)[2]) == 5
        report['checks']['shared_curve_dependency_and_spacing_count'] = dict(
            before=5, after=7, edited_bend_with_original_spacing=5)
        client.call(dict(command='asset_undo', expected_revision=inspect()['revision']))
        assert meshes() == initial and assembly() == initial_assembly
        assert definition(inspect()) == definition(initial_inspect)
        client.call(dict(command='asset_redo', expected_revision=inspect()['revision']))
        assert meshes() == changed and assembly() == changed_assembly
        assert definition(inspect()) == definition(changed_inspect)
        report['checks']['one_undo_redo_exact'] = True
        client.call(dict(command='asset_load', expected_revision=inspect()['revision'],
                         path=str(output/'baseline.native.json')))
        assert meshes() == initial and assembly() == initial_assembly
        assert definition(inspect()) == definition(initial_inspect)
        apply('reopened-bend-and-spacing', edits, inspect()['revision'])
        assert meshes() == changed and assembly() == changed_assembly
        assert definition(inspect()) == definition(changed_inspect)
        reopened_stations = stations()
        assert {k: v for k, v in reopened_stations.items() if k != 'revision'} == {
            k: v for k, v in changed_stations.items() if k != 'revision'}
        report['checks']['one_reopen_same_edit_exact'] = True
        save(output/'final.parts.json', meshes())
        save(output/'final.inspection.json', inspect())
        report['limitations'] = [
            'One planar open sampled path; 24 intervals, 25 cubic sample stations, zero roll and upright fixed_up frames.',
            'Intentional .05 vertical post/rail gap; independent parts, no welded or finished railing claim.',
            'Only two selected static instance pairs; no all-parts or swept-motion clearance certificate.',
            'Sampled-polyline distances, not analytic cubic arclength; ordinary f32 meshes/frames from authored f64 inputs.',
            'Explicit CPU reference construction and CPU clearance diagnostics; no actual GPU, performance or visual acceptance.']
        report['status'] = 'pass'
    except Exception as error:
        report.update(status='fail', error=str(error), exception_type=type(error).__name__,
                      traceback=traceback.format_exc())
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
    args = parser.parse_args()
    output = args.out.resolve()
    assert output.is_relative_to((ROOT/'artifacts/local').resolve()), 'Use fresh artifacts/local output'
    assert args.binary.resolve().is_file(), 'Build mesh-cli separately before invoking this driver'
    output.mkdir(parents=True, exist_ok=False)
    report = run(args.binary.resolve(), output)
    print(json.dumps(dict(output=str(output), status=report['status'], backend=report['backend'])))


if __name__ == '__main__':
    main()
