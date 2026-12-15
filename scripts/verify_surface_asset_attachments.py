#!/usr/bin/env python3
"""One CPU reference surface attachment workflow; never builds or replaces evidence."""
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

FIXTURE = ROOT/'docs/examples/surface-asset-attachments/cover.json'


def sub(a, b):
    return [x-y for x, y in zip(a, b)]


def dot(a, b):
    return sum(x*y for x, y in zip(a, b))


def cross(a, b):
    return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]


def unit(v):
    length = math.sqrt(dot(v, v))
    assert length > 0
    return [x/length for x in v]


def error(a, b):
    return max(abs(x-y) for x, y in zip(a, b))


def cover_oracle(curvature):
    """Authored cubic stations and planar sweep rings, independent of kernel APIs."""
    controls = [[-2., 0., 0.], [-.8, 0., curvature], [.8, 0., curvature], [2., 0., 0.]]
    points = []
    for i in range(13):
        t = i/12
        weights = [(1-t)**3, 3*(1-t)**2*t, 3*(1-t)*t*t, t**3]
        points.append([sum(w*p[k] for w, p in zip(weights, controls)) for k in range(3)])
    chords = [unit(sub(b, a)) for a, b in zip(points, points[1:])]
    tangents = [chords[0]]+[unit([x+y for x, y in zip(a, b)])
                            for a, b in zip(chords, chords[1:])]+[chords[-1]]
    top, bottom, corners = [], [], []
    for point, tangent in zip(points, tangents):
        normal = [-tangent[2], 0., tangent[0]]
        top.append([p+.04*n for p, n in zip(point, normal)])
        bottom.append([p-.04*n for p, n in zip(point, normal)])
        for side, y in itertools.product((-1, 1), (-1., 1.)):
            corners.append([point[k]+side*.04*normal[k]+(y if k == 1 else 0.) for k in range(3)])
    ribbon = top+bottom[::-1]
    volume = abs(sum(a[0]*b[2]-a[2]*b[0] for a, b in zip(ribbon, ribbon[1:]+ribbon[:1])))
    return dict(points=points, top=top, bottom=bottom, corners=corners, volume=volume)


def attachment_oracle(cover, seed, offset):
    x, y, _ = seed
    top = cover['top']
    for i, (a, b) in enumerate(zip(top, top[1:])):
        if a[0] < x < b[0]:
            t = (x-a[0])/(b[0]-a[0])
            point = [x, y, a[2]+t*(b[2]-a[2])]
            tangent = unit(sub(b, a))
            normal = [-tangent[2], 0., tangent[0]]
            rotation = [[tangent[0], 0., normal[0]], [0., 1., 0.], [tangent[2], 0., normal[2]]]
            translation = [p+offset*n for p, n in zip(point, normal)]
            return dict(point=point, normal=normal, translation=translation, rotation=rotation,
                        facet=i, x_margin=min(x-a[0], b[0]-x), tangent=tangent)
    raise AssertionError(('seed outside frozen top domain', seed))


def box_corners(size, center):
    return [[c+sign*s/2 for c, sign, s in zip(center, signs, size)]
            for signs in itertools.product((-1, 1), repeat=3)]


def placed(points, attachment, socket=(0., 0., 0.)):
    return [[attachment['translation'][k]+sum(attachment['rotation'][k][j]*(p[j]-socket[j])
                                              for j in range(3)) for k in range(3)] for p in points]


def barycentric(point, vertices):
    a, b, c = vertices
    u, v, w = sub(b, a), sub(c, a), sub(point, a)
    uu, uv, vv, wu, wv = dot(u, u), dot(u, v), dot(v, v), dot(w, u), dot(w, v)
    denominator = uu*vv-uv*uv
    assert denominator > 0
    beta, gamma = (vv*wu-uv*wv)/denominator, (uu*wv-uv*wu)/denominator
    return [1-beta-gamma, beta, gamma]


