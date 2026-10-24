#!/usr/bin/env python3
"""Verify editable blended detail → authored-direction shell → bend → subdivision.

Uses only a fresh output directory and the supplied, already-built CLI. Reference
and actual GPU execution are explicit; neither failures nor adapter absence fall
back to another executor. No performance or analytic-continuity claim is made.
"""
import argparse
import copy
from concurrent.futures import ThreadPoolExecutor
import ctypes
import hashlib
import json
from pathlib import Path

from check import ROOT, Client, fresh_output, save
from verify_connected_bevels import canonical_mesh, refs
from verify_curved_modeling import connectivity
from verify_quad_bevel_routes import inspect_mesh, inspect_subdivision
from verify_quad_profile_graph import prefix
from verify_quad_profile_network import bend_geometry, connected_floor


def load_program(path):
    requests = [json.loads(line) for line in path.read_text().splitlines() if line.strip()]
    return next(r['commands'][0]['program'] for r in requests if r.get('command') == 'apply')


def detail_checks(client, source, mesh, program):
    params = next(s for s in program['steps'] if s['name'] == 'detail')['action']['operation']['params']
    depth = program['parameters']['depth']['value']
    floor = refs(client, 'detail.floor')
    report = connected_floor(mesh, floor)
    junctions, turns = (refs(client, f'detail.vertices.{role}') for role in ('junctions', 'turns'))
    assert len(junctions) == 1 and len(turns) == 1
    controls = refs(client, 'detail.vertices.end_grid_controls')
    assert len(controls) == 12
    assert all(sum(int(v) in edge['vertices'] for edge in mesh['edges'].values()) == 4 for v in controls)
    assert len(refs(client, 'detail.end_blend_core')) == 30
    empty_rows = client.call(dict(command='resolve', name='detail.end_blend_rows'), ok=False)
    assert 'selection is empty' in empty_rows['diagnostic']['condition']
    assert mesh['vertices'][junctions[0]] == [0., 0., depth]
    assert mesh['vertices'][turns[0]] == [1., 0., depth]
    # Leaf coordinate systems are authored by the four-edge tree, independently
    # of generated IDs or the planner's depth evaluator.
    leaves = [([-1., 0.], [-1., 0.]), ([0., 1.], [0., 1.]), ([1., 1.], [0., 1.])]
    maximum = 0.
    taper_vertices = set()
    for face in floor:
        for vertex in mesh['faces'][face]['vertices']:
            x, y, z = mesh['vertices'][str(vertex)]
            expected = depth
            for root, outward in leaves:
                relative = [x-root[0], y-root[1]]
                along = sum(a*b for a, b in zip(relative, outward))
                across = abs(relative[0]*outward[1]-relative[1]*outward[0])
                if 0. < along <= .625+1e-8 and across <= .375+1e-8:
                    fade = max(0., min(1., 1.-along/.25))
                    expected = depth*fade*fade*(3.-2.*fade)
                    taper_vertices.add(str(vertex))
            maximum = max(maximum, abs(z-expected))
    assert maximum < 2e-7 and taper_vertices
    walls = refs(client, 'detail.vertices.profile_1')
    body_knots = [mesh['vertices'][v] for v in walls if
                  (abs(abs(mesh['vertices'][v][1])-.28125) < 1e-7
                   and -.75 <= mesh['vertices'][v][0] <= .75)
                  or (abs(mesh['vertices'][v][0]-1.28125) < 1e-7
                      and .01 <= mesh['vertices'][v][1] <= .99)]
    assert body_knots and all(abs(p[2]-.75*depth) < 1e-7 for p in body_knots)
    retained = 0
    for key, face in source['faces'].items():
        positions = [source['vertices'][str(v)] for v in face['vertices']]
        selected = all(-2.25 <= p[0] <= 2.25 and -2.25 <= p[1] <= 2.25 for p in positions)
        if not selected:
            assert mesh['faces'][key] == face
            for vertex in face['vertices']:
                assert mesh['vertices'][str(vertex)] == source['vertices'][str(vertex)]
            for channel in ('uv1', 'colors'):
                assert mesh['game_attributes'][channel][key] == source['game_attributes'][channel][key]
            retained += 1
    assert retained == 44
    assert all(face['material'] == 3 for face in mesh['faces'].values())
    assert set(mesh['game_attributes']['uv1']) == set(mesh['faces'])
    assert set(mesh['game_attributes']['colors']) == set(mesh['faces'])
    report.update(authored_tree_edges=4, shared_junctions=1, shared_turns=1,
                  independent_hermite_max_error=maximum, physical_wall_samples=body_knots,
                  exact_retained_outside_faces=retained, regular_interior_end_controls=12, wall_profile=params['wall_profile'])
    return report


