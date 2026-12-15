#!/usr/bin/env python3
"""Untimed ordinary live/candidate section and reusable gasket proof.

Uses explicit reference or actual GPU construction, never fallback. Section
math is CPU diagnostic work. Geometry expectations use the authored footprint,
not either executor's section solver. Writes only a new output directory.
"""
import argparse
import json
import math
from pathlib import Path

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from review_edge_path_sweep import TrackedClient
from mesh_kernel import KernelError

FIXTURE = ROOT/'docs/examples/inspect-section/program.json'
RIM = [(-2., -1.), (1.5, -1.), (2., -.5), (2., 1.), (-2., 1.)]
BORE = [(-.5, -.25), (.5, -.25), (.5, .25), (-.5, .25)]
SX, SY = .125, .0625


def target(step='housing', count=37):
    return dict(source=dict(kind='output', step=step, role='faces'),
                entity_kind='face', min_count=count, max_count=count)


def plane(height=1.):
    return dict(origin=[0., 0., height], normal=[-SX, -SY, 1.])


def signed_area(points):
    return sum(x*v-u*y for (x, y), (u, v) in zip(points, points[1:]+points[:1]))/2


def match_ring(points, authored, height):
    remaining = [[x, y, height+SX*x+SY*y] for x, y in authored]
    assert len(points) == len(remaining)
    for p in points:
        index = min(range(len(remaining)), key=lambda i: math.dist(p, remaining[i]))
        assert math.dist(p, remaining.pop(index)) < 1e-12
    assert not remaining


def check(client, response, height, scope, face_target, token=None):
    assert response['entity_scope'] == scope and response['token'] == token
    assert response['read_only'] is True and response['document_changed'] is False
    assert response['revision'] == client.revision
    region, = response['report']['regions']
    hole, = region['holes']
    match_ring(region['outer'], RIM, height)
    match_ring(hole, BORE, height)
    report = response['report']
    frame = report['frame']
    normal_length = math.sqrt(1+SX*SX+SY*SY)
    assert math.dist(frame['normal'], [-SX/normal_length, -SY/normal_length, 1/normal_length]) < 2e-14
    assert frame['origin'] == [0., 0., height]
    for a in ['x', 'y', 'normal']:
        assert abs(sum(x*x for x in frame[a])-1) < 2e-14
    assert abs(sum(x*y for x, y in zip(frame['x'], frame['y']))) < 2e-14
    profile = region['profile']
    chart_hole, = profile['holes']
    for local, world in [(profile['outer'], region['outer']), (chart_hole['points'], hole)]:
        for (u, v), p in zip(local, world):
            reconstructed = [frame['origin'][k]+u*frame['x'][k]+v*frame['y'][k] for k in range(3)]
            assert math.dist(p, reconstructed) < 2e-12
    area = (abs(signed_area(RIM))-abs(signed_area(BORE)))*normal_length
    assert abs(area-(59/8)*normal_length) < 1e-14
    chart_area = abs(signed_area(profile['outer']))-abs(signed_area(chart_hole['points']))
    assert abs(area-chart_area) < 1e-11
    # Resolve ancestry against the exact queried content via existing read-only routes.
    if token is None:
        allowed = client.resolve_target(face_target)['candidates']
    else:
        # The difference request resolves its target in both revisions.
        # Material 3 identifies the 37 housing faces before and after the rename.
        housing = dict(source=dict(kind='query', query=dict(kind='material', material=3)),
                       entity_kind='face', min_count=37, max_count=37)
        allowed = client.inspect_preview(token, housing, detail_limit=64)['region']['entities']
    ids = {e.get('entity', e)['id'] for e in allowed}
    assert set(region['source_faces']) <= ids
    assert len(region['source_faces']) == len(set(region['source_faces'])) == 17
    return profile, dict(outer_corners=5, holes=1, hole_corners=4,
        physical_area=area, source_faces=17, world_ring_error_bound=1e-12,
        profile_frame_error_bound=2e-12)


def rejected(client, request):
    try:
        client.call(request)
    except KernelError as error:
        return error.response
    raise AssertionError('invalid section request was accepted')


def snapshot(client, folder, name):
    path = folder/(name+'.native.json')
    client.call(dict(command='save_compact', path=str(path)))
    return path.read_bytes(), client.inspect(), client.call(dict(command='get_mesh'))['mesh']


def unchanged(client, folder, name, before):
    after = snapshot(client, folder, name)
    assert after[0] == before[0]  # includes complete history and replay ledger
    assert after[1] == before[1]
    assert_polymesh_f32_exact(before[2], after[2])


def gasket_program(profile):
    return dict(version=1, parameters=dict(thickness=dict(value=3/32, min=1/16, max=1/8)), steps=[
        dict(name='gasket', action=dict(kind='profile', outer=dict(kind='polygon', points=profile['outer']),
             holes=[dict(name=h['name'], shape=dict(kind='polygon', points=h['points'])) for h in profile['holes']])),
        dict(name='thicken', action=dict(kind='edit', target=target('gasket', 1),
             operation=dict(kind='extrude_profile', height=dict(parameter='thickness'))))])


