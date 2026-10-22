#!/usr/bin/env python3
"""Independent connected forearm geometry/field/transaction acceptance.

Outputs must be fresh. Use artifacts/local for exploration. Optimization is paused.
Normal execution requires actual GPU execution and complete reference equality.
"""
import argparse
from collections import defaultdict
import copy
from datetime import datetime, timezone
import hashlib
import json
import math
from pathlib import Path
import struct
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT / 'scripts'))
from check import Client, save  # noqa: E402

DEFAULT = dict(bevel_width=.2, cuff_distance=.3, dome_size=.3, conduit_scale=.8)
REGENERATED = dict(bevel_width=.25, cuff_distance=.4, dome_size=.4, conduit_scale=.95)
OPERATIONS = ['custom_profile_bevel', 'guided_quad_fill', 'offset_edge_chain', 'extrude_along_curve']
FEATURES = ['profiled_rim', 'dome', 'cuff_lip', 'conduit']
PROFILE = [[0, 1], [0, .75], [.25, .75], [.25, .25], [.75, .25], [1, 0]]
COLOR = [.15, .22, .28, 1]
UNIT = [[0, 0], [1, 0], [1, 1], [0, 1]]
ROLE_COUNTS = {'profiled_rim.bevel_faces': 20, 'dome.fill': 16,
               'dome.vertices.interior': 9, 'dome.edges.boundary': 16,
               'cuff_lip.sides': 4, 'cuff_lip.edges.root': 4,
               'cuff_lip.edges.frontier': 4, 'cuff_lip.edges.ends': 2,
               'cuff_lip.vertices.frontier': 5, 'conduit.sides': 32,
               'conduit.span_1': 16, 'conduit.span_2': 16,
               'conduit.edges.root': 4, 'conduit.edges.frontier': 4,
               'conduit.vertices.frontier': 4}
ROLE_COUNTS.update({f'profiled_rim.profile_band_{i}': 4 for i in range(5)})
ROLE_COUNTS.update({f'conduit.vertices.ring_{i}': 4 for i in range(1, 9)})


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


def unit(a):
    return [v/norm(a) for v in a]


def close(a, b, tolerance=3e-6):
    assert len(a) == len(b)
    assert norm(sub(a, b)) < tolerance, (a, b)


def match_points(actual, expected, tolerance=3e-6):
    actual = list(actual)
    assert len(actual) == len(expected), (len(actual), len(expected))
    worst = 0.
    for p in expected:
        i, error = min(enumerate(norm(sub(p, q)) for q in actual), key=lambda item: item[1])
        assert error < tolerance, (p, error, actual)
        worst = max(worst, error)
        actual.pop(i)
    return worst


def points(mesh):
    return {int(v): p for v, p in mesh['vertices'].items()}


def face_points(mesh, face):
    return [mesh['vertices'][str(v)] for v in face['vertices']]


def ring_ranges(face):
    starts = [0]+face.get('hole_starts', [])+[len(face['vertices'])]
    return list(zip(starts, starts[1:]))


def incidence(mesh):
    result = defaultdict(list)
    for fid, f in mesh['faces'].items():
        for lo, hi in ring_ranges(f):
            ring = f['vertices'][lo:hi]
            for a, b in zip(ring, ring[1:]+ring[:1]):
                result[tuple(sorted((a, b)))].append((fid, a, b))
    return result


