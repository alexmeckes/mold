#!/usr/bin/env python3
"""One CPU reference closed oval hatch workflow; never builds or replaces evidence."""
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
from verify_surface_asset_attachments import box_corners, dot, error, observations, sub, unit

FIXTURE = ROOT/'docs/examples/closed-asset-patterns/hatch.json'
KAPPA = .5522847498307936


def loop_oracle(width, height):
    """Four authored cubics, eight intervals each; exclude the duplicate endpoint."""
    rx, ry = width/2, height/2
    k = KAPPA
    spans = [[(1, 0), (1, k), (k, 1), (0, 1)],
             [(0, 1), (-k, 1), (-1, k), (-1, 0)],
             [(-1, 0), (-1, -k), (-k, -1), (0, -1)],
             [(0, -1), (k, -1), (1, -k), (1, 0)]]
    points = []
    for span in spans:
        for i in range(8):
            t = i/8
            weights = [(1-t)**3, 3*(1-t)**2*t, 3*(1-t)*t*t, t**3]
            points.append([rx*sum(w*p[0] for w, p in zip(weights, span)),
                           ry*sum(w*p[1] for w, p in zip(weights, span)), .4])
    chords = [sub(b, a) for a, b in zip(points, points[1:]+points[:1])]
    lengths = [math.sqrt(dot(chord, chord)) for chord in chords]
    directions = [unit(chord) for chord in chords]
    return dict(points=points, lengths=lengths, directions=directions, length=sum(lengths))


def station_oracle(loop, count, offset):
    pitch, length = loop['length']/count, loop['length']
    stations = []
    for i in range(count):
        distance = (offset+i*pitch) % length
        accumulated = 0.
        for segment, segment_length in enumerate(loop['lengths']):
            if distance <= accumulated+segment_length or segment == len(loop['lengths'])-1:
                tangent = loop['directions'][segment]
                point = [p+(distance-accumulated)*t for p, t in zip(loop['points'][segment], tangent)]
                x, y, _ = tangent
                stations.append(dict(distance=distance, position=point, tangent=tangent,
                                     rotation=[[x, -y, 0.], [y, x, 0.], [0., 0., 1.]]))
                break
            accumulated += segment_length
    return stations


def seal_oracle(loop):
    points, directions = loop['points'], loop['directions']
    tangents = [unit([a+b for a, b in zip(directions[i-1], directions[i])]) for i in range(32)]
    inner, outer, corners = [], [], []
    for point, tangent in zip(points, tangents):
        inward = [-tangent[1], tangent[0], 0.]
        inner.append([point[k]+.04*inward[k] for k in range(2)])
        outer.append([point[k]-.04*inward[k] for k in range(2)])
        corners.extend([[point[k]+radial*.04*inward[k]+(vertical*.04 if k == 2 else 0.)
                         for k in range(3)] for radial, vertical in itertools.product((-1, 1), repeat=2)])
    def area(polygon):
        return abs(sum(a[0]*b[1]-a[1]*b[0] for a, b in zip(polygon, polygon[1:]+polygon[:1])))/2
    return corners, .08*(area(outer)-area(inner))


def plate_oracle(width, height):
    rx, ry = width/2-.14, height/2-.14
    corners = [[rx*math.cos(i*math.tau/32), ry*math.sin(i*math.tau/32), z]
               for i in range(32) for z in (.28, .34)]
    return corners, 16*rx*ry*math.sin(math.tau/32)*.06


def world(points, station):
    return [[station['position'][k]+sum(station['rotation'][k][j]*p[j] for j in range(3))
             for k in range(3)] for p in points]


def clip_polygon(station):
    return [[station['position'][k]+sum(station['rotation'][k][j]*p[j] for j in range(2))
             for k in range(2)] for p in [(-.05, -.06), (.05, -.06), (.05, .06), (-.05, .06)]]