def directional_shell_checks(source, shell, boundary_edges, thickness):
    assert len(shell['vertices']) == 2*len(source['vertices'])
    assert len(shell['faces']) == 2*len(source['faces'])+boundary_edges
    represented = lambda value: ctypes.c_float(value).value
    expected = sorted(tuple([p[0], p[1], represented(p[2]+sign*thickness/2)])
                      for p in source['vertices'].values() for sign in (-1., 1.))
    actual = sorted(tuple(p) for p in shell['vertices'].values())
    assert actual == expected
    # Vertical translation of a graph over the fixed 5×5 source footprint has
    # volume exactly footprint area times paired directional separation.
    volume = 0.
    for face in shell['faces'].values():
        points = [shell['vertices'][str(v)] for v in face['vertices']]
        triangles = [(0, 1, 3), (1, 2, 3)] if face.get('quad_diagonal') == 'one_three' else [(0, 1, 2), (0, 2, 3)]
        for tri in triangles:
            a, b, c = [points[i] for i in tri]
            cross = [b[1]*c[2]-b[2]*c[1], b[2]*c[0]-b[0]*c[2], b[0]*c[1]-b[1]*c[0]]
            volume += sum(x*y for x, y in zip(a, cross))/6
    expected_volume = 25.*thickness
    assert abs(volume-expected_volume) < 2e-6
    return dict(paired_vertices=len(source['vertices']), authored_direction=[0, 0, 1],
                paired_directional_separation=thickness, exact_represented_skin_translations=True,
                expected_volume=expected_volume, independently_measured_volume=volume,
                thickness_semantics='paired separation along authored direction; not local normal thickness')


def recovery(client, folder, program, baseline):
    path = folder/'editable.native.json'
    client.call(dict(command='save', path=str(path)))
    request = dict(command='apply', request_id='regenerate', expected_revision=1,
                   commands=[dict(command='set_parameters', values={'depth':.1875})])
    preview = client.call(dict(request, command='prepare'))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='discard', token=preview['token']))
    client.call(request)
    assert client.call(request)['receipt']['replayed']
    changed = client.call(dict(command='get_mesh'))['mesh']
    assert connectivity(changed) == connectivity(baseline)
    assert sorted(changed['vertices'].values()) != sorted(baseline['vertices'].values())
    failed = client.call(dict(command='apply', request_id='reject', expected_revision=2,
        commands=[dict(command='set_parameters', values={'depth':.5})]), ok=False)
    assert failed['revision'] == 2 and client.call(dict(command='get_mesh'))['mesh'] == changed
    client.call(dict(command='undo', expected_revision=2))
    assert client.call(dict(command='get_mesh'))['mesh'] == baseline
    client.call(dict(command='redo', expected_revision=3))
    assert client.call(dict(command='get_mesh'))['mesh'] == changed
    client.call(dict(command='load', expected_revision=4, path=str(path)))
    client.call(request)
    assert canonical_mesh(client.call(dict(command='get_mesh'))['mesh']) == canonical_mesh(changed)
    return dict(private_preview_discard=True, regeneration=True, replay=True, rejection_atomic=True,
                undo_redo=True, native_continuation=True, checkpoint='baseline editable program'), changed