def contact_check(sample, mesh, expected, spec):
    """Source-ID triples make selected-domain triangle indices unnecessary."""
    contact = sample['contact']
    contact_ids, normal_ids = sample['contact_vertices'], sample['normal_vertices']
    assert len(contact_ids) == len(normal_ids) == 3
    assert set(contact_ids) == set(mesh['faces'][str(contact['face'])]['vertices'])
    assert set(normal_ids) == set(mesh['faces'][str(contact['normal_face'])]['vertices'])
    points = [mesh['vertices'][str(v)] for v in contact_ids]
    normal_points = [mesh['vertices'][str(v)] for v in normal_ids]
    weights = barycentric(contact['point'], points)
    assert min(weights) > 0 and max(weights) < 1
    bary_error = error(weights, contact['barycentric'])
    reconstruction = [sum(w*p[k] for w, p in zip(contact['barycentric'], points)) for k in range(3)]
    reconstruction_error = error(reconstruction, contact['point'])
    assert max(bary_error, reconstruction_error) < spec['barycentric_tolerance']
    normal = unit(cross(sub(normal_points[1], normal_points[0]), sub(normal_points[2], normal_points[0])))
    normal_error = error(normal, contact['normal'])
    assert normal_error < spec['barycentric_tolerance']
    authored_error = error(contact['point'], expected['point'])
    authored_normal_error = error(contact['normal'], expected['normal'])
    assert max(authored_error, authored_normal_error) < spec['position_tolerance']
    assert contact['ambiguous'] is False
    assert sample['coordinate_space'] == 'target_part_local'
    return dict(barycentric_error=bary_error, reconstruction_error=reconstruction_error,
                represented_normal_error=normal_error, authored_contact_error=authored_error,
                authored_normal_error=authored_normal_error, face=contact['face'],
                contact_vertices=contact_ids, normal_vertices=normal_ids)