def clip_gap(first, second):
    """Independent disjoint convex rectangle distance for equal upright Z intervals."""
    a, b = clip_polygon(first), clip_polygon(second)
    separated = False
    for polygon in (a, b):
        for p, q in zip(polygon, polygon[1:]+polygon[:1]):
            axis = [q[1]-p[1], p[0]-q[0]]
            first_projection = [dot(v, axis) for v in a]
            second_projection = [dot(v, axis) for v in b]
            separated |= (max(first_projection) < min(second_projection)
                          or max(second_projection) < min(first_projection))
    assert separated
    def point_segment(p, q, r):
        vector = sub(r, q)
        t = max(0., min(1., dot(sub(p, q), vector)/dot(vector, vector)))
        delta = [p[k]-q[k]-t*vector[k] for k in range(2)]
        return math.sqrt(dot(delta, delta))
    return min(point_segment(p, q, r) for vertices, edges in ((a, b), (b, a))
               for p in vertices for q, r in zip(edges, edges[1:]+edges[:1]))


def geometry_checks(parts, snapshot, assembly, report, width, height, count, offset, spec):
    tolerance, station_tolerance = spec['position_tolerance'], spec['station_tolerance']
    loop = loop_oracle(width, height)
    expected = station_oracle(loop, count, offset)
    pitch = loop['length']/count
    assert abs(report['length']-loop['length']) < station_tolerance
    assert abs(report['authored_offset']-offset) < station_tolerance
    assert abs(report['wrapped_offset']-(offset % loop['length'])) < station_tolerance
    assert abs(report['spacing']-pitch) < station_tolerance
    assert len(report['cyclic_gaps']) == count
    assert max(abs(gap-pitch) for gap in report['cyclic_gaps']) < station_tolerance
    assert abs(sum(report['cyclic_gaps'])-loop['length']) < station_tolerance
    seam_angle = math.acos(max(-1., min(1., dot(loop['directions'][-1], loop['directions'][0]))))
    assert abs(report['seam']['tangent_seam_angle']-seam_angle) < station_tolerance
    assert report['seam']['policy'] == {'kind': 'distribute'}
    assert report['seam']['raw_residual_roll'] is None and report['seam']['corrected_closure_error'] is None
    assert report['source_document_id'] == parts['seal']['document_id']
    assert report['source_revision'] == parts['seal']['part_revision']
    assert report['instance_document_id'] == parts['clip']['document_id']
    assert report['instance_revision'] == parts['clip']['part_revision']
    assert report['instance_part'] == 'clip' and report['coordinate_space'] == 'asset'
    assert report['resource'] == spec['patterns'][0]['pattern']['resource']
    assert len(report['stations']) == count
    frames = {i['name']: i['frame'] for i in assembly['instances']}
    assert set(frames) == {'seal', 'plate'} | {f'clips[{i}]' for i in range(count)}
    for name in ('seal', 'plate'):
        assert frames[name] == spec['instances'][0]['placement']['frame']
    clip = box_corners([.10, .12, .10], [0., 0., .14])
    station_errors, frame_errors, corner_errors, gap_errors = {}, {}, {}, {}
    expected_world = []
    for i, (wanted, actual) in enumerate(zip(expected, report['stations'])):
        name = f'clips[{i}]'
        assert actual['index'] == i and actual['instance'] == name
        station_errors[name] = max(abs(actual['distance']-wanted['distance']),
                                   error(actual['position'], wanted['position']), error(actual['tangent'], wanted['tangent']))
        assert station_errors[name] < station_tolerance
        assert actual['frame'] == frames[name]
        frame_errors[name] = max(error(frames[name]['translation'], wanted['position']),
                                *(error(a, b) for a, b in zip(frames[name]['rotation'], wanted['rotation'])))
        assert frame_errors[name] < tolerance
        predicted = world(clip, wanted)
        corner_errors[name] = match_points(instance_points(snapshot, name), predicted)
        assert corner_errors[name] < tolerance
        expected_world.extend(predicted)
        next_distance = report['stations'][(i+1) % count]['distance']
        cyclic_gap = (next_distance-actual['distance']) % loop['length']
        gap_errors[name] = abs(cyclic_gap-report['cyclic_gaps'][i])
        assert gap_errors[name] < station_tolerance
    seal, seal_volume = seal_oracle(loop)
    plate, plate_volume = plate_oracle(width, height)
    source_points = dict(seal=seal, plate=plate, clip=clip)
    source_errors = {name: match_points(list(parts[name]['mesh']['vertices'].values()), points)
                     for name, points in source_points.items()}
    assert max(source_errors.values()) < tolerance
    audits = {name: audit(part['mesh']) for name, part in parts.items()}
    for name, value in audits.items():
        assert value['components'] == 1 and value['boundary_edges'] == 0
        assert value['euler_characteristic'] == (0 if name == 'seal' else 2)
    expected_volumes = dict(seal=seal_volume, plate=plate_volume, clip=.10*.12*.10)
    volume_errors = {name: abs(audits[name]['signed_volume']-volume) for name, volume in expected_volumes.items()}
    assert max(volume_errors.values()) < spec['volume_tolerance']
    expected_world.extend(seal+plate)
    expected_bounds, actual_bounds = bounds(expected_world), bounds(snapshot['positions'])
    bounds_error = max(error(a, b) for a, b in zip(actual_bounds, expected_bounds))
    assert bounds_error < tolerance
    physical_gaps = [clip_gap(a, b) for a, b in zip(expected, expected[1:]+expected[:1])]
    assert min(physical_gaps) > .45
    return dict(distinct_cubic_stations=32, count=count, length=loop['length'], pitch=pitch,
                cyclic_gap_errors=gap_errors, expected_cyclic_gaps=[pitch]*count,
                station_errors=station_errors, frame_errors=frame_errors, world_corner_errors=corner_errors,
                source_errors=source_errors, volume_errors=volume_errors, part_audits=audits,
                expected_adjacent_clip_clearances=physical_gaps, expected_closing_pair_clearance=physical_gaps[-1],
                expected_clip_seal_clearance=.05, expected_bounds=expected_bounds,
                actual_bounds=actual_bounds, bounds_error=bounds_error, expected_tangent_seam_angle=seam_angle)