def run(binary, output, reference, program):
    output.mkdir()
    meshes, exports, reports = {}, {}, {}
    for stage, last in [('source', 'colors'), ('detail', 'detail'), ('shell', 'shell'),
                        ('upright', 'upright'), ('bend', 'bend'), ('subdivision', 'smooth')]:
        folder = output/stage
        folder.mkdir()
        client = Client(binary, folder, reference, response_timeout=600)
        try:
            capabilities = client.call(dict(command='capabilities'))
            assert (capabilities['backend'] == 'explicit-reference') == reference
            if not reference:
                assert capabilities['adapter']
            for operation in ('quad_profile_network_blended', 'directional_quad_shell'):
                client.call(dict(command='describe_operation', operation=operation))
            control = prefix(program, last)
            request = dict(command='apply', request_id='build', expected_revision=0,
                           commands=[dict(command='define_program', program=control)])
            preview = client.call(dict(request, command='prepare'))
            assert not client.call(dict(command='get_mesh'))['mesh']['faces']
            client.call(dict(command='commit', token=preview['token']))
            assert client.call(request)['receipt']['replayed']
            mesh = client.call(dict(command='get_mesh'))['mesh']
            meshes[stage] = mesh
            reports[stage] = inspect_mesh(mesh, stage not in ('source', 'detail'))
            expected_counts = dict(source=(169, 312, 144), detail=(444, 862, 419),
                                   shell=(888, 1772, 886), upright=(888, 1772, 886),
                                   bend=(888, 1772, 886), subdivision=(3546, 7088, 3544))
            assert tuple(len(mesh[k]) for k in ('vertices', 'edges', 'faces')) == expected_counts[stage]
            reports[stage]['independently_expected_counts'] = expected_counts[stage]
            if stage == 'source':
                assert len(mesh['faces']) == 144 and reports[stage]['boundary_edges'] == 48
                assert max(p[0] for p in mesh['vertices'].values()) == 2.5
                assert min(p[0] for p in mesh['vertices'].values()) == -2.5
            elif stage == 'detail':
                reports[stage]['profile'] = detail_checks(client, meshes['source'], mesh, program)
            elif stage == 'shell':
                reports[stage]['directional_shell'] = directional_shell_checks(
                    meshes['detail'], mesh, reports['detail']['boundary_edges'],
                    program['parameters']['thickness']['value'])
            elif stage == 'bend':
                assert connectivity(mesh) == connectivity(meshes['shell'])
                controls = copy.deepcopy(program)
                next(s for s in controls['steps'] if s['name'] == 'bend')['name'] = 'curvature'
                reports[stage]['independent_bend'] = bend_geometry(meshes['shell'], mesh, controls)
            elif stage == 'subdivision':
                inspect_subdivision(meshes['bend'], mesh)
            save(folder/'mesh.json', mesh)
            client.call(dict(command='view', path=str(folder/'viewer.html')))
            client.call(dict(command='export_glb', path=str(folder/'model.glb')))
            exports[stage] = (folder/'model.glb').read_bytes()
            if stage in ('shell', 'subdivision'):
                reports[stage]['recovery'], changed = recovery(client, folder, control, mesh)
                meshes[stage+'_regenerated'] = changed
                save(folder/'regenerated.mesh.json', changed)
            print(f'{output.name}: {stage} verified', flush=True)
        finally:
            client.close()
    report = dict(backend=capabilities['backend'], adapter=capabilities['adapter'], stages=reports,
                  construction_order='blended branching/turning surface, directional shell, rigid orientation, bend, finite subdivision',
                  limitations='bounded planar tree and sampled sections; directional separation is not local normal thickness; no analytic continuity or performance claim')
    save(output/'report.json', report)
    return meshes, exports, report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode', choices=['reference', 'gpu', 'both'], default='both')
    args = parser.parse_args()
    output = fresh_output(args.out)
    driver_path = Path(__file__).resolve()
    driver_digest = hashlib.sha256(driver_path.read_bytes()).hexdigest()
    binary = args.binary.resolve()
    digest = hashlib.sha256(binary.read_bytes()).hexdigest()
    path = ROOT/'docs/examples/modeling-composition.jsonl'
    original = path.read_text()
    (output/'program.jsonl').write_text(original)
    program = load_program(path)
    modes = ['reference', 'gpu'] if args.mode == 'both' else [args.mode]
    with ThreadPoolExecutor(max_workers=len(modes)) as pool:
        pending = {mode:pool.submit(run, binary, output/mode, mode == 'reference', program) for mode in modes}
        results = {mode:future.result() for mode, future in pending.items()}
    if args.mode == 'both':
        assert results['reference'][0] == results['gpu'][0]
        assert results['reference'][1] == results['gpu'][1]
    assert hashlib.sha256(binary.read_bytes()).hexdigest() == digest
    assert path.read_text() == original
    assert hashlib.sha256(driver_path.read_bytes()).hexdigest() == driver_digest
    save(output/'summary.json', dict(status='passed', binary_sha256=digest, driver_sha256=driver_digest,
        program_sha256=hashlib.sha256(original.encode()).hexdigest(),
        mesh_snapshots_per_executor=len(next(iter(results.values()))[0]),
        glb_snapshots_per_executor=len(next(iter(results.values()))[1]),
        exact_stage_mesh_and_glb_equality=args.mode == 'both', reports={k:v[2] for k, v in results.items()}))
    print(json.dumps(dict(status='passed', output=str(output))))


if __name__ == '__main__':
    main()