def geometry_checks(parts, snapshot, assembly, pattern_report, socket_report, curvature, spec):
    tolerance = spec['position_tolerance']
    cover = cover_oracle(curvature)
    audits = {name: audit(part['mesh']) for name, part in parts.items()}
    assert all(a['components'] == 1 and a['boundary_edges'] == 0 and a['euler_characteristic'] == 2
               for a in audits.values())
    fastener = box_corners([.12, .12, .10], [0., 0., .05])
    bracket = box_corners([.16, .22, .12], [.03, 0., .08])
    authored = dict(cover=cover['corners'], fastener=fastener, bracket=bracket)
    source_errors = {name: match_points(list(parts[name]['mesh']['vertices'].values()), points)
                     for name, points in authored.items()}
    assert max(source_errors.values()) < tolerance
    expected_volumes = dict(cover=cover['volume'], fastener=.12*.12*.10, bracket=.16*.22*.12)
    volume_errors = {name: abs(audits[name]['signed_volume']-volume) for name, volume in expected_volumes.items()}
    assert max(volume_errors.values()) < spec['volume_tolerance']
    frames = {i['name']: i['frame'] for i in assembly['instances']}
    assert set(frames) == {'cover', 'bracket'} | {f'fasteners[{i}]' for i in range(6)}
    assert frames['cover'] == spec['instances'][0]['placement']['frame']
    assert pattern_report['coordinate_space'] == 'target_part_local'
    assert pattern_report['target'] == spec['patterns'][0]['pattern']['target']
    assert pattern_report['source_document_id'] == parts['cover']['document_id']
    assert pattern_report['source_revision'] == parts['cover']['part_revision']
    assert pattern_report['instance_document_id'] == parts['fastener']['document_id']
    assert pattern_report['instance_revision'] == parts['fastener']['part_revision']
    assert len(pattern_report['samples']) == 6
    contacts, world_errors, bound_errors, margin_checks = {}, {}, {}, {}
    for i, (sample, seed) in enumerate(zip(pattern_report['samples'], spec['patterns'][0]['pattern']['samples'])):
        name = f'fasteners[{i}]'
        expected = attachment_oracle(cover, seed, .06)
        assert sample['index'] == i and sample['instance'] == name
        assert error(sample['origin'], seed) < spec['barycentric_tolerance']
        assert sample['frame_space'] == 'asset' and sample['frame'] == frames[name]
        assert error(frames[name]['translation'], expected['translation']) < tolerance
        assert max(error(a, b) for a, b in zip(frames[name]['rotation'], expected['rotation'])) < tolerance
        contacts[name] = contact_check(sample, parts['cover']['mesh'], expected, spec)
        predicted = placed(fastener, expected)
        world_errors[name] = match_points(instance_points(snapshot, name), predicted)
        bound_errors[name] = max(error(a, b) for a, b in zip(bounds(instance_points(snapshot, name)), bounds(predicted)))
        assert max(world_errors[name], bound_errors[name]) < tolerance
        half_extent = .06*expected['tangent'][0]
        assert expected['x_margin'] > half_extent
        margin_checks[name] = dict(facet=expected['facet'], x_margin=expected['x_margin'], footprint_half_x=half_extent)
    assert len(socket_report['sockets']) == 1
    socket = socket_report['sockets'][0]
    assert socket['definition'] == spec['surface_sockets'][0]
    assert socket['source_document_id'] == parts['cover']['document_id']
    assert socket['source_revision'] == parts['cover']['part_revision']
    expected_socket = attachment_oracle(cover, [.52, .13, 2.], .08)
    assert socket['frame_space'] == 'part_local'
    contacts['mount'] = contact_check(socket, parts['cover']['mesh'], expected_socket, spec)
    assert error(socket['frame']['translation'], expected_socket['translation']) < tolerance
    assert max(error(a, b) for a, b in zip(socket['frame']['rotation'], expected_socket['rotation'])) < tolerance
    # Existing rigid snap composes the target socket with inverse authored source socket.
    expected_bracket_translation = [expected_socket['translation'][k]-.03*expected_socket['rotation'][k][0]
                                    for k in range(3)]
    assert error(frames['bracket']['translation'], expected_bracket_translation) < tolerance
    assert max(error(a, b) for a, b in zip(frames['bracket']['rotation'], expected_socket['rotation'])) < tolerance
    predicted = placed(bracket, expected_socket, [.03, 0., 0.])
    world_errors['bracket'] = match_points(instance_points(snapshot, 'bracket'), predicted)
    bound_errors['bracket'] = max(error(a, b) for a, b in zip(bounds(instance_points(snapshot, 'bracket')), bounds(predicted)))
    assert max(world_errors['bracket'], bound_errors['bracket']) < tolerance
    assert expected_socket['x_margin'] > .08*expected_socket['tangent'][0]
    margin_checks['bracket'] = dict(facet=expected_socket['facet'], x_margin=expected_socket['x_margin'],
                                    footprint_half_x=.08*expected_socket['tangent'][0])
    return dict(authored_intervals=12, authored_stations=13, fasteners=6, source_errors=source_errors,
                volume_errors=volume_errors, contact_checks=contacts, world_corner_errors=world_errors,
                world_bound_errors=bound_errors, independent_facet_footprint_margins=margin_checks,
                part_audits=audits, expected_selected_gaps=[.06, .10], overall_bounds=bounds(snapshot['positions']))


def export_check(path, assembly, parts, tolerance):
    result = glb_check(path, assembly)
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
    shared = {node['mesh'] for name, node in nodes.items() if name.startswith('fasteners[')}
    assert len(shared) == 1 and sum(n.startswith('fasteners[') for n in nodes) == 6
    assert len(document['meshes']) == 3
    result.update(shared_fastener_mesh=next(iter(shared)), fastener_nodes=6, source_position_errors=source_errors)
    return result


def retained(inspection):
    result = definition(inspection)
    result['surface_socket_definitions'] = inspection['surface_socket_definitions']
    return result


def observations(value):
    """Exclude only the enclosing asset revision when comparing recovery observations."""
    if isinstance(value, dict):
        return {k: observations(v) for k, v in value.items() if k != 'revision'}
    if isinstance(value, list):
        return [observations(v) for v in value]
    return value


