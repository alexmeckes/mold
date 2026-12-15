#!/usr/bin/env python3
"""Untimed mixed ordinary trim/section preservation proof against frozen source.

Two existing independently authored components: a closed tri/quad through-port
housing and a protected gland with two named-hole polygon caps. No rebuilt or
snapped targets, relaxed guards, fallback, builds or timing measurements.
"""
import argparse
import copy
from fractions import Fraction as F
import json
import math
from pathlib import Path
import struct

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from review_edge_path_sweep import TrackedClient, refs
from review_cap_boundary_region import volume
from mesh_kernel import Client, KernelError

FOLDER = ROOT/'docs/examples/plane-trim-mixed'
FIXTURE = FOLDER/'program.json'
FROZEN_PROGRAM = FOLDER/'frozen-source.program.json'
FROZEN_MESH = ROOT/'crates/mesh-model/tests/fixtures/plane-trim-mixed-components.mesh.json'
RIM = [(2., .75), (1.5, 1.25), (-1.25, 1.25), (-2., .625),
       (-2., -.75), (-1.5, -1.25), (1.25, -1.25), (2., -.625)]
BORE = [(x/4+.25, y/2-.125) for x, y in RIM]
OUTER = [(3., 0.), (3.5, -.75), (4.5, -.75), (5., .375), (3.75, .875)]
HOLE = [(3.5, 0.), (3.875, .375), (4.375, 0.)]
SX, SY = .25, -.125


def moments(points):
    a = mx = my = F(0)
    for (x, y), (u, v) in zip(points, points[1:]+points[:1]):
        x, y, u, v = map(F, (x, y, u, v)); cross = x*v-u*y
        a += cross/2; mx += (x+u)*cross/6; my += (y+v)*cross/6
    return a, mx, my


A, MX, MY = [x-y for x, y in zip(moments(RIM), moments(BORE))]
GLAND_VOLUME = (abs(moments(OUTER)[0])-abs(moments(HOLE)[0]))*F(2.5)
assert (A, MX, MY, GLAND_VOLUME) == (F(2079,256), F(-297,1024), F(297,2048), F(1265,256))


def expected(height):
    return GLAND_VOLUME+A*F(height)+MX*F(SX)+MY*F(SY)


def target(step='housing', count=32):
    return dict(source=dict(kind='output', step=step, role='faces'), entity_kind='face', min_count=count, max_count=count)


def plane(height=1.125):
    return dict(origin=[0., 0., height], normal=[-SX, -SY, 1.])


def params(height=1.125):
    return dict(plane=plane(height), keep='negative', cap=True, material=79, max_rounding_error=1e-6)


GLAND_ROLES = [('top', 1), ('bottom', 1), ('outer_walls', 5), ('hole_walls', 3)]


def gland_target():
    targets = [dict(source=dict(kind='output', step='grommet_body', role=role),
                    entity_kind='face', min_count=n, max_count=n) for role,n in GLAND_ROLES]
    return dict(source=dict(kind='union', targets=targets), entity_kind='face', min_count=10, max_count=10)


def faces_for(client, step=None, count=None):
    if step is not None:
        return refs(client, step+'.faces', 'face', count)
    ids = [i for role,n in GLAND_ROLES for i in refs(client,'grommet_body.'+role,'face',n)]
    assert len(set(ids)) == 10
    return ids


def protected(mesh, face_ids):
    faces = {str(i): mesh['faces'][str(i)] for i in face_ids}
    assert len(faces) == 10
    vertices = {str(v) for f in faces.values() for v in f['vertices']}
    assert len(vertices) == 16
    edges = {i: e for i, e in mesh['edges'].items() if all(str(v) in vertices for v in e['vertices'])}
    assert len(edges) == 24
    # This is an isolated comparison view. Its next_id pins the original view;
    # global result allocation is separately checked by the actual model guards.
    return dict(vertices={i: mesh['vertices'][i] for i in vertices}, faces=faces, edges=edges,
        game_attributes={name: {i: rows[i] for i in faces if i in rows}
                         for name, rows in mesh.get('game_attributes', {}).items()}, next_id=0)


