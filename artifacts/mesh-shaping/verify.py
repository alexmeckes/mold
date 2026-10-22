#!/usr/bin/env python3
"""Audit the editable sci-fi grip, curved guard and open socket fixture through JSONL on reference and an actual GPU.

Uses only the standard library. --out must be a new directory; default use should
be a fresh ignored artifacts/local/ path. No retained evidence is overwritten.
"""
import argparse
from collections import defaultdict
import copy
from datetime import datetime, timezone
import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT / 'scripts'))
from check import Client, save  # noqa: E402

DEFAULT = dict(spacing_strength=.75, guard_angle=140, grip_fatten=.1, socket_radius=.4)
REGENERATED = dict(spacing_strength=1, guard_angle=150, grip_fatten=.12, socket_radius=.34)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def cycle(values):
    values = tuple(values)
    return min(values[i:] + values[:i] for i in range(len(values)))


def canonical(mesh):
    """Compare the complete attributed oriented graph while ignoring allocator IDs."""
    positions = {int(v): tuple(p) for v, p in mesh['vertices'].items()}
    assert len(set(positions.values())) == len(positions), 'ambiguous coincident fixture vertices'
    attrs = mesh['game_attributes']
    faces = []
    for face_id, face in mesh['faces'].items():
        assert not face.get('hole_starts'), 'fixture faces have no holes'
        ring = face['vertices']
        corners = []
        for i, vertex in enumerate(ring):
            uv1 = attrs.get('uv1', {}).get(face_id)
            colors = attrs.get('colors', {}).get(face_id)
            corners.append((positions[vertex], tuple(face['corner_uvs'][i]),
                            tuple(uv1[i]) if uv1 else (), tuple(colors[i]) if colors else ()))
        diagonal = face.get('quad_diagonal')
        pair = (0, 2) if diagonal == 'zero_two' else (1, 3)
        diagonal = tuple(sorted(positions[ring[i]] for i in pair)) if diagonal else ()
        faces.append((cycle(corners), face['material'], face.get('shading', 'flat'), diagonal))
    edges = [(tuple(sorted(positions[v] for v in edge['vertices'])), edge['seam'], edge['crease'])
             for edge in mesh['edges'].values()]
    return dict(vertices=sorted(positions.values()), faces=sorted(faces), edges=sorted(edges))


def sub(a, b):
    return [x-y for x, y in zip(a, b)]


def dot(a, b):
    return sum(x*y for x, y in zip(a, b))


def cross(a, b):
    return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]


def norm(a):
    return math.sqrt(dot(a, a))


def triangles(face):
    ring = face['vertices']
    if len(ring) == 3:
        return [ring]
    assert len(ring) == 4, 'audit supports final triangle/quad fixture only'
    return [[ring[0], ring[1], ring[2]], [ring[0], ring[2], ring[3]]]


def topology(mesh, counts, components):
    positions = {int(v): p for v, p in mesh['vertices'].items()}
    assert (len(positions), len(mesh['edges']), len(mesh['faces'])) == counts
    incidence, adjacent = defaultdict(list), defaultdict(set)
    volume = 0.
    for fid, face in mesh['faces'].items():
        assert not face.get('hole_starts')
        ring = face['vertices']
        for a, b in zip(ring, ring[1:] + ring[:1]):
            incidence[tuple(sorted((a, b)))].append((fid, a, b))
        for triangle in triangles(face):
            a, b, c = [positions[v] for v in triangle]
            volume += dot(a, cross(b, c))/6
    for owners in incidence.values():
        assert len(owners) == 2, 'fixture must be closed manifold'
        (a, u, v), (b, w, x) = owners
        assert (u, v) == (x, w), 'inconsistent winding'
        adjacent[a].add(b)
        adjacent[b].add(a)
    unseen = set(mesh['faces'])
    eulers = []
    while unseen:
        component = {unseen.pop()}
        pending = list(component)
        while pending:
            for other in adjacent[pending.pop()]:
                if other in unseen:
                    unseen.remove(other)
                    component.add(other)
                    pending.append(other)
        vertices = {v for f in component for v in mesh['faces'][f]['vertices']}
        edges = {e for e, owners in incidence.items() if owners[0][0] in component}
        eulers.append(len(vertices)-len(edges)+len(component))
    assert len(eulers) == components
    assert sorted(eulers) == ([2] if components == 1 else [0, 2]), eulers
    assert volume > 0
    return dict(vertices=counts[0], edges=counts[1], faces=counts[2], boundary_edges=0,
                components=components, component_euler_characteristics=sorted(eulers), signed_volume=volume)


