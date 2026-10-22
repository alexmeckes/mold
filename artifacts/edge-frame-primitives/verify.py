#!/usr/bin/env python3
"""Verify the editable vent housing on explicit reference and actual GPU.

Standard library only. Every --out must be a fresh directory; use artifacts/local
for scratch. Retained evidence is never overwritten. No performance claims.
"""
import argparse
from collections import defaultdict
import copy
from datetime import datetime, timezone
import hashlib
import itertools
import json
import math
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT / 'scripts'))
from check import Client, save  # noqa: E402

DEFAULT = dict(corner_width=.125, trim_offset=.25, grille_width=.125, indicator_radius=.375)
REGENERATED = dict(corner_width=.1875, trim_offset=.3125, grille_width=.1875, indicator_radius=.3125)
OPERATIONS = ['offset_edge_loop', 'wireframe', 'rounded_bevel_vertices', 'spherize']


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def sub(a, b):
    return [x-y for x, y in zip(a, b)]


def dot(a, b):
    return sum(x*y for x, y in zip(a, b))


def cross(a, b):
    return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]


def norm(a):
    return math.sqrt(dot(a, a))


def rings(face):
    starts = [0] + face.get('hole_starts', []) + [len(face['vertices'])]
    return [face['vertices'][a:b] for a, b in zip(starts, starts[1:])]


def oriented_fans(face):
    # The boundary integral is valid for planar concave polygons and oriented
    # hole loops; it does not reuse the kernel's ear clipping or stored triangles.
    for ring in rings(face):
        for i in range(1, len(ring)-1):
            yield [ring[0], ring[i], ring[i+1]]


def cycle(values):
    values = tuple(values)
    return min(values[i:]+values[:i] for i in range(len(values)))


def canonical(mesh):
    """Full attributed oriented graph, allocator IDs ignored for native replay."""
    positions = {int(v): tuple(p) for v, p in mesh['vertices'].items()}
    assert len(set(positions.values())) == len(positions)
    attrs, faces = mesh['game_attributes'], []
    for fid, face in mesh['faces'].items():
        corners = []
        for i, vertex in enumerate(face['vertices']):
            uv1, colors = attrs.get('uv1', {}).get(fid), attrs.get('colors', {}).get(fid)
            corners.append((positions[vertex], tuple(face['corner_uvs'][i]),
                            tuple(uv1[i]) if uv1 else (), tuple(colors[i]) if colors else ()))
        ranges = [0]+face.get('hole_starts', [])+[len(corners)]
        boundaries = [cycle(corners[a:b]) for a, b in zip(ranges, ranges[1:])]
        diagonal = face.get('quad_diagonal')
        pair = (0, 2) if diagonal == 'zero_two' else (1, 3)
        diagonal = tuple(sorted(positions[face['vertices'][i]] for i in pair)) if diagonal else ()
        faces.append((tuple(boundaries), face['material'], face.get('shading', 'flat'), diagonal))
    edges = [(tuple(sorted(positions[v] for v in edge['vertices'])), edge['seam'], edge['crease'])
             for edge in mesh['edges'].values()]
    return dict(vertices=sorted(positions.values()), faces=sorted(faces), edges=sorted(edges))


def topology(mesh):
    positions = {int(v): p for v, p in mesh['vertices'].items()}
    incidence, adjacent = defaultdict(list), defaultdict(set)
    volume = defaultdict(float)
    for fid, face in mesh['faces'].items():
        for ring in rings(face):
            for a, b in zip(ring, ring[1:]+ring[:1]):
                incidence[tuple(sorted((a, b)))].append((fid, a, b))
        for triangle in oriented_fans(face):
            a, b, c = [positions[v] for v in triangle]
            volume[face['material']] += dot(a, cross(b, c))/6
    for owners in incidence.values():
        assert len(owners) == 2, ('not closed manifold', owners)
        (a, u, v), (b, w, x) = owners
        assert (u, v) == (x, w), 'inconsistent oriented boundary incidence'
        adjacent[a].add(b)
        adjacent[b].add(a)
    unseen, components = set(mesh['faces']), []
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
        # A polygon with h holes contributes 1-h cells to Euler characteristic.
        face_euler = sum(1-len(mesh['faces'][f].get('hole_starts', [])) for f in component)
        materials = {mesh['faces'][f]['material'] for f in component}
        assert len(materials) == 1
        material = materials.pop()
        components.append(dict(material=material, vertices=len(vertices), edges=len(edges),
                               faces=len(component), euler=len(vertices)-len(edges)+face_euler))
    components.sort(key=lambda c: c['material'])
    assert len(components) == 4
    assert [c['material'] for c in components] == [0, 1, 2, 3]
    assert [c['euler'] for c in components] == [0, 0, -46, 2]
    assert all(v > 0 for v in volume.values())
    return dict(vertices=len(positions), edges=len(incidence), faces=len(mesh['faces']),
                components=components, boundary_edges=0, signed_volume_by_material=dict(volume))