def physical_signature(mesh, face_ids):
    """Coordinate bijection for full regeneration; all winding/fields/order checked."""
    part = protected(mesh, face_ids)
    bits = lambda row: tuple(struct.pack('>f', x).hex() for x in row)
    points = {i: bits(p) for i, p in part['vertices'].items()}
    assert len(set(points.values())) == len(points) == 16
    records = []
    for i, face in part['faces'].items():
        f = copy.deepcopy(face)
        f['vertices'] = [points[str(v)] for v in f['vertices']]
        f['corner_uvs'] = [bits(p) for p in f['corner_uvs']]
        for channel in ['uv1', 'colors']:
            values = part['game_attributes'].get(channel, {}).get(i)
            f[channel] = None if values is None else [bits(p) for p in values]
        records.append(f)
    edges = []
    for edge in part['edges'].values():
        e = copy.deepcopy(edge)
        e['vertices'] = [points[str(v)] for v in e['vertices']]  # endpoint order retained
        e['crease'] = bits([e['crease']])[0]
        edges.append(e)
    canonical = lambda value: json.dumps(value, sort_keys=True, separators=(',', ':'))
    return canonical(dict(vertices=sorted(points.values()), faces=sorted(map(canonical, records)), edges=sorted(map(canonical, edges))))


def reject(client, request):
    try:
        client.call(request)
    except KernelError as error:
        return error.response
    raise AssertionError('unsupported selected domain accepted')


def section(client, query_target, token=None):
    r = client.inspect_section(query_target, plane(), expected_revision=client.revision, token=token)
    assert r['read_only'] is True and r['document_changed'] is False and r['token'] == token
    assert r['entity_scope'] == ('published' if token is None else 'unpublished_candidate')
    region, = r['report']['regions']; hole, = region['holes']
    for actual, authored in [(region['outer'], RIM), (hole, BORE)]:
        remaining = [[x, y, 1.125+SX*x+SY*y] for x, y in authored]
        assert len(actual) == len(remaining) == 8
        for p in actual:
            i = min(range(len(remaining)), key=lambda i: math.dist(p, remaining[i]))
            assert math.dist(p, remaining.pop(i)) < 1e-12
    profile = region['profile']; local_hole, = profile['holes']
    local_area = abs(float(moments(profile['outer'])[0]))-abs(float(moments(local_hole['points'])[0]))
    area = float(A)*math.sqrt(1+SX*SX+SY*SY)
    assert abs(local_area-area) < 1e-11
    frame = r['report']['frame']
    for local, world in [(profile['outer'], region['outer']), (local_hole['points'], hole)]:
        for (u, v), p in zip(local, world):
            assert math.dist(p, [frame['origin'][k]+u*frame['x'][k]+v*frame['y'][k] for k in range(3)]) < 2e-12
    if token is None:
        allowed = set(faces_for(client, 'housing', 32))
    else:
        matching = dict(source=dict(kind='query',query=dict(kind='material',material=5)),
                        entity_kind='face',min_count=32,max_count=32)
        rows = client.inspect_preview(token, matching, detail_limit=64)['region']['entities']
        allowed = {row['id'] for row in rows}
    assert set(region['source_faces']) <= allowed
    assert len(region['source_faces']) == 16
    return r


