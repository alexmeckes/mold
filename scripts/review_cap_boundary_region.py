#!/usr/bin/env python3
"""Untimed two-port housing cap, Scalar edit and CPU/GPU/native recovery proof.

Expectations come from authored grid topology, planar ring integration and the
box-minus-two-through-ports formula, independently of kernel triangulation.
The cap reuses existing positions; GPU-configured execution is not GPU topology.
"""
import argparse
import collections
import copy
import json
import math
from pathlib import Path

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from review_edge_path_sweep import TrackedClient, refs, scalar
from mesh_kernel import Client, KernelError

FIXTURE = ROOT / 'docs/examples/cap-boundary-region/program.json'


def volume(mesh):
    result = 0
    for face in mesh['faces'].values():
        starts = [0] + face.get('hole_starts', []) + [len(face['vertices'])]
        for start, stop in zip(starts, starts[1:]):
            points = [mesh['vertices'][str(v)] for v in face['vertices'][start:stop]]
            a = points[0]
            for b, c in zip(points[1:-1], points[2:]):
                result += sum(a[k] * (b[(k+1)%3] * c[(k+2)%3] - b[(k+2)%3] * c[(k+1)%3]) for k in range(3)) / 6
    return result


def measure(client, height, half_width):
    mesh = client.call(dict(command='get_mesh'))['mesh']
    stats = client.inspect()['mesh']
    assert (len(mesh['vertices']), len(mesh['edges']), len(mesh['faces'])) == (48, 86, 38)
    assert stats['boundary_edges'] == 0 and stats['components'] == 1
    assert stats['triangles'] == 100 and stats['euler_characteristic'] == -2
    incidence = collections.Counter()
    for face in mesh['faces'].values():
        starts = [0] + face.get('hole_starts', []) + [len(face['vertices'])]
        for start, stop in zip(starts, starts[1:]):
            ring = face['vertices'][start:stop]
            incidence.update(tuple(sorted((a,b))) for a,b in zip(ring,ring[1:]+ring[:1]))
    assert set(incidence.values()) == {2}
    expected = (4 * half_width - 2) * height
    measured = volume(mesh)
    assert abs(measured - expected) < 1e-12
    cap_id, = refs(client, 'lid.cap', 'face', 1)
    cap = mesh['faces'][str(cap_id)]
    assert cap['hole_starts'] == [16,20] and cap['hole_names'] == ['left_port','right_port']
    assert cap['material'] == 9 and cap.get('shading', 'flat') == 'flat'
    uv_error = 0
    for v, uv in zip(cap['vertices'], cap['corner_uvs']):
        x,y,z = mesh['vertices'][str(v)]
        assert z == height
        target = [(x + half_width) / (2 * half_width), (y + 1) / 2]
        uv_error = max(uv_error, *(abs(a-b) for a,b in zip(uv,target)))
        assert all(0 <= a <= 1 for a in uv)
    assert uv_error <= 1e-7
    for domain, kind in [('edges','edge'),('vertices','vertex')]:
        for role,count in [('outer',16),('holes.left_port',4),('holes.right_port',4),('rims',24)]:
            refs(client, f'lid.{domain}.{role}', kind, count)
    # Source face corner order is checked against authored indexed stations,
    # never against generated IDs or kernel triangulation/volume helpers.
    source = json.loads(FIXTURE.read_text())['steps'][0]['action']['params']
    controls = dict(height=height, half_width=half_width)
    expected_points = [[scalar(v, controls) for v in point] for point in source['positions']]
    for face_id, indices in zip(refs(client, 'housing.faces', 'face', 37), source['faces']):
        face = mesh['faces'][str(face_id)]
        assert [mesh['vertices'][str(v)] for v in face['vertices']] == [expected_points[i] for i in indices]
        assert face['corner_uvs'] == [[0,0]] * len(indices)
        assert face['material'] == 3 and face.get('shading', 'flat') == 'flat'
    return mesh, dict(height=height, half_width=half_width, vertices=48,edges=86,faces=38,
        physical_triangles=100, boundary_edges=0, components=1, euler_characteristic=-2,
        expected_volume=expected, independent_ring_integrated_volume=measured,
        cap_holes=['left_port','right_port'], max_normalized_uv_error=uv_error,
        source_corner_order_and_fields_preserved=True)


def reject_old(binary, path, command):
    if binary is None:
        return None
    with Client(binary, reference=True) as client:
        try:
            client.call(dict(command=command, expected_revision=0, path=str(path)))
        except KernelError as error:
            diagnostic = str(error.response.get('error', ''))
            if 'unknown variant `cap_boundary_region`' in diagnostic:
                reason = 'unknown cap_boundary_region operation'
            else:
                assert 'cap_boundary_region_v1' in diagnostic, error.response
                reason = 'unsupported cap_boundary_region_v1 capability'
            assert error.response['revision'] == 0, error.response
            return dict(reason=reason, revision=0)
        raise AssertionError('old reader accepted named cap command history')