def run(binary, folder, reference):
    folder.mkdir()
    c = TrackedClient(binary, folder, reference)
    try:
        caps = c.call(dict(command='capabilities'))
        assert (caps['backend'] == 'explicit-reference') == reference
        if not reference:
            assert caps.get('adapter') is not None
        for detail in ['compact', 'full']:
            c.describe_command('inspect_section', detail=detail)
        source_commands = [dict(command='define_program', program=json.loads(FIXTURE.read_text()))]
        c.apply(source_commands, request_id='housing', detail='compact')
        initial_revision = c.revision
        before = snapshot(c, folder, 'published-before')
        response = c.inspect_section(target(), plane(), expected_revision=initial_revision)
        profile, measured = check(c, response, 1., 'published', target())
        assert before[1]['program'] is not None
        rejected(c, dict(command='inspect_section', expected_revision=initial_revision-1, target=target(), plane=plane()))
        rejected(c, dict(command='inspect_section', expected_revision=initial_revision, target=target(), plane=plane(), token='foreign-or-unknown'))
        invalid = target(); invalid['max_count'] = 36
        rejected(c, dict(command='inspect_section', expected_revision=initial_revision, target=invalid, plane=plane()))
        for invalid_plane in [dict(origin=[0, 0, 0], normal=[0, 0, 1]), dict(origin=[0, 0, 10], normal=[0, 0, 1]), dict(origin=[0, 0, 1], normal=[0, 0, 0])]:
            rejected(c, dict(command='inspect_section', expected_revision=initial_revision, target=target(), plane=invalid_plane))
        unchanged(c, folder, 'published-after', before)
        # Rename the constructor inside a live program so the new semantic
        # output exists only in the prepared revision.
        revised = json.loads(FIXTURE.read_text())
        revised['parameters']['height']['value'] = 2.5
        revised['steps'][0]['name'] = 'private_housing'
        for step in revised['steps'][1:]:
            source = step['action']['target']['source']
            assert source['kind'] == 'output' and source['step'] == 'housing'
            source['step'] = 'private_housing'
        alias = target('private_housing')
        changes = [dict(command='replace_program', program=revised)]
        p = c.prepare(changes, request_id='taller', detail='compact')
        assert p.result['base_revision'] == initial_revision
        before = snapshot(c, folder, 'private-before')
        rejected(c, dict(command='inspect_section', expected_revision=c.revision, target=alias, plane=plane(1.25)))
        response = p.inspect_section(alias, plane(1.25))
        check(c, response, 1.25, 'unpublished_candidate', alias, p.token)
        assert p.inspect_section(alias, plane(1.25)) == response
        unchanged(c, folder, 'private-after', before)
        p.commit(detail='compact')
        assert c.revision == initial_revision+1
        observed = c.inspect_section(alias, plane(1.25))
        check(c, observed, 1.25, 'published', alias)
        assert observed['report'] == response['report']
        rejected(c, dict(command='inspect_section', expected_revision=c.revision, target=alias, plane=plane(), token=p.token))
        replay = c.call(dict(command='apply', expected_revision=p.result['base_revision'], request_id='taller', commands=changes, detail='compact'))
        assert replay['receipt']['replayed'] is True
        # A discarded preview remains unusable; query does not consume its token.
        with c.prepare([dict(command='set_parameters', values=dict(height=2.75))], request_id='discarded', detail='compact') as discarded:
            discarded.inspect_section(alias, plane())
        rejected(c, dict(command='inspect_section', expected_revision=c.revision, target=alias, plane=plane(), token=discarded.token))
        source_mesh = c.call(dict(command='get_mesh'))['mesh']
        result = dict(backend=caps['backend'], adapter=caps.get('adapter'), section=measured,
                      published_and_private_unchanged=True, checkpoint_bytes_including_receipts_unchanged=True,
                      program_editable=True, original_token_published=True, consumed_and_discarded_rejected=True,
                      replay_preserved=True)
    finally:
        (folder/'stderr.log').write_text(c.stderr_tail()); c.close(); c.trace.close()
    gasket_folder = folder/'gasket'; gasket_folder.mkdir()
    g = TrackedClient(binary, gasket_folder, reference)
    try:
        g.apply([dict(command='define_program', program=gasket_program(profile))], request_id='gasket')
        values = []
        for thickness in [3/32, 1/8]:
            if thickness != 3/32:
                g.apply([dict(command='set_parameters', values=dict(thickness=thickness))], request_id='thicker')
            stats = g.inspect()['mesh']
            assert stats['components'] == 1 and stats['boundary_edges'] == 0 and stats['euler_characteristic'] == 0
            expected = measured['physical_area']*thickness
            assert abs(stats['signed_volume']-expected) < 1e-6
            values.append(dict(thickness=thickness, expected_volume=expected, actual_volume=stats['signed_volume']))
        result['gasket'] = dict(poses=values, topology='closed annulus, chi=0', coordinate_space='local plane frame')
        gasket_mesh = g.call(dict(command='get_mesh'))['mesh']
    finally:
        (gasket_folder/'stderr.log').write_text(g.stderr_tail()); g.close(); g.trace.close()
    return result, (source_mesh, gasket_mesh)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode', choices=['reference', 'gpu', 'both'], default='both')
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    binary = args.binary.resolve(); out = args.out.resolve(); out.mkdir(parents=True, exist_ok=False)
    report = dict(status='running', binary_sha256=digest(binary), fixture_sha256=digest(FIXTURE),
                  scope='ordinary read-only section; CPU exact solver; no performance claim', executors={})
    meshes = {}
    try:
        for reference in ([True, False] if args.mode == 'both' else [args.mode == 'reference']):
            name = 'reference' if reference else 'gpu'
            report['executors'][name], meshes[name] = run(binary, out/name, reference)
        if args.mode == 'both':
            report['cpu_gpu_pairs'] = [assert_polymesh_f32_exact(a, b) for a, b in zip(meshes['reference'], meshes['gpu'])]
        report['status'] = 'passed'
    except BaseException as error:
        report.update(status='failed', error=repr(error)); raise
    finally:
        write_json(out/'report.json', report)
    print(out/'report.json')


if __name__ == '__main__':
    main()