def export_check(path, assembly, parts, tolerance):
    report = glb_check(path, assembly)
    data = path.read_bytes()
    size = struct.unpack_from('<I', data, 12)[0]
    document = json.loads(data[20:20+size])
    nodes = {n['name']: n for n in document['nodes'] if 'mesh' in n}
    source_errors = {}
    for mesh in document['meshes']:
        positions = set()
        for primitive in mesh['primitives']:
            accessor = document['accessors'][primitive['attributes']['POSITION']]
            assert accessor['componentType'] == 5126 and accessor['type'] == 'VEC3'
            view = document['bufferViews'][accessor['bufferView']]
            offset = 28+size+view.get('byteOffset', 0)+accessor.get('byteOffset', 0)
            for i in range(accessor['count']):
                positions.add(struct.unpack_from('<fff', data, offset+i*view.get('byteStride', 12)))
        source_errors[mesh['name']] = match_points(list(positions), list(parts[mesh['name']]['mesh']['vertices'].values()))
        assert source_errors[mesh['name']] < tolerance
    for instance in assembly['instances']:
        r, t = instance['frame']['rotation'], instance['frame']['translation']
        assert nodes[instance['name']]['matrix'] == [r[0][0], r[1][0], r[2][0], 0., r[0][1], r[1][1], r[2][1], 0.,
                                                    r[0][2], r[1][2], r[2][2], 0., *t, 1.]
    shared = {node['mesh'] for name, node in nodes.items() if name.startswith('clips[')}
    assert len(shared) == 1 and len(document['meshes']) == 3
    report.update(shared_clip_mesh=next(iter(shared)), clip_nodes=sum(n.startswith('clips[') for n in nodes),
                  source_position_errors=source_errors)
    return report


