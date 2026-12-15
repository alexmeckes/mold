#!/usr/bin/env python3
"""Untimed ordinary mirror-weld half-housing edit/recovery and CPU/GPU proof.

Fixed source: six-face chamfer-roof half-housing, exact axis plane and side.
Counts, closed incidence, symmetry and volume are independent of kernel helpers.
No projection, tolerance changes, mesh repair or reference fallback.
"""
import argparse
import json
from pathlib import Path

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from review_edge_path_sweep import TrackedClient
from mesh_kernel import Client, KernelError

FIXTURE = ROOT / 'docs/examples/mirror-weld/program.json'


def measure(client, offset, reach):
    mesh = client.call(dict(command='get_mesh'))['mesh']
    stats = client.inspect()['mesh']
    assert (len(mesh['vertices']), len(mesh['edges']), len(mesh['faces'])) == (16, 26, 12)
    assert stats['boundary_edges'] == 0 and stats['components'] == 1
    assert stats['euler_characteristic'] == 2
    expected_volume = 2 * (reach - offset) - .015625
    assert abs(stats['signed_volume'] - expected_volume) < 1e-12
    points = list(mesh['vertices'].values())
    assert min(p[0] for p in points) == 2 * offset - reach
    assert max(p[0] for p in points) == reach
    assert all([2 * offset - p[0], p[1], p[2]] in points for p in points)
    seam = client.call(dict(command='resolve', name='housing.vertices.seam'))['references']
    assert len(seam) == 4
    assert all(mesh['vertices'][str(r['entity']['id'])][0] == offset for r in seam)
    for role, count in [('housing.edges.seam', 4), ('housing.original', 6), ('housing.mirrored', 6), ('housing.vertices.created', 6)]:
        assert len(client.call(dict(command='resolve', name=role))['references']) == count
    return mesh, dict(offset=offset, reach=reach, vertices=16, edges=26, faces=12,
        boundary_edges=0, components=1, euler_characteristic=2,
        signed_volume=stats['signed_volume'], expected_volume=expected_volume, exact_coordinate_symmetry=True,
        exact_plane_seam_vertices=4)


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
        client.apply([dict(command='define_program', program=program)], request_id='housing')
        first, first_report = measure(client, 0, 1)
        write_json(folder / 'baseline.mesh.json', first)
        commands = [dict(command='set_parameters', values=dict(plane_offset=.125, reach=1.25))]
        with client.prepare(commands, request_id='private-plane', detail='compact') as private:
            assert private.result['base_revision'] == client.revision
            assert private.result['preview'] == dict(vertices=16, edges=26, faces=12)
            assert_polymesh_f32_exact(first, client.call(dict(command='get_mesh'))['mesh'])
        private = client.prepare(commands, request_id='move-plane', detail='compact')
        private.commit()
        second, second_report = measure(client, .125, 1.25)
        write_json(folder / 'edited.mesh.json', second)
        replay = client.call(dict(command='apply', expected_revision=private.result['base_revision'],
                                  commands=commands, request_id='move-plane', detail='compact'))
        assert replay['receipt']['replayed'] is True
        assert_polymesh_f32_exact(second, client.call(dict(command='get_mesh'))['mesh'])
        # This f64 value rounds to .125 as f32. It must remain authored and reject.
        import math
        mismatch = math.nextafter(.125, 1)
        revision = client.revision
        try:
            client.apply([dict(command='set_parameters', values=dict(plane_offset=mismatch))], request_id='unrounded-plane')
        except KernelError as error:
            assert 'plane' in str(error).lower() or 'seam' in str(error).lower()
        else:
            raise AssertionError('unrounded f64 plane mismatch accepted')
        assert client.revision == revision
        assert_polymesh_f32_exact(second, client.call(dict(command='get_mesh'))['mesh'])
        client.call(dict(command='undo', expected_revision=client.revision))
        measure(client, 0, 1)
        client.call(dict(command='redo', expected_revision=client.revision))
        measure(client, .125, 1.25)
        checkpoint = folder / 'housing.native.json'
        client.call(dict(command='save', path=str(checkpoint)))
        with Client(binary, reference=reference) as reopened:
            reopened.call(dict(command='load', expected_revision=0, path=str(checkpoint)))
            actual, _ = measure(reopened, .125, 1.25)
            assert_polymesh_f32_exact(second, actual)
        rejection = None
        if old_reader:
            with Client(old_reader, reference=True) as old:
                try:
                    old.call(dict(command='load', expected_revision=0, path=str(checkpoint)))
                except KernelError as error:
                    assert 'mirror_weld' in json.dumps(error.response)
                    rejection = error.response
                else:
                    raise AssertionError('old reader accepted mirror_weld intent')
        return dict(backend=caps['backend'], adapter=caps.get('adapter'), poses=[first_report, second_report],
            preview_discard=True, replay=True, unrounded_plane_atomic_rejection=True,
            undo_redo=True, native_reopen_exact=True, old_reader_rejected=rejection), [first, second]
    finally:
        (folder / 'stderr.log').write_text(client.stderr_tail())
        client.close()
        client.trace.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--mode', choices=['reference', 'gpu', 'both'], default='both')
    parser.add_argument('--old-reader', type=Path)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    binary = args.binary.resolve()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    report = dict(status='running', binary_sha256=digest(binary), fixture_sha256=digest(FIXTURE),
        scope='ordinary axis-aligned mirror weld of explicit seam; closed chamfer-roof block, no hollow shell or performance claim', executors={})
    meshes = {}
    try:
        for reference in ([True, False] if args.mode == 'both' else [args.mode == 'reference']):
            name = 'reference' if reference else 'gpu'
            result, poses = run(binary, out / name, reference, args.old_reader)
            report['executors'][name] = result
            meshes[name] = poses
        if args.mode == 'both':
            report['cpu_gpu_pairs'] = [assert_polymesh_f32_exact(a, b) for a, b in zip(meshes['reference'], meshes['gpu'])]
        report['status'] = 'passed'
    except BaseException as error:
        report.update(status='failed', error=repr(error))
        raise
    finally:
        write_json(out / 'report.json', report)
    print(out / 'report.json')


if __name__ == '__main__':
    main()
