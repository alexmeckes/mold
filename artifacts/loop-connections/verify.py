#!/usr/bin/env python3
"""Independent editable intake checks on explicit reference and actual GPU.

Every output directory must be new. Use artifacts/local for experiments. This
fixture measures bounded geometry and transactions; optimization is paused.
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

DEFAULT = dict(support_distance=.25, bend=.5, bulge=1, grille_width=.25)
REGENERATED = dict(support_distance=.375, bend=.75, bulge=1.125, grille_width=.3125)
OPERATIONS = ['offset_internal_edge_loop', 'resample_boundary', 'curved_bridge', 'surface_wireframe']
COLORS = {0: [.15, .22, .28, 1], 1: [.08, .6, .7, 1]}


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


def close(a, b, tolerance=3e-6):
    assert norm(sub(a, b)) < tolerance, (a, b)


def match_points(actual, expected, tolerance=3e-6):
    actual = list(actual)
    assert len(actual) == len(expected), (len(actual), len(expected))
    worst = 0.
    for p in expected:
        i, error = min(enumerate(norm(sub(p, q)) for q in actual), key=lambda item: item[1])
        assert error < tolerance, (p, error)
        worst = max(worst, error)
        actual.pop(i)
    return worst


def positions(mesh):
    return {int(v): p for v, p in mesh['vertices'].items()}


def face_points(mesh, face):
    return [mesh['vertices'][str(v)] for v in face['vertices']]


def cycle(values):
    values = tuple(values)
    return min(values[i:]+values[:i] for i in range(len(values)))


def canonical(mesh):
    """Complete oriented attributed graph with allocator IDs removed."""
    points, attrs, faces = positions(mesh), mesh.get('game_attributes', {}), []
    assert len({tuple(p) for p in points.values()}) == len(points)
    for fid, f in mesh['faces'].items():
        uv1, colors = attrs.get('uv1', {}).get(fid), attrs.get('colors', {}).get(fid)
        corners = [(tuple(points[v]), tuple(f['corner_uvs'][i]),
                    tuple(uv1[i]) if uv1 else (), tuple(colors[i]) if colors else ())
                   for i, v in enumerate(f['vertices'])]
        diagonal = f.get('quad_diagonal')
        pair = (0, 2) if diagonal == 'zero_two' else (1, 3)
        diagonal = tuple(sorted(tuple(points[f['vertices'][i]]) for i in pair)) if diagonal else ()
        faces.append((cycle(corners), f['material'], f.get('shading', 'flat'), diagonal))
    edges = [(tuple(sorted(tuple(points[v]) for v in e['vertices'])), e['seam'], e['crease'])
             for e in mesh['edges'].values()]
    return dict(vertices=sorted(tuple(p) for p in points.values()), faces=sorted(faces), edges=sorted(edges))


def topology(mesh):
    incidence, adjacent = defaultdict(list), defaultdict(set)
    for fid, f in mesh['faces'].items():
        assert not f.get('hole_starts')
        ring = f['vertices']
        for a, b in zip(ring, ring[1:]+ring[:1]):
            incidence[tuple(sorted((a, b)))].append((fid, a, b))
    for owners in incidence.values():
        assert 1 <= len(owners) <= 2, owners
        if len(owners) == 2:
            (a, u, v), (b, w, x) = owners
            assert (u, v) == (x, w), owners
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
        verts = {v for fid in component for v in mesh['faces'][fid]['vertices']}
        edges = {e for e, owners in incidence.items() if owners[0][0] in component}
        boundary = {e for e in edges if len(incidence[e]) == 1}
        boundary_graph = defaultdict(set)
        for a, b in boundary:
            boundary_graph[a].add(b)
            boundary_graph[b].add(a)
        assert all(len(neighbors) == 2 for neighbors in boundary_graph.values())
        boundary_unseen, rings = set(boundary_graph), []
        while boundary_unseen:
            seed = boundary_unseen.pop()
            seen, pending = {seed}, [seed]
            while pending:
                for v in boundary_graph[pending.pop()]:
                    if v in boundary_unseen:
                        boundary_unseen.remove(v)
                        seen.add(v)
                        pending.append(v)
            rings.append(sorted(seen))
        materials = {mesh['faces'][fid]['material'] for fid in component}
        assert len(materials) == 1
        components.append(dict(material=materials.pop(), vertices=len(verts), edges=len(edges),
                               faces=len(component), euler=len(verts)-len(edges)+len(component),
                               boundary_edges=len(boundary), boundary_rings=rings))
    return sorted(components, key=lambda item: item['material'])


def material_points(mesh, material):
    points = positions(mesh)
    verts = {v for f in mesh['faces'].values() if f['material'] == material for v in f['vertices']}
    return [points[v] for v in verts]


def signed_volume(mesh, material):
    # Polygon boundary integral, independent of the planner's triangulation.
    total = 0.
    for f in mesh['faces'].values():
        if f['material'] != material:
            continue
        p = face_points(mesh, f)
        for i in range(1, len(p)-1):
            total += dot(p[0], cross(p[i], p[i+1]))/6
    return total


def perimeter(z, scale=1., center_x=0.):
    return [[center_x+x*scale, y*scale, z]
            for x, y in [(-1, -1), (0, -1), (1, -1), (1, 0),
                         (1, 1), (0, 1), (-1, 1), (-1, 0)]]


def audit_support_fields(mesh, source, distance):
    """Independently interpolate each original side-face rail's own fields."""
    parents = [f for f in source['faces'].values()
               if f['material'] == 0 and len(f['vertices']) == 4
               and all(p[2] == 0 for p in face_points(source, f))
               and {max(abs(p[0]), abs(p[1])) for p in face_points(source, f)} == {1., 2.}]
    assert len(parents) == 4
    audited = 0
    for fid, f in mesh['faces'].items():
        ps = face_points(mesh, f)
        if f['material'] != 0 or not all(p[2] == 0 for p in ps):
            continue
        assert len(ps) == 4
        originals = [p for p in ps if max(abs(p[0]), abs(p[1])) in [1., 2.]]
        candidates = [parent for parent in parents if all(p in face_points(source, parent) for p in originals)]
        assert len(candidates) == 1
        parent = candidates[0]
        parent_id = next(key for key, value in source['faces'].items() if value is parent)
        pp = face_points(source, parent)
        for i, p in enumerate(ps):
            if p in pp:
                weights = [(pp.index(p), 1.)]
            else:
                roots = [(j, q) for j, q in enumerate(pp) if max(abs(q[0]), abs(q[1])) == 1.]
                j, q = next((j, q) for j, q in roots
                            if p[0]*q[0] > 0 and p[1]*q[1] > 0)
                k = next(k for k, outer in enumerate(pp)
                         if outer[0] == q[0]*2 and outer[1] == q[1]*2)
                close(p, [q[0]*(1+distance), q[1]*(1+distance), 0])
                weights = [(j, 1-distance), (k, distance)]
            for channel, actual, expected in [
                ('uv0', f['corner_uvs'][i], parent['corner_uvs']),
                ('uv1', mesh['game_attributes']['uv1'][fid][i], source['game_attributes']['uv1'][parent_id]),
                ('colors', mesh['game_attributes']['colors'][fid][i], source['game_attributes']['colors'][parent_id])]:
                sampled = [sum(expected[j][k]*w for j, w in weights) for k in range(len(actual))]
                close(actual, sampled)
        audited += 1
    assert audited == 8
    return audited



