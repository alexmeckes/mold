#!/usr/bin/env python3
"""Build/edit the source-edge hatch bead and compare actual CPU/GPU results.

No timings, inferred guide, resampling or fallback. Writes only a fresh directory.
Physical expectations use actual represented source stations and independent
planar chord-bisector frames, not kernel frame helpers or ideal ellipse tangents.
"""
import argparse
import copy
import json
import math
from pathlib import Path

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from mesh_kernel import Client, KernelError

FIXTURE = ROOT / 'docs/examples/edge-path-sweep/program.json'
CORNER_BOUND = 2e-7


class TrackedClient(Client):
    def __init__(self, binary, folder, reference):
        self.trace = (folder / 'protocol.jsonl').open('x')
        super().__init__(binary, reference=reference)

    def _call(self, request, on_send=None):
        try:
            result = super()._call(request, on_send=on_send)
        except KernelError as error:
            self.trace.write(json.dumps(dict(request=request, response=error.response)) + '\n')
            self.trace.flush()
            raise
        self.trace.write(json.dumps(dict(request=request, result=result)) + '\n')
        self.trace.flush()
        return result


def unit(vector):
    length = math.sqrt(sum(x * x for x in vector))
    assert length > 0
    return [x / length for x in vector]


def refs(client, role, kind, count):
    rows = client.call(dict(command='resolve', name=role))['references']
    assert len(rows) == count and all(r['entity']['kind'] == kind for r in rows)
    return [r['entity']['id'] for r in rows]


def scalar(value, controls):
    if isinstance(value, dict):
        return controls[value['parameter']] * value.get('scale', 1) + value.get('offset', 0)
    return value


def measure(client, width):
    mesh = client.call(dict(command='get_mesh'))['mesh']
    guide = refs(client, 'bead.vertices.guide', 'vertex', 32)
    created = refs(client, 'bead.vertices.created', 'vertex', 256)
    points = [mesh['vertices'][str(v)] for v in guide]
    program = json.loads(FIXTURE.read_text())
    source = program['steps'][0]['action']['params']['positions']
    controls = dict(width=width, bead_radius=.04)
    for actual, authored in zip(points, source):
        target = [scalar(v, controls) for v in authored]
        assert all(abs(a - b) <= 1e-7 for a, b in zip(actual, target)), (actual, target)
        assert actual[2] == 0
    local = [[scalar(v, controls) for v in point]
             for point in program['steps'][1]['action']['operation']['params']['section']]
    errors, plane_errors, minimum_z = [], [], math.inf
    for i, center in enumerate(points):
        previous, following = points[(i - 1) % 32], points[(i + 1) % 32]
        incoming = unit([a - b for a, b in zip(center, previous)])
        outgoing = unit([a - b for a, b in zip(following, center)])
        tangent = unit([a + b for a, b in zip(incoming, outgoing)])
        x = [-tangent[1], tangent[0], 0]
        ring = refs(client, f'bead.vertices.ring_{i}', 'vertex', 8)
        assert ring == created[i * 8:(i + 1) * 8]
        for vertex, (u, v) in zip(ring, local):
            actual = mesh['vertices'][str(vertex)]
            target = [center[k] + x[k] * u + (v if k == 2 else 0) for k in range(3)]
            error = math.dist(actual, target)
            assert error <= CORNER_BOUND, (i, vertex, error, actual, target)
            errors.append(error)
            plane_errors.append(abs(sum((actual[k] - center[k]) * tangent[k] for k in range(3))))
            minimum_z = min(minimum_z, actual[2])
    assert minimum_z >= .04 - CORNER_BOUND
    walls = refs(client, 'bead.sweep', 'face', 512)
    assert all(mesh['faces'][str(f)]['material'] == 3 for f in walls)
    assert len(refs(client, 'bead.edges.guide', 'edge', 32)) == 32
    return mesh, dict(width=width, guide_stations=32, section_points=8,
        created_vertices=256, generated_wall_triangles=512,
        max_actual_source_corner_error=max(errors), max_ring_plane_error=max(plane_errors),
        minimum_bead_z=minimum_z, corner_bound=CORNER_BOUND,
        definition='actual source chord bisectors; not ideal ellipse tangents')