def topology(mesh):
    owners, adjacent = incidence(mesh), defaultdict(set)
    for pair in owners.values():
        assert 1 <= len(pair) <= 2
        if len(pair) == 2:
            (a, u, v), (b, w, x) = pair
            assert (u, v) == (x, w), pair
            adjacent[a].add(b)
            adjacent[b].add(a)
    unseen, components = set(mesh['faces']), []
    while unseen:
        component, pending = set(), [unseen.pop()]
        while pending:
            f = pending.pop()
            component.add(f)
            for other in adjacent[f]:
                if other in unseen:
                    unseen.remove(other)
                    pending.append(other)
        verts = {v for fid in component for v in mesh['faces'][fid]['vertices']}
        edges = {e for e, pair in owners.items() if pair[0][0] in component}
        boundary = {e for e in edges if len(owners[e]) == 1}
        graph = defaultdict(set)
        for a, b in boundary:
            graph[a].add(b)
            graph[b].add(a)
        assert all(len(n) == 2 for n in graph.values())
        boundary_unseen, rings = set(graph), []
        while boundary_unseen:
            seed = boundary_unseen.pop()
            found, pending = {seed}, [seed]
            while pending:
                for v in graph[pending.pop()]:
                    if v in boundary_unseen:
                        boundary_unseen.remove(v)
                        found.add(v)
                        pending.append(v)
            rings.append(sorted(found))
        holes = sum(len(mesh['faces'][f].get('hole_starts', [])) for f in component)
        components.append(dict(vertices=len(verts), edges=len(edges), faces=len(component),
                               polygon_holes=holes, euler=len(verts)-len(edges)+len(component)-holes,
                               boundary_edges=len(boundary), boundary_rings=sorted(rings, key=len)))
    return components


def cycle(values):
    values = tuple(values)
    return min(values[i:]+values[:i] for i in range(len(values)))


def canonical(mesh):
    """Oriented complete attributed graph, including polygon holes, without IDs."""
    ps, attrs, fs = points(mesh), mesh.get('game_attributes', {}), []
    assert len({tuple(p) for p in ps.values()}) == len(ps)
    for fid, f in mesh['faces'].items():
        uv1, colors = attrs.get('uv1', {}).get(fid), attrs.get('colors', {}).get(fid)
        corners = [(tuple(ps[v]), tuple(f['corner_uvs'][i]), tuple(uv1[i]) if uv1 else (),
                    tuple(colors[i]) if colors else ()) for i, v in enumerate(f['vertices'])]
        rings = tuple(cycle(corners[a:b]) for a, b in ring_ranges(f))
        diagonal = f.get('quad_diagonal')
        pair = (0, 2) if diagonal == 'zero_two' else (1, 3)
        diagonal = tuple(sorted(tuple(ps[f['vertices'][i]]) for i in pair)) if diagonal else ()
        fs.append((rings, tuple(f.get('hole_names', [])), f['material'], f.get('shading', 'flat'), diagonal))
    es = [(tuple(sorted(tuple(ps[v]) for v in e['vertices'])), e['seam'], e['crease']) for e in mesh['edges'].values()]
    return dict(vertices=sorted(tuple(p) for p in ps.values()), faces=sorted(fs), edges=sorted(es))


def preserved(source, mesh):
    """Attached additions preserve all authored source data, including root IDs."""
    for kind in ['vertices', 'faces', 'edges']:
        for entity, value in source[kind].items():
            assert mesh[kind][entity] == value, (kind, entity)
    for channel in ['uv1', 'colors']:
        for fid, value in source['game_attributes'][channel].items():
            assert mesh['game_attributes'][channel][fid] == value
    return dict(vertices=len(source['vertices']), faces=len(source['faces']), edges=len(source['edges']))


def root_reuse(source, mesh, edge_ids, incidence_after):
    roots = set()
    for eid in edge_ids:
        e = source['edges'][str(eid)]
        assert mesh['edges'][str(eid)] == e
        assert len(incidence_after[tuple(sorted(e['vertices']))]) == 2
        roots.update(e['vertices'])
    for v in roots:
        assert mesh['vertices'][str(v)] == source['vertices'][str(v)]
    return len(roots)


def affine_fields(source, source_id, mesh, fid):
    """Evaluate original per-face affine fields at the retained polygon corners."""
    f, parent = mesh['faces'][fid], source['faces'][source_id]
    ps = face_points(source, parent)
    origin, u = ps[0], sub(ps[1], ps[0])
    j = next(j for j in range(2, len(ps)) if norm(cross(u, sub(ps[j], origin))) > 1e-6)
    v = sub(ps[j], origin)
    uu, vv, uv = dot(u, u), dot(v, v), dot(u, v)
    determinant = uu*vv-uv*uv
    for i, p in enumerate(face_points(mesh, f)):
        d = sub(p, origin)
        a, b = (dot(d, u)*vv-dot(d, v)*uv)/determinant, (dot(d, v)*uu-dot(d, u)*uv)/determinant
        for actual, values in [(f['corner_uvs'][i], parent['corner_uvs']),
                               (mesh['game_attributes']['uv1'][fid][i], source['game_attributes']['uv1'][source_id]),
                               (mesh['game_attributes']['colors'][fid][i], source['game_attributes']['colors'][source_id])]:
            predicted = [values[0][k]+a*(values[1][k]-values[0][k])+b*(values[j][k]-values[0][k]) for k in range(len(actual))]
            close(actual, predicted)