def audit_remaining_fields(mesh, source_grille, roles):
    """Cover every generated chart, including mitered roots and sampled holes."""
    audited = set()
    unit_quad = [[0, 0], [1, 0], [1, 1], [0, 1]]
    unit_triangle = [[0, 0], [1, 0], [0, 1]]
    for role in ['matched_mouth.resampled_faces', 'outlet_collar.side_faces',
                 'duct.bridge', 'grille.aperture_walls', 'grille.outer_walls']:
        for fid in roles[role]:
            key = str(fid)
            f = mesh['faces'][key]
            expected = unit_triangle if len(f['vertices']) == 3 else unit_quad
            assert f['corner_uvs'] == expected, (role, fid, f['corner_uvs'])
            assert mesh['game_attributes']['uv1'][key] == expected
            audited.add(fid)
    parents = sorted(source_grille['faces'].items(), key=lambda item: int(item[0]))
    assert len(parents) == 8
    for index, (parent_id, parent) in enumerate(parents):
        pp = face_points(source_grille, parent)
        u, v = sub(pp[1], pp[0]), sub(pp[3], pp[0])
        normal = cross(u, v)
        normal = [x/norm(normal) for x in normal]
        assert abs(dot(u, v)) < 1e-6
        for role, sign in [('front', 1), ('back', -1)]:
            for fid in roles[f'grille.source_{index}.{role}']:
                key = str(fid)
                f = mesh['faces'][key]
                for corner, point in enumerate(face_points(mesh, f)):
                    # Shared root miters retain the original corner sample.
                    # Apertures sample the source plane before layer displacement.
                    nearest = min(pp, key=lambda p: norm(sub(p, point)))
                    base = nearest if norm(sub(nearest, point)) < .15 else [point[k]-sign*.125*normal[k] for k in range(3)]
                    relative = sub(base, pp[0])
                    a, b = dot(relative, u)/dot(u, u), dot(relative, v)/dot(v, v)
                    assert -.00001 <= a <= 1.00001 and -.00001 <= b <= 1.00001
                    assert abs(dot(sub(point, pp[0]), normal)-sign*.125) < 3e-6
                    for actual, values in [
                        (f['corner_uvs'][corner], parent['corner_uvs']),
                        (mesh['game_attributes']['uv1'][key][corner], source_grille['game_attributes']['uv1'][parent_id])]:
                        # Each regular cylinder source chart is affine in its facet.
                        predicted = [values[0][k]+a*(values[1][k]-values[0][k])+b*(values[3][k]-values[0][k])
                                     for k in range(len(actual))]
                        close(actual, predicted)
                audited.add(fid)
    assert len(audited) == 164
    for edge in mesh['edges'].values():
        assert edge['crease'] == 0
    for edge_id in roles['support.edges.loop']:
        assert not mesh['edges'][str(edge_id)]['seam']
    assert all(f.get('shading', 'flat') == 'flat' for f in mesh['faces'].values())
    return len(audited)