def match_points(actual, expected, tolerance=3e-6):
    actual = list(actual)
    assert len(actual) == len(expected)
    worst = 0.
    for p in expected:
        i, error = min(enumerate(norm(sub(p, q)) for q in actual), key=lambda pair: pair[1])
        assert error < tolerance, (p, error)
        worst = max(worst, error)
        actual.pop(i)
    return worst


def audit_source(mesh, values):
    result = topology(mesh, (72, 210, 140), 1)
    strength = values['spacing_strength']
    heel = [-.9 + strength*(-2/3+.9), -.2+strength*(-1/3+.2)]
    sheet = [[-1, -3], [heel[0], -3], [heel[1], -3], [0, -3], [0, -2], [0, -1.6], [0, 0], [-1, 0]]
    for i in range(1, 15):
        angle = math.radians(values['guard_angle']*i/14)
        sheet += [[r*math.sin(angle), -.6-r*math.cos(angle)] for r in [1.4, 1.0]]
    expected = [[x, y, z] for x, y in sheet for z in [0, -.25]]
    result['source_position_max_error'] = match_points(mesh['vertices'].values(), expected)
    area = 3 + .5*(1.4**2-1**2)*14*math.sin(math.radians(values['guard_angle']/14))
    volume = .25*area
    assert abs(result['signed_volume']-volume) < 2e-6
    result.update(expected_signed_volume=volume, expected_sheet_area=area,
                  heel_samples=heel, spin_samples=14, spin_angle_degrees=values['guard_angle'],
                  spacing_and_attached_spin_independent_positions=True)
    return result


def normal_targets(source, distance):
    positions = {int(v): p for v, p in source['vertices'].items()}
    accumulated = defaultdict(lambda: [0., 0., 0.])
    for face in source['faces'].values():
        assert len(face['vertices']) == 3
        ring = face['vertices']
        p = [positions[v] for v in ring]
        n = cross(sub(p[1], p[0]), sub(p[2], p[0]))
        n = [v/norm(n) for v in n]
        for i, vertex in enumerate(ring):
            a, b = sub(p[(i+1)%3], p[i]), sub(p[(i+2)%3], p[i])
            angle = math.atan2(norm(cross(a, b)), dot(a, b))
            accumulated[vertex] = [old+angle*value for old, value in zip(accumulated[vertex], n)]
    result = []
    for vertex, p in positions.items():
        n = accumulated[vertex]
        length = norm(n)
        result.append([p[k]+distance*n[k]/length for k in range(3)])
    return result


def audit_final(mesh, source, values):
    result = topology(mesh, (136, 338, 204), 2)
    positions = {int(v): p for v, p in mesh['vertices'].items()}
    grip = {v for f in mesh['faces'].values() if f['material'] == 0 for v in f['vertices']}
    socket = set(positions)-grip
    assert len(grip) == 72 and len(socket) == 64
    result['normal_displacement_max_error'] = match_points([positions[v] for v in grip], normal_targets(source, values['grip_fatten']))
    radius, inset = values['socket_radius'], .12
    inner = radius-inset/math.cos(math.pi/16)
    outer_count = inner_count = 0
    for v in socket:
        x, y, z = positions[v]
        r = math.hypot(x+.5, y-.9)
        assert min(abs(z), abs(z+.3)) < 1e-6
        if abs(r-radius) < 2e-6:
            outer_count += 1
        else:
            assert abs(r-inner) < 2e-6, (r, inner)
            inner_count += 1
    assert outer_count == inner_count == 32
    socket_volume = 0.
    for face in mesh['faces'].values():
        if face['material'] == 1:
            for triangle in triangles(face):
                a, b, c = [positions[v] for v in triangle]
                socket_volume += dot(a, cross(b, c))/6
    expected_socket_volume = .3*8*math.sin(2*math.pi/16)*(radius**2-inner**2)
    assert abs(socket_volume-expected_socket_volume) < 1e-6
    attrs = mesh['game_attributes']
    assert len(attrs['uv1']) == len(attrs['colors']) == 204
    for fid, face in mesh['faces'].items():
        assert len(face['corner_uvs']) == len(attrs['uv1'][fid]) == len(attrs['colors'][fid]) == len(face['vertices'])
    result.update(expected_socket_outer_radius=radius, expected_socket_inner_radius=inner,
                  socket_volume=socket_volume, expected_socket_volume=expected_socket_volume,
                  socket_aperture_open=True, normal_distance=values['grip_fatten'],
                  uv1_and_colors_all_faces=True, assembly_gap='upper socket is deliberately separate from grip/guard')
    return result