def audit_profile(source, mesh, values, roles):
    width = values['bevel_width']
    expected = [[sx*(2-width*x), sy*(1.5-width*x), 3-width*y]
                for sx in [-1, 1] for sy in [-1, 1] for x, y in PROFILE]
    new = [p for vid, p in mesh['vertices'].items() if vid not in source['vertices']]
    error = match_points(new, expected)
    assert topology(mesh)[0]['euler'] == 2
    assert topology(mesh)[0]['boundary_edges'] == 0
    retained = 0
    for fid in source['faces']:
        assert fid in mesh['faces']
        assert mesh['faces'][fid]['material'] == source['faces'][fid]['material']
        assert mesh['faces'][fid].get('shading', 'flat') == source['faces'][fid].get('shading', 'flat')
        affine_fields(source, fid, mesh, fid)
        retained += 1
    for band in range(5):
        ids = roles[f'profiled_rim.profile_band_{band}']
        assert len(ids) == 4
        for fid in ids:
            f = mesh['faces'][str(fid)]
            assert f['material'] == 0 and f.get('shading', 'flat') == 'flat'
            ps = face_points(mesh, f)
            u = unit(sub(ps[1], ps[0]))
            n = unit(cross(sub(ps[1], ps[0]), sub(ps[3], ps[0])))
            v = cross(n, u)
            for i, p in enumerate(ps):
                expected_uv = [dot(sub(p, ps[0]), u), dot(sub(p, ps[0]), v)]
                close(f['corner_uvs'][i], expected_uv)
                close(mesh['game_attributes']['uv1'][str(fid)][i], expected_uv)
                close(mesh['game_attributes']['colors'][str(fid)][i], COLOR)
    return dict(new_profile_vertices=len(expected), profile_position_max_error=error,
                metric_chart_faces=20, retained_faces_affine_uv0_uv1_colors=retained,
                closed_manifold=True, custom_stepped_profile=True)


def dome_height(u, v, amount):
    # Analytic boundary-zero shape and additive cross-boundary Hermite controls.
    x, y = u*(1-u), v*(1-v)
    bulge = 256*x*x*y*y*amount
    bottom_top = 16*x*x*(v*(1-v)**2*(1-2*v)*.2+(1-v)*v*v*(2*v-1)*.05)
    right_left = 16*y*y*((1-u)*u*u*(2*u-1)*.1+u*(1-u)**2*(1-2*u)*.15)
    return 3+bulge+bottom_top+right_left


def audit_dome(source, mesh, values, roles):
    kept = preserved(source, mesh)
    a, b = 2-values['bevel_width'], 1.5-values['bevel_width']
    expected = [[-a+2*a*u, -b+2*b*v, dome_height(u, v, values['dome_size'])]
                for v in [.25, .5, .75] for u in [.25, .5, .75]]
    error = match_points([mesh['vertices'][str(v)] for v in roles['dome.vertices.interior']], expected)
    assert root_reuse(source, mesh, roles['dome.edges.boundary'], incidence(mesh)) == 16
    assert max(p[2] for p in expected) == 3+values['dome_size']
    for fid in roles['dome.fill']:
        key = str(fid)
        f = mesh['faces'][key]
        for i, p in enumerate(face_points(mesh, f)):
            uv = [(p[0]+a)/(2*a), (p[1]+b)/(2*b)]
            close(f['corner_uvs'][i], uv)
            close(mesh['game_attributes']['uv1'][key][i], uv)
            assert mesh['game_attributes']['colors'][key][i] == [1, 1, 1, 1]
        assert f['material'] == 9 and f['quad_diagonal'] == 'zero_two'
    # A non-center sample proves the nonzero tangent controls affect the patch.
    u, v = .5, .25
    bulge_only = 3+256*u*u*(1-u)**2*v*v*(1-v)**2*values['dome_size']
    assert abs(dome_height(u, v, values['dome_size'])-bulge_only) > .001
    return dict(preserved_source=kept, reused_boundary_vertices=16, interior_vertices=9,
                interior_position_max_error=error, independent_uv0_uv1_color_faces=16,
                tangent_controls_have_nonzero_measured_effect=True)