def frozen_route(binary, folder, reference, direct):
    folder.mkdir(); c = TrackedClient(binary, folder, reference)
    try:
        source = json.loads(FROZEN_PROGRAM.read_text())
        c.apply([dict(command='define_program', program=source)], request_id='source')
        before = c.call(dict(command='get_mesh'))['mesh']
        frozen = json.loads(FROZEN_MESH.read_text())
        assert_polymesh_f32_exact(frozen, before)
        stats = c.inspect()['mesh']
        assert (stats['vertices'], stats['edges'], stats['faces'], stats['triangles']) == (48, 88, 42, 96)
        assert abs(stats['signed_volume']-float(A*F(2.5)+GLAND_VOLUME)) < 1e-8
        source_path = folder/'before-query.native.json'; c.call(dict(command='save_compact', path=str(source_path)))
        published = section(c, target())
        reject(c, dict(command='inspect_section', expected_revision=c.revision, target=gland_target(), plane=plane()))
        after_path = folder/'after-query.native.json'; c.call(dict(command='save_compact', path=str(after_path)))
        assert source_path.read_bytes() == after_path.read_bytes()
        alias = target('private_housing',32)
        candidate = json.loads(FIXTURE.read_text())
        candidate['steps'].pop()
        candidate['parameters']['height']['value'] = 3.
        # Regenerate both components privately: candidate ancestry IDs can differ
        # even though the fixed gland and section's physical outline stay fixed.
        candidate['steps'][0]['name'] = 'private_housing'
        for step in candidate['steps'][1:]:
            src = step['action'].get('target', {}).get('source', {})
            if src.get('kind') == 'output' and src['step'] == 'housing':
                src['step'] = 'private_housing'
        preview_commands = [dict(command='replace_program', program=candidate)]
        with c.prepare(preview_commands, request_id='private', detail='compact') as p:
            a = folder/'private-before.native.json'; b = folder/'private-after.native.json'
            c.call(dict(command='save_compact', path=str(a)))
            reject(c, dict(command='inspect_section', expected_revision=c.revision, target=alias, plane=plane()))
            private = section(c, alias, p.token)
            assert private['report']['frame'] == published['report']['frame']
            c.call(dict(command='save_compact', path=str(b))); assert a.read_bytes() == b.read_bytes()
        c.apply([dict(command='bake_program')], request_id='bake')
        gland_selection = gland_target()
        edge_target = dict(source=dict(kind='edges', target=gland_selection), entity_kind='edge', min_count=24, max_count=24)
        vertex_target = dict(source=dict(kind='vertices', target=gland_selection), entity_kind='vertex', min_count=16, max_count=16)
        finish = [dict(command='select_target', name=name, target=t) for name, t in [('gland_faces',gland_selection),('gland_edges',edge_target),('gland_vertices',vertex_target)]]
        finish += [dict(command='apply_to_target', target=gland_selection, operation=dict(kind='game', edit=dict(kind='project_uv', projection=dict(kind='planar',origin=[0,0,0],u=[1,0,0],v=[0,1,0]),channel=1))),
                   dict(command='apply_to_target', target=gland_selection, operation=dict(kind='game',edit=dict(kind='set_colors',rgba=[.875,.125,.375,1.]))),
                   dict(command='apply_to_target', target=gland_selection, operation=dict(kind='set_face_shading',shading='smooth')),
                   dict(command='apply_to_target', target=edge_target, operation=dict(kind='set_edge_attributes',seam=True,crease=.375))]
        c.apply(finish, request_id='gland-finish')
        before = c.call(dict(command='get_mesh'))['mesh']; gland = refs(c,'gland_faces','face',10)
        edge_ids = refs(c,'gland_edges','edge',24); vertex_ids = refs(c,'gland_vertices','vertex',16)
        part = protected(before,gland); assert len(part['game_attributes']['uv1']) == len(part['game_attributes']['colors']) == 10
        rejected_revision = c.revision
        reject(c, dict(command='apply',expected_revision=c.revision,request_id='selected-ngons',commands=[dict(command='apply_to_target',target=gland_selection,operation=dict(kind='plane_trim',params=params()))]))
        assert c.revision == rejected_revision; assert_polymesh_f32_exact(before,c.call(dict(command='get_mesh'))['mesh'])
        if direct:
            command = dict(command='operation',operation=dict(kind='plane_trim',parameters=dict(faces=faces_for(c,'housing',32),params=params())),output_prefix='cut')
        else:
            command = dict(command='apply_to_target',target=target(),operation=dict(kind='plane_trim',params=params()),output_prefix='cut')
        c.apply([command],request_id='trim')
        after = c.call(dict(command='get_mesh'))['mesh']; assert_polymesh_f32_exact(part,protected(after,gland))
        assert refs(c,'gland_faces','face',10) == gland and refs(c,'gland_edges','edge',24) == edge_ids and refs(c,'gland_vertices','vertex',16) == vertex_ids
        assert set(refs(c,'cut.untouched','face',10)) == set(gland)
        actual = volume(after); assert abs(actual-float(expected(1.125))) < 2e-6
        assert abs(c.inspect()['mesh']['signed_volume']-actual) < 1e-9
        path=folder/'mixed.native.json'; c.call(dict(command='save_compact',path=str(path)))
    finally:
        (folder/'stderr.log').write_text(c.stderr_tail());c.close();c.trace.close()
    with Client(binary,reference=reference) as reopened:
        reopened.call(dict(command='load',expected_revision=0,path=str(path),detail='compact'))
        assert_polymesh_f32_exact(after,reopened.call(dict(command='get_mesh'))['mesh'])
    return dict(frozen_source_exact=True, source_triangles=96, published_private_queries_unchanged=True,
        protected_original_ids_and_all_records_exact=True, selected_ngons_rejected=True,
        expected_volume=str(expected(1.125)),actual_volume=actual,native_reopen_exact=True), after