def run(binary, output):
    spec = json.loads(FIXTURE.read_text())
    report = dict(status='running', optimization='paused', checks={},
                  binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                  fixture_sha256=hashlib.sha256(FIXTURE.read_bytes()).hexdigest(),
                  driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                  gates={k: spec[k] for k in ('position_tolerance', 'barycentric_tolerance', 'volume_tolerance')})
    save(output/'frozen-fixture.json', spec)
    save(output/'report.json', report)
    client = Client(binary, output, True, recording_mode='jsonl', response_timeout=180)
    try:
        caps = client.call(dict(command='capabilities'))
        assert caps['backend'] == 'explicit-reference'
        report['backend'] = dict(name=caps['backend'], adapter=caps.get('adapter'))
        for name in ('asset_apply', 'asset_preview', 'asset_inspect_surface_pattern', 'asset_inspect_surface_sockets',
                     'asset_inspect_clearance', 'asset_export_glb', 'asset_save', 'asset_load'):
            assert client.call(dict(command='describe_command', command_name=name))['request_schema']
        client.call(dict(command='schema'))
        client.call(dict(command='asset_begin', expected_revision=0))

        def inspect():
            return client.call(dict(command='asset_inspect'))

        def meshes():
            result = {}
            for name in ('cover', 'fastener', 'bracket'):
                value = client.call(dict(command='asset_get_mesh', part=name))
                del value['revision']
                result[name] = value
            return result

        def assembly():
            return client.call(dict(command='asset_assemble'))['assembly']

        def apply(request_id, commands):
            return client.call(dict(command='asset_apply', expected_revision=inspect()['revision'],
                                    request_id=request_id, commands=commands))

        def attachments():
            before = inspect()
            pattern = client.call(dict(command='asset_inspect_surface_pattern', expected_revision=before['revision'],
                                       pattern='fasteners'))
            sockets = client.call(dict(command='asset_inspect_surface_sockets', expected_revision=before['revision']))
            assert pattern['revision'] == sockets['revision'] == before['revision']
            assert pattern['asset_id'] == sockets['asset_id'] == before['asset_id']
            assert pattern['entity_scope'] == sockets['entity_scope'] == 'published_asset'
            assert before['surface_patterns'] == {'fasteners': pattern}
            assert before['surface_sockets'] == sockets['sockets']
            assert inspect() == before
            return pattern, sockets

        def export(label, parts, curvature):
            current, resolved = inspect(), assembly()
            pattern, sockets = attachments()
            assert current['patterns'] == spec['patterns']
            assert current['surface_socket_definitions'] == spec['surface_sockets']
            assert current['pattern_membership'] == {f'fasteners[{i}]': dict(pattern='fasteners', index=[i]) for i in range(6)}
            snapshot = composed_snapshot(parts, resolved, caps['backend'], current['revision'])
            for suffix, value in [('snapshot', snapshot), ('assembly', resolved), ('pattern', pattern), ('sockets', sockets)]:
                save(output/f'{label}.{suffix}.json', value)
            write_view(output/f'{label}.html', snapshot, spec['materials'])
            viewer = output/f'{label}.html'
            viewer.write_text(viewer.read_text().replace('Cottage environment', 'Surface armor cover '+label))
            report['checks'][label+'_geometry'] = geometry_checks(parts, snapshot, resolved, pattern, sockets, curvature, spec)
            client.call(dict(command='asset_export_glb', path=str(output/f'{label}.glb'), options=dict(materials=spec['materials'])))
            report['checks'][label+'_glb'] = export_check(output/f'{label}.glb', resolved, parts, spec['position_tolerance'])
            return resolved, pattern, sockets

        def clearance(label):
            before = inspect()
            value = client.call(dict(command='asset_inspect_clearance', expected_revision=before['revision'], params=dict(pairs=[
                dict(first='cover', second='fasteners[0]', minimum_clearance=.05),
                dict(first='cover', second='bracket', minimum_clearance=.09)])))
            assert value['revision'] == before['revision'] and value['asset_id'] == before['asset_id']
            diagnostic = value['report']
            assert diagnostic['executor'] == 'cpu_diagnostic' and diagnostic['all_clear']
            for pair, gap in zip(diagnostic['pairs'], [.06, .10]):
                assert pair['classification'] == 'separated' and pair['clearance_pass'] is True
                assert abs(pair['minimum_surface_distance']-gap) < spec['position_tolerance']
            assert inspect() == before
            report['checks'][label+'_selected_clearance'] = value

        commands = [dict(command='define_part', **p) for p in spec['parts']]+[
            dict(command='set_instances', instances=spec['instances']), dict(command='set_patterns', patterns=spec['patterns']),
            dict(command='set_surface_sockets', sockets=spec['surface_sockets']),
            dict(command='set_parametric', definition=spec['parametric'])]
        apply('define-surface-armor-cover', commands)
        initial, initial_inspect = meshes(), inspect()
        initial_assembly, initial_pattern, initial_sockets = export('baseline', initial, .6)
        clearance('baseline')
        client.call(dict(command='asset_save', path=str(output/'baseline.native.json')))
        edits = [dict(command='set_asset_parameters', values=spec['edited_parameters'])]
        preview = client.call(dict(command='asset_preview', expected_revision=initial_inspect['revision'], commands=edits))
        assert preview['valid'] and preview['diagnostic'] is None
        changes = preview['changes']
        assert changes['affected_parts'] == ['cover']
        assert sorted(changes['moved_instances']) == ['bracket']+[f'fasteners[{i}]' for i in range(6)]
        assert changes['added_instances'] == changes['removed_instances'] == []
        assert dict(part='cover', socket='mount') in changes['socket_changes']
        assert changes['surface_patterns']['fasteners']['entity_scope'] == 'unpublished_asset_candidate'
        assert all(s['entity_scope'] == 'unpublished_asset_candidate' for s in changes['surface_sockets'])
        assert inspect() == initial_inspect and meshes() == initial and assembly() == initial_assembly
        assert attachments() == (initial_pattern, initial_sockets)
        report['checks']['curvature_preview_no_publication'] = preview
        apply('change-cover-curvature', edits)
        changed, changed_inspect = meshes(), inspect()
        changed_assembly, changed_pattern, changed_sockets = export('edited', changed, 1.)
        clearance('edited')
        assert initial['fastener'] == changed['fastener'] and initial['bracket'] == changed['bracket']
        assert initial['cover']['mesh'] != changed['cover']['mesh']
        assert initial['cover']['document_id'] == changed['cover']['document_id']
        assert initial['cover']['part_revision'] < changed['cover']['part_revision']
        assert all(a['contact']['point'] != b['contact']['point'] for a, b in zip(initial_pattern['samples'], changed_pattern['samples']))
        assert initial_sockets['sockets'][0]['frame'] != changed_sockets['sockets'][0]['frame']
        report['checks']['unchanged_fastener_bracket_sources_mesh_ids_revision_exact'] = True
        report['checks']['surface_projection_and_derived_socket_follow_curvature'] = True
        client.call(dict(command='asset_undo', expected_revision=inspect()['revision']))
        assert meshes() == initial and assembly() == initial_assembly and retained(inspect()) == retained(initial_inspect)
        client.call(dict(command='asset_redo', expected_revision=inspect()['revision']))
        assert meshes() == changed and assembly() == changed_assembly and retained(inspect()) == retained(changed_inspect)
        report['checks']['one_undo_redo_exact'] = True
        client.call(dict(command='asset_load', expected_revision=inspect()['revision'], path=str(output/'baseline.native.json')))
        assert meshes() == initial and assembly() == initial_assembly and retained(inspect()) == retained(initial_inspect)
        apply('reopened-change-cover-curvature', edits)
        assert meshes() == changed and assembly() == changed_assembly and retained(inspect()) == retained(changed_inspect)
        reopened_pattern, reopened_sockets = attachments()
        assert observations(reopened_pattern) == observations(changed_pattern)
        assert observations(reopened_sockets) == observations(changed_sockets)
        report['checks']['one_reopen_same_edit_exact'] = True
        save(output/'final.parts.json', meshes())
        save(output/'final.inspection.json', inspect())
        report['limitations'] = [
            'One capped faceted planar-arch cover; no analytic smooth-surface attachment or generic armor claim.',
            'Six explicit directional samples, hit-triangle normals, zero roll, positive .06/.10 gaps; no welded/contact joints.',
            'Two selected static clearance pairs only; no all-pairs, mechanical-fit or swept-motion certificate.',
            'Explicit CPU reference construction and CPU inspection/clearance diagnostics; no GPU, performance or visual acceptance.']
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