def quad_area(mesh, ids):
    total = 0.
    for fid in ids:
        ps = face_points(mesh, mesh['faces'][str(fid)])
        assert len(ps) == 4
        for b, c in [(ps[1], ps[2]), (ps[2], ps[3])]:
            total += norm(cross(sub(b, ps[0]), sub(c, ps[0])))/2
    return total


def unit_side_fields(mesh, ids):
    for fid in ids:
        key = str(fid)
        f = mesh['faces'][key]
        assert f['corner_uvs'] == UNIT
        assert mesh['game_attributes']['uv1'][key] == UNIT
        assert f['material'] == 0 and f.get('shading', 'flat') == 'flat'
        assert f.get('quad_diagonal') is not None
        for color in mesh['game_attributes']['colors'][key]:
            close(color, COLOR)
    return len(ids)


def audit_cuff(source, mesh, values, roles):
    kept = preserved(source, mesh)
    distance = values['cuff_distance']
    expected = [[x, -1.5, -3-distance] for x in [-2.08, -1, 0, 1, 2.08]]
    error = match_points([mesh['vertices'][str(v)] for v in roles['cuff_lip.vertices.frontier']], expected)
    assert root_reuse(source, mesh, roles['cuff_lip.edges.root'], incidence(mesh)) == 5
    measured_area = quad_area(mesh, roles['cuff_lip.sides'])
    assert abs(measured_area-4.08*distance) < 3e-6
    fields = unit_side_fields(mesh, roles['cuff_lip.sides'])
    return dict(preserved_source=kept, reused_root_vertices=5, real_chain_edges=4,
                physical_outward_offset=distance, tangent_endpoint_extension=.08,
                frontier_position_max_error=error, area=measured_area, expected_area=4.08*distance,
                independent_uv0_uv1_color_faces=fields)


def bezier(controls, t):
    return [sum(p[k]*w for p, w in zip(controls, [(1-t)**3, 3*t*(1-t)**2, 3*t*t*(1-t), t**3])) for k in range(len(controls[0]))]


def conduit_ring(span, t, scale):
    cp = ([[2, 0, 0], [2.5, 0, 0], [3, 0, 0], [3.5, 0, 0]] if span == 0 else
          [[3.5, 0, 0], [4, 0, 0], [4.5, 0, .25], [5, 0, .5]])
    center = bezier(cp, t)
    tangent = unit([3*((1-t)**2*(cp[1][k]-cp[0][k])+2*(1-t)*t*(cp[2][k]-cp[1][k])+t*t*(cp[3][k]-cp[2][k])) for k in range(3)])
    section_scale = 1 if span == 0 else bezier([[1], [1], [.9], [scale]], t)[0]
    angle = 0 if span == 0 else bezier([[0], [0], [.05], [.15]], t)[0]
    # This planar path's transported X axis is (-Tz,0,Tx), Y=(0,-1,0).
    result = []
    for y in [-.35, .35]:
        for z in [-.5, .5]:
            xlocal = section_scale*(z*math.cos(angle)+y*math.sin(angle))
            ylocal = section_scale*(z*math.sin(angle)-y*math.cos(angle))
            result.append([center[0]-tangent[2]*xlocal, -ylocal, center[2]+tangent[0]*xlocal])
    return result, center