def asset_recovery(binary, folder, reference, program, old_reader):
    with Client(binary, reference=reference) as client:
        client.call(dict(command='asset_begin', expected_revision=0))
        client.call(dict(command='asset_apply', expected_revision=0, request_id='cap-part', commands=[dict(command='define_part', name='housing', program=program)]))
        client.call(dict(command='asset_apply', expected_revision=1, request_id='resize-part', commands=[dict(command='edit_part', part='housing', commands=[dict(command='set_parameters', values=dict(height=1.25,half_width=2.25))])]))
        before = client.call(dict(command='asset_get_mesh', part='housing'))['mesh']
        assert abs(volume(before)-8.75) < 1e-12
        path = folder / 'multiport.asset.native.json'
        client.call(dict(command='asset_save', path=str(path)))
    with Client(binary, reference=reference) as client:
        client.call(dict(command='asset_load', expected_revision=0, path=str(path)))
        after = client.call(dict(command='asset_get_mesh', part='housing'))['mesh']
        assert_polymesh_f32_exact(before, after)
    return dict(native_reopen_exact=True, old_reader_rejected=reject_old(old_reader,path,'asset_load'))


def run(binary, folder, reference, old_reader):
    folder.mkdir()
    client = TrackedClient(binary, folder, reference)
    try:
        caps = client.call(dict(command='capabilities'))
        if reference:
            assert caps['backend'] == 'explicit-reference'
        else:
            assert caps['backend'] != 'explicit-reference' and caps.get('adapter') is not None
        program = json.loads(FIXTURE.read_text())
        client.apply([dict(command='define_program',program=program)],request_id='multiport')
        first, baseline = measure(client,1,2)
        write_json(folder/'baseline.mesh.json',first)
        changes = [dict(command='set_parameters',values=dict(height=1.25,half_width=2.25))]
        with client.prepare(changes,request_id='private-resize',detail='compact') as private:
            assert private.result['preview'] == dict(vertices=48,edges=86,faces=38)
            assert private.result['base_revision'] == client.revision
            assert_polymesh_f32_exact(first,client.call(dict(command='get_mesh'))['mesh'])
        private = client.prepare(changes,request_id='resize',detail='compact')
        private.commit()
        second, edited = measure(client,1.25,2.25)
        write_json(folder/'edited.mesh.json',second)
        replay = client.call(dict(command='apply',expected_revision=private.result['base_revision'],commands=changes,request_id='resize',detail='compact'))
        assert replay['receipt']['replayed'] is True
        assert_polymesh_f32_exact(second,client.call(dict(command='get_mesh'))['mesh'])
        revision = client.revision
        for label in ['duplicate-hole','one-f32-ulp-noncoplanar']:
            bad = copy.deepcopy(program)
            bad['parameters']['height']['value'] = 1.25
            bad['parameters']['half_width']['value'] = 2.25
            if label == 'duplicate-hole':
                bad['steps'][1]['action']['operation']['holes'][1]['name'] = 'left_port'
            else:
                bad['steps'][0]['action']['params']['positions'][24][2] = 1.2500001192092896
            try:
                client.apply([dict(command='replace_program',program=bad)],request_id=label)
            except KernelError as error:
                if label != 'duplicate-hole':
                    assert 'coplanar' in json.dumps(error.response).lower()
            else:
                raise AssertionError(f'{label} accepted')
            assert client.revision == revision
            assert_polymesh_f32_exact(second,client.call(dict(command='get_mesh'))['mesh'])
        client.call(dict(command='undo',expected_revision=client.revision));measure(client,1,2)
        client.call(dict(command='redo',expected_revision=client.revision));measure(client,1.25,2.25)
        path = folder/'multiport.native.json'
        client.call(dict(command='save',path=str(path)))
        with Client(binary,reference=reference) as reopened:
            reopened.call(dict(command='load',expected_revision=0,path=str(path)))
            actual,_ = measure(reopened,1.25,2.25)
            assert_polymesh_f32_exact(second,actual)
        report = dict(backend=caps['backend'],adapter=caps.get('adapter'),poses=[baseline,edited],
            preview_discard=True,replay=True,invalid_edits_atomic=True,undo_redo=True,
            native_reopen_exact=True,old_reader_rejected=reject_old(old_reader,path,'load'))
    finally:
        (folder/'stderr.log').write_text(client.stderr_tail())
        client.close();client.trace.close()
    report['asset'] = asset_recovery(binary,folder,reference,program,old_reader)
    return report,[first,second]


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    parser.add_argument('--old-reader',type=Path)
    parser.add_argument('--out',type=Path,required=True)
    args=parser.parse_args();binary=args.binary.resolve();out=args.out.resolve();out.mkdir(parents=True,exist_ok=False)
    report=dict(status='running',binary_sha256=digest(binary),fixture_sha256=digest(FIXTURE),
        scope='ordinary source-preserving planar cap with two named holes; topology on CPU; no performance claim',executors={})
    meshes={}
    try:
        for reference in ([True,False] if args.mode=='both' else [args.mode=='reference']):
            name='reference' if reference else 'gpu'
            report['executors'][name],meshes[name]=run(binary,out/name,reference,args.old_reader)
        if args.mode=='both':
            report['cpu_gpu_pairs']=[assert_polymesh_f32_exact(a,b) for a,b in zip(meshes['reference'],meshes['gpu'])]
        report['status']='passed'
    except BaseException as error:
        report.update(status='failed',error=repr(error));raise
    finally:
        write_json(out/'report.json',report)
    print(out/'report.json')

if __name__=='__main__':
    main()