def run(binary, output):
    spec = json.loads(FIXTURE.read_text())
    report = dict(status='running', optimization='paused', checks={},
                  binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                  fixture_sha256=hashlib.sha256(FIXTURE.read_bytes()).hexdigest(),
                  driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                  gates={k: spec[k] for k in ('position_tolerance', 'station_tolerance', 'volume_tolerance')})
    save(output/'frozen-fixture.json', spec)
    save(output/'report.json', report)
    client = Client(binary, output, True, recording_mode='jsonl', response_timeout=180)
    try:
        caps = client.call(dict(command='capabilities'))
        assert caps['backend'] == 'explicit-reference'
        report['backend'] = dict(name=caps['backend'], adapter=caps.get('adapter'))
        for name in ('asset_apply', 'asset_preview', 'asset_inspect_closed_path_pattern', 'asset_inspect_clearance',
                     'asset_export_glb', 'asset_save', 'asset_load'):
            assert client.call(dict(command='describe_command', command_name=name))['request_schema']
        client.call(dict(command='schema'))
        client.call(dict(command='asset_begin', expected_revision=0))

        def inspect():
            return client.call(dict(command='asset_inspect'))

        def meshes():
            result = {}
            for name in ('seal', 'plate', 'clip'):
                value = client.call(dict(command='asset_get_mesh', part=name))
                del value['revision']
                result[name] = value
            return result

        def assembly():
            return client.call(dict(command='asset_assemble'))['assembly']

        def apply(request_id, commands):
            return client.call(dict(command='asset_apply', expected_revision=inspect()['revision'],
                                    request_id=request_id, commands=commands))

        def stations():
            before = inspect()
            value = client.call(dict(command='asset_inspect_closed_path_pattern', expected_revision=before['revision'], pattern='clips'))
            assert value['asset_id'] == before['asset_id'] and value['revision'] == before['revision']
            assert value['entity_scope'] == 'published_asset'
            assert before['closed_path_patterns'] == {'clips': value}
            assert inspect() == before
            return value

        def export(label, parts, width, height, count, offset):
            current, resolved, current_stations = inspect(), assembly(), stations()
            assert current['patterns'] == spec['patterns']
            assert current['pattern_membership'] == {f'clips[{i}]': dict(pattern='clips', index=[i]) for i in range(count)}
            snapshot = composed_snapshot(parts, resolved, caps['backend'], current['revision'])
            for suffix, value in [('snapshot', snapshot), ('assembly', resolved), ('stations', current_stations)]:
                save(output/f'{label}.{suffix}.json', value)
            save(output/f'{label}.parts.json', parts)
            write_view(output/f'{label}.html', snapshot, spec['materials'])
            viewer = output/f'{label}.html'
            viewer.write_text(viewer.read_text().replace('Cottage environment', 'Oval hatch '+label))
            report['checks'][label+'_geometry'] = geometry_checks(parts, snapshot, resolved, current_stations,
                                                                 width, height, count, offset, spec)
            client.call(dict(command='asset_export_glb', path=str(output/f'{label}.glb'), options=dict(materials=spec['materials'])))
            report['checks'][label+'_glb'] = export_check(output/f'{label}.glb', resolved, parts, spec['position_tolerance'])
            return resolved, current_stations

        def clearance(label, count):
            before = inspect()
            value = client.call(dict(command='asset_inspect_clearance', expected_revision=before['revision'], params=dict(pairs=[
                dict(first=f'clips[{count-1}]', second='clips[0]', minimum_clearance=.45),
                dict(first='clips[0]', second='seal', minimum_clearance=.04)])))
            assert value['revision'] == before['revision'] and value['asset_id'] == before['asset_id']
            diagnostic = value['report']
            assert diagnostic['executor'] == 'cpu_diagnostic' and diagnostic['all_clear']
            expected = [report['checks'][label+'_geometry']['expected_closing_pair_clearance'], .05]
            for pair, gap in zip(diagnostic['pairs'], expected):
                assert pair['classification'] == 'separated' and pair['clearance_pass'] is True
                assert abs(pair['minimum_surface_distance']-gap) < spec['position_tolerance']
            assert inspect() == before
            report['checks'][label+'_selected_clearance'] = value

        commands = [dict(command='define_part', **p) for p in spec['parts']]+[
            dict(command='set_instances', instances=spec['instances']), dict(command='set_patterns', patterns=spec['patterns']),
            dict(command='set_parametric', definition=spec['parametric'])]
        apply('define-oval-hatch', commands)
        initial, initial_inspect = meshes(), inspect()
        initial_assembly, initial_stations = export('baseline', initial, 2.4, 1.6, 8, .10)
        clearance('baseline', 8)
        client.call(dict(command='asset_save', path=str(output/'baseline.native.json')))
        edits = [dict(command='set_asset_parameters', values=spec['edited_parameters'])]
        preview = client.call(dict(command='asset_preview', expected_revision=initial_inspect['revision'], commands=edits))
        assert preview['valid'] and preview['diagnostic'] is None
        changes = preview['changes']
        assert sorted(changes['affected_parts']) == ['plate', 'seal']
        assert sorted(changes['moved_instances']) == sorted(f'clips[{i}]' for i in range(12))
        assert sorted(changes['added_instances']) == sorted(f'clips[{i}]' for i in range(8, 12))
        assert changes['removed_instances'] == []
        candidate = changes['closed_path_patterns']['clips']
        assert candidate['entity_scope'] == 'unpublished_asset_candidate'
        assert len(candidate['stations']) == len(candidate['cyclic_gaps']) == 12
        assert abs(sum(candidate['cyclic_gaps'])-loop_oracle(3., 2.)['length']) < spec['station_tolerance']
        assert inspect() == initial_inspect and meshes() == initial and assembly() == initial_assembly
        assert stations() == initial_stations
        report['checks']['width_height_count_offset_preview_no_publication'] = preview
        apply('width-height-count-offset', edits)
        changed, changed_inspect = meshes(), inspect()
        changed_assembly, changed_stations = export('edited', changed, 3., 2., 12, .25)
        clearance('edited', 12)
        assert initial['clip'] == changed['clip']
        for name in ('seal', 'plate'):
            assert initial[name]['mesh'] != changed[name]['mesh']
            assert initial[name]['document_id'] == changed[name]['document_id']
            assert initial[name]['part_revision'] < changed[name]['part_revision']
        assert all(a['position'] != b['position'] for a, b in zip(initial_stations['stations'], changed_stations['stations']))
        report['checks']['unchanged_clip_source_mesh_ids_revision_exact'] = True
        report['checks']['shared_curve_dimensions_count_and_physical_offset'] = True
        client.call(dict(command='asset_undo', expected_revision=inspect()['revision']))
        assert meshes() == initial and assembly() == initial_assembly and definition(inspect()) == definition(initial_inspect)
        client.call(dict(command='asset_redo', expected_revision=inspect()['revision']))
        assert meshes() == changed and assembly() == changed_assembly and definition(inspect()) == definition(changed_inspect)
        report['checks']['one_undo_redo_exact'] = True
        client.call(dict(command='asset_load', expected_revision=inspect()['revision'], path=str(output/'baseline.native.json')))
        assert meshes() == initial and assembly() == initial_assembly and definition(inspect()) == definition(initial_inspect)
        apply('reopened-width-height-count-offset', edits)
        assert meshes() == changed and assembly() == changed_assembly and definition(inspect()) == definition(changed_inspect)
        assert observations(stations()) == observations(changed_stations)
        report['checks']['one_reopen_same_edit_exact'] = True
        save(output/'final.inspection.json', inspect())
        report['limitations'] = [
            'One planar closed sampled cubic oval with count distribution, fixed_up, zero roll and explicit seam policy.',
            'Filled 32-gon plate and separated box clip proxies; no analytic ellipse, mechanical fit, weld or watertight assembly claim.',
            'All cyclic station gaps inspected; physical clearance only closing clip pair and clip/seal, not all-pairs or swept motion.',
            'CPU reference construction and CPU diagnostics only; no actual GPU, performance or visual acceptance.']
        report['status'] = 'pass'
    except Exception as exception:
        report.update(status='fail', error=str(exception), exception_type=type(exception).__name__, traceback=traceback.format_exc())
        raise
    finally:
        report['commands'] = len(client.records)
        report['binary_unchanged'] = hashlib.sha256(binary.read_bytes()).hexdigest() == report['binary_sha256']
        try:
            client.close()
        except Exception as exception:
            report.update(status='fail', shutdown_error=str(exception))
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