def audit_conduit(source, mesh, values, roles):
    kept = preserved(source, mesh)
    root_count = root_reuse(source, mesh, roles['conduit.edges.root'], incidence(mesh))
    assert root_count == 4
    source_holes = [f for f in source['faces'].values() if f.get('hole_starts')]
    assert len(source_holes) == 1 and len(source_holes[0]['hole_names']) == 1
    audits = []
    for i in range(1, 9):
        span, t = (0, i/4) if i <= 4 else (1, (i-4)/4)
        expected, center = conduit_ring(span, t, values['conduit_scale'])
        actual = [mesh['vertices'][str(v)] for v in roles[f'conduit.vertices.ring_{i}']]
        error = match_points(actual, expected)
        close([sum(p[k] for p in actual)/4 for k in range(3)], center)
        assert min(p[0] for p in actual) > 2
        audits.append(dict(ring=i, span=span+1, sample=t, center=center, max_error=error))
    fields = unit_side_fields(mesh, roles['conduit.sides'])
    for eid in roles['conduit.edges.frontier']:
        e = mesh['edges'][str(eid)]
        assert len(incidence(mesh)[tuple(sorted(e['vertices']))]) == 1
    return dict(preserved_source=kept, reused_root_vertices=root_count, attached_to_actual_named_hole=True,
                spans=2, shared_junction_ring=True, open_frontier_edges=4,
                all_sampled_cubic_transport_scale_twist_rings=audits,
                independent_uv0_uv1_color_faces=fields)


AUDITS = dict(profiled_rim=audit_profile, dome=audit_dome, cuff_lip=audit_cuff, conduit=audit_conduit)


def audit_final(mesh, roles):
    components = topology(mesh)
    assert len(components) == 1
    c = components[0]
    assert (c['vertices'], c['edges'], c['faces'], c['polygon_holes'], c['euler'], c['boundary_edges']) == (93, 168, 76, 1, 0, 13), c
    assert sorted(map(len, c['boundary_rings'])) == [4, 9]
    frontier = set(roles['conduit.vertices.frontier'])
    assert any(set(ring) == frontier for ring in c['boundary_rings'])
    attrs = mesh['game_attributes']
    assert len(attrs['uv1']) == len(attrs['colors']) == len(mesh['faces']) == 76
    for fid, f in mesh['faces'].items():
        assert len(f['corner_uvs']) == len(attrs['uv1'][fid]) == len(attrs['colors'][fid]) == len(f['vertices'])
        assert all(math.isfinite(v) for uv in f['corner_uvs']+attrs['uv1'][fid] for v in uv)
        for color in attrs['colors'][fid]:
            close(color, [1, 1, 1, 1] if f['material'] == 9 else COLOR)
    assert sum(f['material'] == 9 for f in mesh['faces'].values()) == 16
    assert all(e['crease'] == 0 for e in mesh['edges'].values())
    return dict(components=components, coherent_connected_surface=True, open_cuff_and_conduit=True,
                all_faces_have_uv0_uv1_colors=True, no_solid_volume_claim=True)