def audit_glb(path):
    import struct
    data = path.read_bytes()
    magic, version, size = struct.unpack('<III', data[:12])
    assert magic == 0x46546c67 and version == 2 and size == len(data)
    length, kind = struct.unpack('<II', data[12:20])
    assert kind == 0x4e4f534a
    gltf = json.loads(data[20:20+length])
    primitives = [p for m in gltf['meshes'] for p in m['primitives']]
    for primitive in primitives:
        assert {'POSITION', 'NORMAL', 'TEXCOORD_0', 'TEXCOORD_1', 'COLOR_0'} <= set(primitive['attributes'])
    return dict(bytes=len(data), primitives=len(primitives), uv0_uv1_colors_normals=True)


def run_backend(binary, out, program, reference):
    out.mkdir()
    client = Client(binary, out, reference, response_timeout=180)
    report, snapshots = {}, {}
    try:
        caps = client.call(dict(command='capabilities'))
        assert (caps['backend'] == 'explicit-reference') if reference else (caps['backend'] != 'explicit-reference' and caps['adapter'])
        report.update(backend=caps['backend'], adapter=caps['adapter'])
        for name in ['shrink_fatten', 'circularize_loop', 'space_loop', 'spin_extrude']:
            assert name in caps['operations']
            client.call(dict(command='describe_operation', operation=name))
        def revision():
            return client.call(dict(command='inspect'))['revision']
        def mesh():
            return client.call(dict(command='get_mesh'))['mesh']
        def apply(request_id, commands, ok=True):
            return client.call(dict(command='apply', request_id=request_id, expected_revision=revision(), commands=commands), ok=ok)
        raw = copy.deepcopy(program)
        raw['steps'] = raw['steps'][:5]
        apply('raw', [dict(command='define_program', program=raw)])
        snapshots['source_default'] = mesh()
        report['source_default'] = audit_source(snapshots['source_default'], DEFAULT)
        client.call(dict(command='export_obj', path=str(out/'source.obj')))
        apply('raw-regenerate', [dict(command='set_parameters', values=REGENERATED)])
        snapshots['source_regenerated'] = mesh()
        report['source_regenerated'] = audit_source(snapshots['source_regenerated'], REGENERATED)
        before, base_revision = mesh(), revision()
        commands = [dict(command='replace_program', program=program)]
        prepared = client.call(dict(command='prepare', request_id='finish', expected_revision=base_revision, commands=commands))
        assert mesh() == before and revision() == base_revision, 'preview published early'
        client.call(dict(command='commit', token=prepared['token']))
        default = mesh()
        snapshots['default'] = default
        report['default'] = audit_final(default, snapshots['source_default'], DEFAULT)
        for name, count in [('heel_spacing.vertices.pins', 2), ('guard.edges.frontier', 1), ('grip_fatten.vertices.moved', 72), ('socket_round.vertices.moved', 16)]:
            assert len(client.call(dict(command='resolve', name=name))['references']) == count
        replay = client.call(dict(command='apply', request_id='finish', expected_revision=base_revision, commands=commands))
        assert replay['receipt']['replayed'] and mesh() == default
        checkpoint = out/'document.json'
        client.call(dict(command='save', path=str(checkpoint)))
        client.call(dict(command='view', path=str(out/'viewer.html')))
        client.call(dict(command='export_glb', path=str(out/'mesh.glb')))
        report['glb'] = audit_glb(out/'mesh.glb')
        apply('regenerate', [dict(command='set_parameters', values=REGENERATED)])
        changed = mesh()
        snapshots['regenerated'] = changed
        report['regenerated'] = audit_final(changed, snapshots['source_regenerated'], REGENERATED)
        assert canonical(changed) != canonical(default), 'regeneration did not alter geometry'
        for case, name, value in [('zero-distance', 'grip_fatten', 0), ('precision', 'grip_fatten', .001), ('zero-angle', 'guard_angle', 0), ('zero-strength', 'spacing_strength', 0), ('radius-bound', 'socket_radius', .1)]:
            before_revision = revision()
            failure = apply('invalid-'+case, [dict(command='set_parameters', values={name: value})], ok=False)
            if case == 'precision':
                assert failure['diagnostic']['step'] == 'grip_fatten'
                assert 'dimension-relative' in failure['diagnostic']['cause']['condition']
            assert mesh() == changed and revision() == before_revision, 'failed regeneration published'
        client.call(dict(command='undo', expected_revision=revision()))
        assert mesh() == default
        client.call(dict(command='redo', expected_revision=revision()))
        assert mesh() == changed
        client.call(dict(command='load', expected_revision=revision(), path=str(checkpoint)))
        assert mesh() == default
        apply('continue', [dict(command='set_parameters', values=REGENERATED)])
        continued = mesh()
        audit_final(continued, snapshots['source_regenerated'], REGENERATED)
        assert canonical(continued) == canonical(changed), 'native continuation changed attributed graph'
        for name, snapshot in snapshots.items():
            save(out/(name+'-mesh.json'), snapshot)
        assert client.call(dict(command='intersections'))['intersections'] == []
        report.update(private_preview=True, exact_replay=True, parameter_failure_atomic=True,
                      undo_redo=True, native_continue_attributed_graph_equal=True)
    finally:
        client.close()
    return report, snapshots


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--out', type=Path, required=True, help='new directory only; use artifacts/local/ for scratch')
    args = parser.parse_args()
    binary, out = args.binary.resolve(), args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    program_path = FIXTURE/'program.json'
    program = json.loads(program_path.read_text())
    report = dict(status='running', optimization='paused', purpose='bounded editable cosmetic sci-fi grip integration; no functional mechanisms or performance inference',
                  timestamp_utc=datetime.now(timezone.utc).isoformat(),
                  inputs=dict(binary=str(binary), binary_sha256=digest(binary), program_sha256=digest(program_path),
                              driver_sha256=digest(Path(__file__)), runner_sha256=digest(ROOT/'scripts/check.py'), git_head=subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip()))
    save(out/'report.json', report)
    try:
        save(out/'program.json', program)
        snapshots = {}
        for reference in [True, False]:
            name = 'reference' if reference else 'gpu'
            print(name, flush=True)
            report[name], snapshots[name] = run_backend(binary, out/name, program, reference)
            save(out/'report.json', report)
        assert snapshots['reference'] == snapshots['gpu'], 'actual GPU/reference full mesh mismatch'
        report['binary_sha256_after'] = digest(binary)
        assert report['binary_sha256_after'] == report['inputs']['binary_sha256'], 'kernel binary changed during verification'
        assert digest(program_path) == report['inputs']['program_sha256'], 'program changed during verification'
        assert digest(Path(__file__)) == report['inputs']['driver_sha256'], 'driver changed during verification'
        report.update(status='pass', gpu_reference_full_mesh_equal=True, all_four_shaping_operations=True,
                      independent_sample_positions_volume_normal_displacement_manifold_and_open_socket=True)
    except BaseException as error:
        report.update(status='fail', error=str(error) or type(error).__name__)
        raise
    finally:
        save(out/'report.json', report)
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