def match_points(actual, expected, tolerance=3e-6):
    actual = list(actual)
    assert len(actual) == len(expected), (len(actual), len(expected))
    worst = 0.
    for p in expected:
        i, error = min(enumerate(norm(sub(p, q)) for q in actual), key=lambda pair: pair[1])
        assert error < tolerance, (p, error)
        worst = max(worst, error)
        actual.pop(i)
    return worst


def material_vertices(mesh, material):
    positions = {int(v): p for v, p in mesh['vertices'].items()}
    vertices = {v for f in mesh['faces'].values() if f['material'] == material for v in f['vertices']}
    return {v: positions[v] for v in vertices}


def corner_samples(width):
    result = []
    for corner in itertools.product([-2, 2], [-1.5, 1.5], [-.5, .5]):
        direction = [-math.copysign(1, v) for v in corner]
        for a in range(5):
            for b in range(5-a):
                c = 4-a-b
                result.append([corner[k]+direction[k]*width*([a, b, c][k]/4)**2 for k in range(3)])
    return result


def audit(mesh, raw, values, shaped=True):
    result = topology(mesh)
    volumes = result['signed_volume_by_material']
    housing = material_vertices(mesh, 0)
    rounded = [p for p in housing.values() if all(abs(p[k]) > [1.5, 1, 0][k] for k in range(3))]
    result['corner_sample_max_error'] = match_points(rounded, corner_samples(values['corner_width']))
    # Independent boundary-integral coefficient for the n=4 quadratic barycentric
    # corner lattice. Derived once with exact dyadic determinants, not mesh output.
    expected_housing = 4*3*1 - 3*2*1 - 8*(17/1024)*values['corner_width']**3
    assert abs(volumes[0]-expected_housing) < 3e-6, (volumes[0], expected_housing)
    # BSP can split cap faces and aperture walls. Audit the physical rectangular
    # void and wall integrals independently of that polygon decomposition.
    positions = {int(v): p for v, p in mesh['vertices'].items()}
    housing_faces = [f for f in mesh['faces'].values() if f['material'] == 0]
    def inside_xy(point, ring):
        inside = False
        for a, b in zip(ring, ring[1:]+ring[:1]):
            a, b = positions[a], positions[b]
            if (a[1] > point[1]) != (b[1] > point[1]):
                x = a[0]+(point[1]-a[1])*(b[0]-a[0])/(b[1]-a[1])
                if point[0] < x:
                    inside = not inside
        return inside
    samples = [[x, y] for x in [-1.49, -.7, 0, .7, 1.49] for y in [-.99, -.4, 0, .4, .99]]
    for face in housing_faces:
        pts = [positions[v] for v in face['vertices']]
        if all(abs(abs(p[2])-.5) < 1e-7 for p in pts) and max(p[2] for p in pts)-min(p[2] for p in pts) < 1e-7:
            boundaries = rings(face)
            for point in samples:
                assert not (inside_xy(point,boundaries[0]) and not any(inside_xy(point,r) for r in boundaries[1:])), ('blocked aperture',point)
    wall_areas = []
    for axis, value, expected in [(0,-1.5,2),(0,1.5,2),(1,-1,3),(1,1,3)]:
        area = 0.
        for face in housing_faces:
            if all(abs(positions[v][axis]-value) < 1e-7 for v in face['vertices']):
                for triangle in oriented_fans(face):
                    a,b,c = [positions[v] for v in triangle]
                    area += norm(cross(sub(b,a),sub(c,a)))/2
        assert abs(area-expected) < 2e-6, (axis,value,area,expected)
        wall_areas.append(area)
    result['aperture_wall_areas'] = wall_areas
    d = values['trim_offset']
    trim_expected = [[sx*x, sy*y, z] for x, y in [(1.5, 1), (1.5+d, 1+d)]
                     for sx in [-1, 1] for sy in [-1, 1] for z in [.625, .75]]
    result['trim_position_max_error'] = match_points(material_vertices(mesh, 1).values(), trim_expected)
    expected_trim = ((3+2*d)*(2+2*d)-6)*.125
    assert abs(volumes[1]-expected_trim) < 1e-6
    # Aperture dimensions include full boundary width and half internal width.
    w, nx, ny, sx, sy = values['grille_width'], 6, 4, 2.75, 1.75
    expected_grille = (sx*sy-(sx-(nx+1)*w)*(sy-(ny+1)*w))*.125
    assert abs(volumes[2]-expected_grille) < 2e-6, (volumes[2], expected_grille)
    grille_expected = []
    for i in range(nx+1):
        for j in range(ny+1):
            grille_expected += [[-sx/2+i*sx/nx, -sy/2+j*sy/ny, z] for z in [.3125, .4375]]
    for i in range(nx):
        for j in range(ny):
            xl = -sx/2+i*sx/nx+(w if i == 0 else w/2)
            xh = -sx/2+(i+1)*sx/nx-(w if i == nx-1 else w/2)
            yl = -sy/2+j*sy/ny+(w if j == 0 else w/2)
            yh = -sy/2+(j+1)*sy/ny-(w if j == ny-1 else w/2)
            grille_expected += [[x, y, z] for x in [xl, xh] for y in [yl, yh] for z in [.3125, .4375]]
    result['grille_position_max_error'] = match_points(material_vertices(mesh, 2).values(), grille_expected)
    center = [1.75, 0, 1.125]
    source = material_vertices(raw, 3)
    radii = [.25, values['indicator_radius'], .25]
    targets = {}
    for v, p in source.items():
        d = sub(p, center)
        length = norm([d[k]/radii[k] for k in range(3)])
        targets[v] = [center[k]+d[k]/length for k in range(3)] if shaped else p
    result['indicator_radial_max_error'] = match_points(material_vertices(mesh, 3).values(), targets.values())
    expected_indicator = 0.
    for face in raw['faces'].values():
        if face['material'] == 3:
            for t in oriented_fans(face):
                a, b, c = [sub(targets[v], center) for v in t]
                expected_indicator += dot(a, cross(b, c))/6
    assert abs(volumes[3]-expected_indicator) < 1e-6
    if shaped:
        for p in material_vertices(mesh, 3).values():
            assert abs(sum(((p[k]-center[k])/radii[k])**2 for k in range(3))-1) < 2e-6
        attrs = mesh['game_attributes']
        assert len(attrs['uv1']) == len(attrs['colors']) == len(mesh['faces'])
        for fid, face in mesh['faces'].items():
            assert len(face['corner_uvs']) == len(attrs['uv1'][fid]) == len(attrs['colors'][fid]) == len(face['vertices'])
    result.update(expected_housing_volume=expected_housing, expected_trim_volume=expected_trim,
                  expected_grille_volume=expected_grille, expected_indicator_volume=expected_indicator,
                  rectangular_through_aperture=[3, 2], grille_apertures=24,
                  indicator_radii=radii if shaped else [.125]*3,
                  independently_verified_positions_volume_winding=True,
                  assembly_clearance='housing to trim .125; trim to indicator >=.125; grille to aperture sides .125')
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
    client = Client(binary, out, reference, response_timeout=240)
    report, snapshots = {}, {}
    try:
        caps = client.call(dict(command='capabilities'))
        assert caps['backend'] == 'explicit-reference' if reference else caps['backend'] != 'explicit-reference' and caps['adapter']
        report.update(backend=caps['backend'], adapter=caps['adapter'])
        for name in OPERATIONS:
            assert name in caps['operations']
            client.call(dict(command='describe_operation', operation=name))
        def revision():
            return client.call(dict(command='inspect'))['revision']
        def mesh():
            return client.call(dict(command='get_mesh'))['mesh']
        def apply(request_id, commands, ok=True):
            return client.call(dict(command='apply', request_id=request_id, expected_revision=revision(), commands=commands), ok=ok)
        raw = copy.deepcopy(program)
        raw['steps'] = raw['steps'][:next(i for i, s in enumerate(raw['steps']) if s['name'] == 'indicator')]
        apply('raw', [dict(command='define_program', program=raw)])
        snapshots['source_default'] = mesh()
        report['source_default'] = audit(snapshots['source_default'], snapshots['source_default'], DEFAULT, shaped=False)
        client.call(dict(command='export_obj', path=str(out/'source.obj')))
        apply('raw-regenerate', [dict(command='set_parameters', values=REGENERATED)])
        snapshots['source_regenerated'] = mesh()
        report['source_regenerated'] = audit(snapshots['source_regenerated'], snapshots['source_regenerated'], REGENERATED, shaped=False)
        before, base_revision = mesh(), revision()
        commands = [dict(command='replace_program', program=program)]
        prepared = client.call(dict(command='prepare', request_id='finish', expected_revision=base_revision, commands=commands))
        assert mesh() == before and revision() == base_revision
        client.call(dict(command='commit', token=prepared['token']))
        default = mesh()
        snapshots['default'] = default
        report['default'] = audit(default, snapshots['source_default'], DEFAULT)
        for name, count in [('trim_offset.edges.frontier', 4), ('grille.front', 96), ('indicator.vertices.moved', 42)]:
            assert len(client.call(dict(command='resolve', name=name))['references']) == count
        replay = client.call(dict(command='apply', request_id='finish', expected_revision=base_revision, commands=commands))
        assert replay['receipt']['replayed'] and mesh() == default
        checkpoint = out/'document.json'
        client.call(dict(command='save', path=str(checkpoint)))
        client.call(dict(command='view', path=str(out/'viewer.html')))
        failure = client.call(dict(command='export_obj', path=str(out/'unsupported.obj')), ok=False)
        assert 'UV1/colors' in failure['error']
        report['obj_rejects_attribute_loss'] = True
        client.call(dict(command='export_glb', path=str(out/'mesh.glb')))
        report['glb'] = audit_glb(out/'mesh.glb')
        apply('regenerate', [dict(command='set_parameters', values=REGENERATED)])
        changed = mesh()
        snapshots['regenerated'] = changed
        report['regenerated'] = audit(changed, snapshots['source_regenerated'], REGENERATED)
        assert canonical(changed) != canonical(default)
        for name in DEFAULT:
            before_revision = revision()
            apply('invalid-'+name, [dict(command='set_parameters', values={name: 0})], ok=False)
            assert mesh() == changed and revision() == before_revision
        client.call(dict(command='undo', expected_revision=revision()))
        assert mesh() == default
        client.call(dict(command='redo', expected_revision=revision()))
        assert mesh() == changed
        client.call(dict(command='load', expected_revision=revision(), path=str(checkpoint)))
        assert mesh() == default
        apply('continue', [dict(command='set_parameters', values=REGENERATED)])
        continued = mesh()
        audit(continued, snapshots['source_regenerated'], REGENERATED)
        assert canonical(continued) == canonical(changed)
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
    parser.add_argument('--out', type=Path, required=True, help='new directory only; artifacts/local for scratch')
    parser.add_argument('--reference-only', action='store_true', help='debug without claiming GPU coverage')
    args = parser.parse_args()
    binary, out = args.binary.resolve(), args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    program_path = FIXTURE/'program.json'
    program = json.loads(program_path.read_text())
    report = dict(status='running', optimization='paused', purpose='editable four-part vent housing; no performance inference',
                  timestamp_utc=datetime.now(timezone.utc).isoformat(),
                  inputs=dict(binary=str(binary), binary_sha256=digest(binary), program_sha256=digest(program_path),
                              driver_sha256=digest(Path(__file__)), runner_sha256=digest(ROOT/'scripts/check.py'),
                              git_head=subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip()))
    save(out/'report.json', report)
    try:
        save(out/'program.json', program)
        snapshots = {}
        for reference in ([True] if args.reference_only else [True, False]):
            name = 'reference' if reference else 'gpu'
            print(name, flush=True)
            report[name], snapshots[name] = run_backend(binary, out/name, program, reference)
            save(out/'report.json', report)
        if not args.reference_only:
            assert snapshots['reference'] == snapshots['gpu'], 'actual GPU/reference full mesh mismatch'
        report['binary_sha256_after'] = digest(binary)
        assert report['binary_sha256_after'] == report['inputs']['binary_sha256'], 'binary changed during verification'
        assert digest(program_path) == report['inputs']['program_sha256'], 'program changed during verification'
        assert digest(Path(__file__)) == report['inputs']['driver_sha256'], 'driver changed during verification'
        report.update(status='pass', gpu_reference_full_mesh_equal=not args.reference_only,
                      all_four_modeling_operations=True, independent_geometry_and_aperture_checks=True)
    except BaseException as error:
        report.update(status='fail', error=str(error) or type(error).__name__)
        raise
    finally:
        save(out/'report.json', report)
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