def audit_glb(path):
    data = path.read_bytes()
    magic, version, size = struct.unpack('<III', data[:12])
    assert magic == 0x46546c67 and version == 2 and size == len(data)
    length, kind = struct.unpack('<II', data[12:20])
    assert kind == 0x4e4f534a
    gltf = json.loads(data[20:20+length])
    primitives = [p for m in gltf['meshes'] for p in m['primitives']]
    assert all({'POSITION', 'NORMAL', 'TEXCOORD_0', 'TEXCOORD_1', 'COLOR_0'} <= set(p['attributes']) for p in primitives)
    counts = [gltf['accessors'][p['indices'] if 'indices' in p else p['attributes']['POSITION']]['count'] for p in primitives]
    assert all(count % 3 == 0 for count in counts)
    triangles = sum(count//3 for count in counts)
    return dict(bytes=len(data), primitives=len(primitives), triangles=triangles, uv0_uv1_colors_normals=True)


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

        def roles(feature=None, control=client):
            result = {}
            for name, count in ROLE_COUNTS.items():
                if feature and not name.startswith(feature+'.'):
                    continue
                refs = control.call(dict(command='resolve', name=name))['references']
                assert len(refs) == count, (name, len(refs), count)
                result[name] = [r['entity']['id'] for r in refs]
            return result

        # Independent source/after snapshots make root reuse and field transfer
        # directly inspectable for each new primitive at both parameter settings.
        prefix_out = out/'prefixes'
        prefix_out.mkdir()
        for case, values in [('default', DEFAULT), ('regenerated', REGENERATED)]:
            case_program = copy.deepcopy(program)
            for name, value in values.items():
                case_program['parameters'][name]['value'] = value
            report[case+'_features'] = {}
            for feature in FEATURES:
                index = next(i for i, s in enumerate(program['steps']) if s['name'] == feature)
                pair = {}
                for label, end in [('source', index), ('after', index+1)]:
                    prefix = copy.deepcopy(case_program)
                    prefix['steps'] = prefix['steps'][:end]
                    # Fresh documents keep the preceding construction's allocator
                    # history identical, so source IDs can be compared directly.
                    prefix_dir = prefix_out/f'{case}-{feature}-{label}'
                    prefix_dir.mkdir()
                    prefix_client = Client(binary, prefix_dir, reference, response_timeout=240)
                    try:
                        prefix_client.call(dict(command='apply', request_id='prefix', expected_revision=0,
                                                commands=[dict(command='define_program', program=prefix)]))
                        pair[label] = prefix_client.call(dict(command='get_mesh'))['mesh']
                        if label == 'after':
                            feature_roles = roles(feature, prefix_client)
                    finally:
                        prefix_client.close()
                    snapshots[f'{case}_{feature}_{label}'] = pair[label]
                report[case+'_features'][feature] = AUDITS[feature](pair['source'], pair['after'], values, feature_roles)

        before, base_revision = mesh(), revision()
        commands = [dict(command='define_program', program=program)]
        prepared = client.call(dict(command='prepare', request_id='finish', expected_revision=base_revision, commands=commands))
        assert mesh() == before and revision() == base_revision
        client.call(dict(command='commit', token=prepared['token']))
        snapshots['default'] = mesh()
        report['default'] = audit_final(snapshots['default'], roles())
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
        report['regenerated'] = audit_final(snapshots['regenerated'], roles())
        assert canonical(snapshots['default']) != canonical(snapshots['regenerated'])
        assert canonical(snapshots['default']) == canonical(snapshots['default_conduit_after'])
        assert canonical(snapshots['regenerated']) == canonical(snapshots['regenerated_conduit_after'])
        for name, value in dict(bevel_width=0, cuff_distance=0, dome_size=-.1, conduit_scale=0).items():
            at_revision = revision()
            failure = apply('invalid-'+name, [dict(command='set_parameters', values={name: value})], ok=False)
            assert mesh() == snapshots['regenerated'] and revision() == at_revision
            report.setdefault('rejections', {})[name] = failure['error']
        invalid = copy.deepcopy(program)
        step = next(s for s in invalid['steps'] if s['name'] == 'dome')
        step['action']['operation']['tangents'][0] = [0, 0, 1e8]
        at_revision = revision()
        failure = apply('invalid-guided-geometry', [dict(command='replace_program', program=invalid)], ok=False)
        assert mesh() == snapshots['regenerated'] and revision() == at_revision
        assert failure['diagnostic']['step'] == 'dome'
        report['rejections']['guided_geometry_controls'] = failure['error']
        invalid = copy.deepcopy(program)
        step = next(s for s in invalid['steps'] if s['name'] == 'dome')
        step['action']['target']['min_count'] = 15
        step['action']['target']['max_count'] = 15
        at_revision = revision()
        failure = apply('invalid-boundary-count', [dict(command='replace_program', program=invalid)], ok=False)
        assert mesh() == snapshots['regenerated'] and revision() == at_revision
        report['rejections']['boundary_target_count'] = failure['error']
        client.call(dict(command='undo', expected_revision=revision()))
        assert mesh() == snapshots['default']
        client.call(dict(command='redo', expected_revision=revision()))
        assert mesh() == snapshots['regenerated']
        client.call(dict(command='load', expected_revision=revision(), path=str(checkpoint)))
        assert mesh() == snapshots['default']
        apply('continue', [dict(command='set_parameters', values=REGENERATED)])
        continued = mesh()
        audit_final(continued, roles())
        assert canonical(continued) == canonical(snapshots['regenerated'])
        assert client.call(dict(command='intersections'))['intersections'] == []
        for name, snapshot in snapshots.items():
            save(out/(name+'-mesh.json'), snapshot)
        report.update(private_preview=True, exact_request_replay=True, stale_rejection=True,
                      atomic_parameter_and_boundary_target_failures=True, undo_redo=True,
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
                  purpose='one connected open forearm surface housing with stepped top rim, shaped dome, extended cuff lip and attached two-span conduit',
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