def run(binary, folder, reference, old_reader=None):
    folder.mkdir()
    client = TrackedClient(binary, folder, reference)
    try:
        caps = client.call(dict(command='capabilities'))
        if reference:
            assert caps['backend'] == 'explicit-reference'
        else:
            assert caps['backend'] != 'explicit-reference' and caps.get('adapter') is not None
        p = json.loads(FIXTURE.read_text())
        client.apply([dict(command='define_program', program=p)], request_id='hatch-bead')
        first, first_report = measure(client, 2.4)
        write_json(folder / 'width-2.4.mesh.json', first)
        changes = [dict(command='set_parameters', values=dict(width=2.7))]
        with client.prepare(changes, request_id='inspect-wide', detail='compact') as private:
            assert private.result['base_revision'] == client.revision
            assert private.result['preview'] == dict(vertices=288, edges=800, faces=513)
            assert_polymesh_f32_exact(first, client.call(dict(command='get_mesh'))['mesh'])
        private = client.prepare(changes, request_id='widen-hatch', detail='compact')
        private.commit()
        second, second_report = measure(client, 2.7)
        write_json(folder / 'width-2.7.mesh.json', second)
        replay = client.call(dict(command='apply', expected_revision=private.result['base_revision'],
                                  commands=changes, request_id='widen-hatch', detail='compact'))
        assert replay['receipt']['replayed'] is True
        assert_polymesh_f32_exact(second, client.call(dict(command='get_mesh'))['mesh'])
        before_revision = client.revision
        bad = copy.deepcopy(p)
        bad['steps'][0]['action']['params']['vertex_groups']['next'] = [16]
        try:
            client.apply([dict(command='replace_program', program=bad)], request_id='bad-next')
        except KernelError:
            pass
        else:
            raise AssertionError('nonadjacent next anchor accepted')
        assert client.revision == before_revision
        assert_polymesh_f32_exact(second, client.call(dict(command='get_mesh'))['mesh'])
        client.call(dict(command='undo', expected_revision=client.revision))
        measure(client, 2.4)
        client.call(dict(command='redo', expected_revision=client.revision))
        measure(client, 2.7)
        checkpoint = folder / 'hatch.native.json'
        client.call(dict(command='save', path=str(checkpoint)))
        old_reader_rejected = None
        if old_reader is not None:
            with Client(old_reader, reference=True) as old:
                try:
                    old.call(dict(command='load', expected_revision=0, path=str(checkpoint)))
                except KernelError as error:
                    assert 'edge_path_sweep' in json.dumps(error.response)
                    old_reader_rejected = error.response
                else:
                    raise AssertionError('old reader accepted new modeling intent')
        with Client(binary, reference=reference) as reopened:
            reopened.call(dict(command='load', expected_revision=0, path=str(checkpoint)))
            actual, _ = measure(reopened, 2.7)
            assert_polymesh_f32_exact(second, actual)
        return dict(backend=caps['backend'], adapter=caps.get('adapter'), poses=[first_report, second_report],
                    preview_discard=True, replay=True, failed_anchor_atomic=True,
                    undo_redo=True, native_reopen_exact=True,
                    old_reader_rejected=old_reader_rejected), [first, second]
    finally:
        (folder / 'stderr.log').write_text(client.stderr_tail())
        client.close()
        client.trace.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--mode', choices=['reference', 'gpu', 'both'], default='both')
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--old-reader', type=Path, help='frozen release built before edge_path_sweep_v1')
    args = parser.parse_args()
    binary = args.binary.resolve()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    report = dict(status='running', binary_sha256=digest(binary), fixture_sha256=digest(FIXTURE),
        scope='source-edge faceted hatch bead; no ideal ellipse fidelity, welded attachment, thickness or performance claim', executors={})
    meshes = {}
    try:
        for reference in ([True, False] if args.mode == 'both' else [args.mode == 'reference']):
            name = 'reference' if reference else 'gpu'
            result, poses = run(binary, out / name, reference, args.old_reader)
            report['executors'][name] = result
            meshes[name] = poses
        if args.mode == 'both':
            report['cpu_gpu_pairs'] = [assert_polymesh_f32_exact(a, b)
                                       for a, b in zip(meshes['reference'], meshes['gpu'])]
        report['status'] = 'passed'
    except BaseException as error:
        report.update(status='failed', error=repr(error))
        raise
    finally:
        write_json(out / 'report.json', report)
    print(out / 'report.json')


if __name__ == '__main__':
    main()