def editable(binary, folder, reference):
    folder.mkdir();c=TrackedClient(binary,folder,reference)
    try:
        program=json.loads(FIXTURE.read_text());c.apply([dict(command='define_program',program=program)],request_id='mixed')
        mesh=c.call(dict(command='get_mesh'))['mesh']; sig=physical_signature(mesh,faces_for(c)); poses=[]
        for H in [1.125,1.5]:
            if H==1.5:
                changes=[dict(command='set_parameters',values=dict(height=3.,plane_height=H))]
                before=copy.deepcopy(mesh)
                with c.prepare(changes,request_id='taller',detail='compact') as p:
                    assert_polymesh_f32_exact(before,c.call(dict(command='get_mesh'))['mesh']);p.commit()
                replay=c.call(dict(command='apply',expected_revision=p.result['base_revision'],request_id='taller',commands=changes,detail='compact'));assert replay['receipt']['replayed'] is True
                mesh=c.call(dict(command='get_mesh'))['mesh']
            assert physical_signature(mesh,faces_for(c))==sig
            actual=volume(mesh);assert abs(actual-float(expected(H)))<2e-6
            stats=c.inspect()['mesh'];assert stats['components']==2 and stats['boundary_edges']==0 and stats['euler_characteristic']==0
            poses.append(dict(plane_height=H,expected_volume=str(expected(H)),actual_volume=actual))
        before=copy.deepcopy(mesh);revision=c.revision
        reject(c,dict(command='apply',expected_revision=revision,request_id='zero-error',commands=[dict(command='set_parameters',values=dict(rounding_error=0.))]));assert c.revision==revision;assert_polymesh_f32_exact(before,c.call(dict(command='get_mesh'))['mesh'])
        path=folder/'editable.native.json';c.call(dict(command='save_compact',path=str(path)))
    finally:
        (folder/'stderr.log').write_text(c.stderr_tail());c.close();c.trace.close()
    with Client(binary,reference=reference) as reopened:
        reopened.call(dict(command='load',expected_revision=0,path=str(path),detail='compact'));assert_polymesh_f32_exact(mesh,reopened.call(dict(command='get_mesh'))['mesh'])
    with Client(binary,reference=reference) as asset:
        asset.call(dict(command='asset_begin',expected_revision=0))
        asset.call(dict(command='asset_apply',expected_revision=0,request_id='part',commands=[dict(command='define_part',name='assembly',program=program)]))
        source=asset.call(dict(command='asset_get_mesh',part='assembly'))['mesh'];assert abs(volume(source)-float(expected(1.125)))<2e-6
        asset.call(dict(command='asset_apply',expected_revision=1,request_id='raise',commands=[dict(command='edit_part',part='assembly',commands=[dict(command='set_parameters',values=dict(height=3.,plane_height=1.5))])]))
        final=asset.call(dict(command='asset_get_mesh',part='assembly'))['mesh'];assert_polymesh_f32_exact(mesh,final)
        asset_path=folder/'mixed.asset.native.json';asset.call(dict(command='asset_save_compact',path=str(asset_path)))
    with Client(binary,reference=reference) as reopened:
        reopened.call(dict(command='asset_load',expected_revision=0,path=str(asset_path),detail='compact'));assert_polymesh_f32_exact(final,reopened.call(dict(command='asset_get_mesh',part='assembly'))['mesh'])
    return dict(poses=poses,protected_bijection_and_fields_exact=True,preview_private=True,replay_preserved=True,
        zero_error_atomic=True,ordinary_and_embedded_native_exact=True),mesh


def run(binary,folder,reference):
    folder.mkdir()
    with Client(binary,reference=reference) as c:
        caps=c.call(dict(command='capabilities'));assert (caps['backend']=='explicit-reference')==reference
        if not reference:assert caps.get('adapter') is not None
    report=dict(backend=caps['backend'],adapter=caps.get('adapter'));meshes=[]
    for direct in [False,True]:
        name='direct' if direct else 'selection';report[name],mesh=frozen_route(binary,folder/name,reference,direct);meshes.append(mesh)
    report['program'],mesh=editable(binary,folder/'program',reference);meshes.append(mesh)
    return report,meshes


def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli');p.add_argument('--mode',choices=['reference','gpu','both'],default='both');p.add_argument('--out',type=Path,required=True)
    a=p.parse_args();binary=a.binary.resolve();out=a.out.resolve();out.mkdir(parents=True,exist_ok=False)
    report=dict(status='running',timings=False,binary_sha256=digest(binary),fixture_sha256=digest(FIXTURE),frozen_source_program_sha256=digest(FROZEN_PROGRAM),frozen_source_mesh_sha256=digest(FROZEN_MESH),executors={});meshes={}
    try:
        for ref in ([True,False] if a.mode=='both' else [a.mode=='reference']):
            name='reference' if ref else 'gpu';report['executors'][name],meshes[name]=run(binary,out/name,ref)
        if a.mode=='both':report['cpu_gpu_pairs']=[assert_polymesh_f32_exact(x,y) for x,y in zip(meshes['reference'],meshes['gpu'])]
        report['status']='passed'
    except BaseException as error:report.update(status='failed',error=repr(error));raise
    finally:write_json(out/'report.json',report)
    print(out/'report.json')


if __name__=='__main__':main()