def audit(mesh, sources, values, roles):
    components = topology(mesh)
    assert len(components) == 2
    assert [(c['material'], c['vertices'], c['edges'], c['faces'], c['euler'], c['boundary_edges'])
            for c in components] == [(0, 60, 120, 60, 0, 12), (1, 96, 224, 112, -16, 0)], components
    points = positions(mesh)
    rings = components[0]['boundary_rings']
    assert sorted(map(len, rings)) == [4, 8]
    for ring in rings:
        if len(ring) == 4:
            match_points([points[v] for v in ring], [[x, y, 0] for x in [-2, 2] for y in [-2, 2]])
        else:
            match_points([points[v] for v in ring], perimeter(5.5))
    # The open intake is one annulus: outside panel boundary to outlet boundary.
    expected_intake = [[x*r, y*r, 0] for r in [1, 1+values['support_distance'], 2]
                       for x in [-1, 1] for y in [-1, 1]]
    expected_intake += perimeter(1)+perimeter(5)+perimeter(5.5)
    ring_audits = []
    for i in [1, 2, 3]:
        t = i/4
        center = [3*values['bend']*t*(1-t), 0, 1+3*t+3*t*t-2*t*t*t]
        scale = 1+(values['bulge']-1)*math.sin(math.pi*t)
        expected_ring = perimeter(center[2], scale, center[0])
        ring_points = [points[v] for v in roles[f'duct.vertices.ring_{i}']]
        error = match_points(ring_points, expected_ring)
        close([sum(p[k] for p in ring_points)/8 for k in range(3)], center)
        ring_audits.append(dict(sample=t, center=center, scale=scale, max_error=error))
        expected_intake += expected_ring
    intake_error = match_points(material_points(mesh, 0), expected_intake)
    # Pin count, exact old corner coordinates, cyclic count and perimeter spacing.
    match_points([points[v] for v in roles['matched_mouth.vertices.loop']], perimeter(1))
    match_points([points[v] for v in roles['matched_mouth.vertices.pins']],
                 [[x, y, 1] for x in [-1, 1] for y in [-1, 1]])
    assert len(roles['matched_mouth.vertices.inserted']) == 4
    for edge_id in roles['matched_mouth.edges.loop']:
        a, b = mesh['edges'][str(edge_id)]['vertices']
        assert abs(norm(sub(points[a], points[b]))-1) < 1e-6
    panel_area = 0.
    for f in mesh['faces'].values():
        if f['material'] == 0 and all(p[2] == 0 for p in face_points(mesh, f)):
            ps = face_points(mesh, f)
            panel_area += sum(cross(ps[i], ps[(i+1)%len(ps)])[2] for i in range(len(ps)))/2
    assert abs(panel_area-12) < 1e-6
    fields_audited = audit_support_fields(mesh, sources['support'], values['support_distance'])
    remaining_fields_audited = audit_remaining_fields(mesh, sources['grille'], roles)
    # Regular-octagon geometry supplies an independent solid/cutout expectation.
    radius, half_depth, width, height = 1.5, .125, values['grille_width'], 1.
    expected_grille = []
    for sign in [-1, 1]:
        root_radius = radius+sign*half_depth/math.cos(math.pi/8)
        for z in [-1.25, -.25]:
            for i in range(8):
                a = i*math.pi/4
                expected_grille.append([root_radius*math.cos(a), root_radius*math.sin(a), z])
        for i in range(8):
            a, b = i*math.pi/4, (i+1)*math.pi/4
            p, q = [radius*math.cos(a), radius*math.sin(a), 0], [radius*math.cos(b), radius*math.sin(b), 0]
            e = sub(q, p)
            e = [v/norm(e) for v in e]
            n = [math.cos((a+b)/2), math.sin((a+b)/2), 0]
            for base in [[p[k]+e[k]*width/2 for k in range(3)],
                         [q[k]-e[k]*width/2 for k in range(3)]]:
                for z in [-1.25+width, -.25-width]:
                    expected_grille.append([base[0]+sign*half_depth*n[0], base[1]+sign*half_depth*n[1], z])
    grille_error = match_points(material_points(mesh, 1), expected_grille)
    facet_length = 2*radius*math.sin(math.pi/8)
    shell_volume = 4*8*radius*half_depth*math.sin(math.pi/8)*height
    removed_apertures = 8*(facet_length-width)*(height-2*width)*(2*half_depth)
    expected_volume = shell_volume-removed_apertures
    volume = signed_volume(mesh, 1)
    assert volume > 0 and abs(volume-expected_volume) < 8e-6, (volume, expected_volume)
    attrs = mesh['game_attributes']
    assert len(attrs['uv1']) == len(attrs['colors']) == len(mesh['faces']) == 172
    for fid, f in mesh['faces'].items():
        assert len(f['corner_uvs']) == len(attrs['uv1'][fid]) == len(attrs['colors'][fid]) == len(f['vertices'])
        assert all(math.isfinite(v) for uv in f['corner_uvs']+attrs['uv1'][fid] for v in uv)
        for rgba in attrs['colors'][fid]:
            close(rgba, COLORS[f['material']], 1e-6)
    assert min(p[2] for p in material_points(mesh, 0)) == 0
    assert max(p[2] for p in material_points(mesh, 1)) == -.25
    return dict(components=components, intake_position_max_error=intake_error,
                cubic_samples=ring_audits, pinned_resampling=dict(old_count=4, new_count=8, pins=4, inserted=4, edge_length=1),
                support_distance=values['support_distance'], panel_area=panel_area,
                support_faces_with_independent_uv0_uv1_color_samples=fields_audited,
                all_faces_with_independent_uv0_uv1_expectations=fields_audited+remaining_fields_audited,
                grille_position_max_error=grille_error, grille_volume=volume,
                expected_grille_volume=expected_volume, grille_apertures=8,
                grille_thickness=.25, grille_axial_gap_to_panel=.25,
                all_faces_have_uv0_uv1_colors=True)


def audit_glb(path):
    import struct
    data = path.read_bytes()
    magic, version, size = struct.unpack('<III', data[:12])
    assert magic == 0x46546c67 and version == 2 and size == len(data)
    length, kind = struct.unpack('<II', data[12:20])
    assert kind == 0x4e4f534a
    gltf = json.loads(data[20:20+length])
    primitives = [p for m in gltf['meshes'] for p in m['primitives']]
    assert all({'POSITION', 'NORMAL', 'TEXCOORD_0', 'TEXCOORD_1', 'COLOR_0'} <= set(p['attributes']) for p in primitives)
    return dict(bytes=len(data), primitives=len(primitives), uv0_uv1_colors_normals=True)


def run_backend(binary, out, program, reference):
    out.mkdir()
    client = Client(binary, out, reference, response_timeout=240)
    snapshots, report = {}, {}
    try:
        caps = client.call(dict(command='capabilities'))
        if reference:
            assert caps['backend'] == 'explicit-reference'
        else:
            assert caps['backend'] != 'explicit-reference' and caps['adapter']
        report.update(backend=caps['backend'], adapter=caps['adapter'])
        for operation in OPERATIONS:
            assert operation in caps['operations']
            client.call(dict(command='describe_operation', operation=operation))
        def mesh():
            return client.call(dict(command='get_mesh'))['mesh']
        def revision():
            return client.call(dict(command='inspect'))['revision']
        def apply(request_id, commands, ok=True):
            return client.call(dict(command='apply', request_id=request_id, expected_revision=revision(), commands=commands), ok=ok)
        for index, name in enumerate(['grille', 'support', 'matched_mouth', 'duct']):
            prefix = copy.deepcopy(program)
            prefix['steps'] = prefix['steps'][:next(i for i, step in enumerate(prefix['steps']) if step['name'] == name)]
            apply('source-'+name, [dict(command='define_program' if index == 0 else 'replace_program', program=prefix)])
            snapshots['source_'+name] = mesh()
        sources = {name: snapshots['source_'+name] for name in ['grille', 'support', 'matched_mouth', 'duct']}
        def collect_roles():
            expected = {'support.strip': 4, 'support.modified': 4, 'support.edges.loop': 4,
                        'matched_mouth.edges.loop': 8, 'matched_mouth.vertices.loop': 8,
                        'matched_mouth.resampled_faces': 12, 'outlet_collar.side_faces': 8,
                        'matched_mouth.vertices.pins': 4, 'matched_mouth.vertices.inserted': 4,
                        'duct.bridge': 32, 'duct.vertices.ring_1': 8,
                        'duct.vertices.ring_2': 8, 'duct.vertices.ring_3': 8,
                        'grille.front': 32, 'grille.back': 32, 'grille.aperture_walls': 32,
                        'grille.outer_walls': 16, 'grille.edges.apertures': 64}
            for index in range(8):
                for role in ['front', 'back']:
                    expected[f'grille.source_{index}.{role}'] = 4
            result = {}
            for name, count in expected.items():
                refs = client.call(dict(command='resolve', name=name))['references']
                assert len(refs) == count, (name, len(refs), count)
                result[name] = [r['entity']['id'] for r in refs]
            return result
        before, base_revision = mesh(), revision()
        commands = [dict(command='replace_program', program=program)]
        prepared = client.call(dict(command='prepare', request_id='finish', expected_revision=base_revision, commands=commands))
        assert mesh() == before and revision() == base_revision
        client.call(dict(command='commit', token=prepared['token']))
        snapshots['default'] = mesh()
        report['default'] = audit(snapshots['default'], sources, DEFAULT, collect_roles())
        replay = client.call(dict(command='apply', request_id='finish', expected_revision=base_revision, commands=commands))
        assert replay['receipt']['replayed'] and mesh() == snapshots['default']
        stale = client.call(dict(command='apply', request_id='stale', expected_revision=base_revision, commands=commands), ok=False)
        assert 'stale' in stale['error'] and mesh() == snapshots['default']
        checkpoint = out/'document.json'
        client.call(dict(command='save', path=str(checkpoint)))
        assert checkpoint.stat().st_size < 64*1024*1024
        client.call(dict(command='view', path=str(out/'viewer.html')))
        client.call(dict(command='export_glb', path=str(out/'mesh.glb')))
        report['glb'] = audit_glb(out/'mesh.glb')
        apply('regenerate', [dict(command='set_parameters', values=REGENERATED)])
        snapshots['regenerated'] = mesh()
        report['regenerated'] = audit(snapshots['regenerated'], sources, REGENERATED, collect_roles())
        assert canonical(snapshots['default']) != canonical(snapshots['regenerated'])
        failures = dict(support_distance=0, grille_width=0, bulge=0, bend=2)
        for name, value in failures.items():
            at_revision = revision()
            failure = apply('invalid-'+name, [dict(command='set_parameters', values={name: value})], ok=False)
            assert mesh() == snapshots['regenerated'] and revision() == at_revision
            report.setdefault('rejections', {})[name] = failure['error']
        invalid = copy.deepcopy(program)
        step = next(s for s in invalid['steps'] if s['name'] == 'matched_mouth')
        step['action']['operation']['pins']['min_count'] = 3
        step['action']['operation']['pins']['max_count'] = 3
        at_revision = revision()
        failure = apply('invalid-pins-count', [dict(command='replace_program', program=invalid)], ok=False)
        assert mesh() == snapshots['regenerated'] and revision() == at_revision
        report['rejections']['pin_target_count'] = failure['error']
        client.call(dict(command='undo', expected_revision=revision()))
        assert mesh() == snapshots['default']
        client.call(dict(command='redo', expected_revision=revision()))
        assert mesh() == snapshots['regenerated']
        client.call(dict(command='load', expected_revision=revision(), path=str(checkpoint)))
        assert mesh() == snapshots['default']
        apply('continue', [dict(command='set_parameters', values=REGENERATED)])
        continued = mesh()
        audit(continued, sources, REGENERATED, collect_roles())
        assert canonical(continued) == canonical(snapshots['regenerated'])
        assert client.call(dict(command='intersections'))['intersections'] == []
        for name, snapshot in snapshots.items():
            save(out/(name+'-mesh.json'), snapshot)
        report.update(private_preview=True, exact_request_replay=True, stale_rejection=True,
                      atomic_parameter_and_secondary_target_failures=True, undo_redo=True,
                      native_continue_attributed_graph_equal=True, native_bytes=checkpoint.stat().st_size,
                      intersections=[])
    finally:
        client.close()
    return report, snapshots


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--out', type=Path, required=True, help='fresh directory only; artifacts/local for experiments')
    parser.add_argument('--reference-only', action='store_true', help='CPU debugging without a GPU coverage claim')
    args = parser.parse_args()
    binary, out = args.binary.resolve(), args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    path = FIXTURE/'program.json'
    program = json.loads(path.read_text())
    report = dict(status='running', timestamp_utc=datetime.now(timezone.utc).isoformat(),
                  purpose='editable connected panel/intake duct plus separate upstream cylindrical protective grille',
                  optimization='paused', inputs=dict(binary=str(binary), binary_sha256=digest(binary),
                  program_sha256=digest(path), driver_sha256=digest(Path(__file__)),
                  runner_sha256=digest(ROOT/'scripts/check.py'),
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
            assert snapshots['reference'] == snapshots['gpu'], 'actual GPU/reference complete attributed mesh mismatch'
        assert digest(binary) == report['inputs']['binary_sha256'], 'binary changed during verification'
        assert digest(path) == report['inputs']['program_sha256'], 'program changed during verification'
        assert digest(Path(__file__)) == report['inputs']['driver_sha256'], 'driver changed during verification'
        report.update(status='pass', gpu_reference_full_mesh_equal=not args.reference_only,
                      all_four_modeling_operations=True, independent_geometry_topology_and_fields=True)
    except BaseException as error:
        report.update(status='fail', error=str(error) or type(error).__name__)
        raise
    finally:
        save(out/'report.json', report)
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
