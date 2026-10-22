#!/usr/bin/env python3
"""Audit the editable armor fixture through JSONL on reference and an actual GPU.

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

DEFAULT = dict(factor=.25, top_gap=.125, bottom_gap=.125, height=.25)
REGENERATED = dict(factor=.375, top_gap=.25, bottom_gap=.1875, height=.5)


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


def signed_area(points):
    return sum(a[0]*b[1] - a[1]*b[0]
               for a, b in zip(points, points[1:] + points[:1])) / 2


def offset_measures(points, distance):
    """Independent convex-polygon Steiner area/perimeter for a miter inset."""
    perimeter = cotangent = 0.
    for i, b in enumerate(points):
        a, c = points[i-1], points[(i+1) % len(points)]
        u, v = [b[k]-a[k] for k in range(2)], [c[k]-b[k] for k in range(2)]
        lu, lv = math.hypot(*u), math.hypot(*v)
        perimeter += lv
        cosine = -sum(p*q for p, q in zip(u, v)) / (lu*lv)
        sine = abs(u[0]*v[1]-u[1]*v[0]) / (lu*lv)
        cotangent += (1+cosine) / sine
    return signed_area(points) - perimeter*distance + cotangent*distance**2, perimeter-2*cotangent*distance


def expected_rings(values):
    f, t, b = [values[k] for k in ['factor', 'top_gap', 'bottom_gap']]
    return [[[-2, -1.5], [-b, -1.5], [-b, 0], [-2, 0]],
            [[0, -1.5], [2, -1.5], [2, 0], [0, 0]],
            [[-2, 0], [-b, 0], [-t, 1.5], [-2+2*f, 1.5]],
            [[0, 0], [2, 0], [2-2*f, 1.5], [0, 1.5]]]


def contains(ring, point):
    if abs(signed_area(ring)) < 1e-12:
        return False
    inside = False
    for a, b in zip(ring, ring[1:] + ring[:1]):
        if ((a[1] > point[1]) != (b[1] > point[1])
                and point[0] < (b[0]-a[0])*(point[1]-a[1])/(b[1]-a[1])+a[0]):
            inside = not inside
    return inside


def audit(mesh, values, finished):
    positions = {int(v): p for v, p in mesh['vertices'].items()}
    incidence, adjacent = defaultdict(list), defaultdict(list)
    projections = []
    projected_area = surface_area = cap_area = 0.
    cap_count = 0
    for face_id, face in mesh['faces'].items():
        assert not face.get('hole_starts')
        ring = face['vertices']
        p = [positions[v] for v in ring]
        xy = [point[:2] for point in p]
        projections.append(xy)
        normal = [0., 0., 0.]
        for a, b, u, v in zip(p, p[1:] + p[:1], ring, ring[1:] + ring[:1]):
            normal[0] += a[1]*b[2]-a[2]*b[1]
            normal[1] += a[2]*b[0]-a[0]*b[2]
            normal[2] += a[0]*b[1]-a[1]*b[0]
            incidence[tuple(sorted((u, v)))].append((face_id, u, v))
        assert normal[2] >= -1e-6, 'downward projected winding'
        projected_area += normal[2] / 2
        surface_area += math.sqrt(sum(n*n for n in normal)) / 2
        if finished and face['material'] == 2:
            assert all(abs(p[2]-values['height']) < 2e-6 for p in p)
            cap_count += 1
            cap_area += signed_area(xy)
    boundary = 0
    for owners in incidence.values():
        assert len(owners) in [1, 2], 'nonmanifold edge'
        if len(owners) == 1:
            boundary += 1
        else:
            (a, u, v), (b, w, x) = owners
            assert (u, v) == (x, w), 'inconsistent winding'
            adjacent[a].append(b)
            adjacent[b].append(a)
    unseen = set(mesh['faces'])
    components = 0
    while unseen:
        components += 1
        pending = [unseen.pop()]
        while pending:
            for other in adjacent[pending.pop()]:
                if other in unseen:
                    unseen.remove(other)
                    pending.append(other)
    expected_area = 12 - 3*values['factor'] - .75*values['top_gap'] - 2.25*values['bottom_gap']
    counts = (len(positions), len(mesh['edges']), len(mesh['faces']))
    assert counts == ((44, 78, 36) if finished else (12, 14, 4)), counts
    assert boundary == 12 and components == 2 and counts[0]-counts[1]+counts[2] == 2
    assert abs(projected_area-expected_area) < 2e-5, (projected_area, expected_area)
    aperture = [[-values['bottom_gap']/2, -.75], [-(values['top_gap']+values['bottom_gap'])/4, .75]]
    assert all(not any(contains(ring, point) for ring in projections) for point in aperture)
    assert all(any(contains(ring, [x, y]) for ring in projections) for x in [-1, 1] for y in [-.75, .75])
    result = dict(vertices=counts[0], edges=counts[1], faces=counts[2], boundary_edges=boundary,
                  components=components, euler_characteristic=2, projected_area=projected_area,
                  expected_projected_area=expected_area, surface_area=surface_area,
                  aperture_samples=aperture, aperture_samples_clear=True)
    if finished:
        expected_caps, perimeter = zip(*(offset_measures(ring, .125) for ring in expected_rings(values)))
        expected_surface = expected_area + values['height']*sum(perimeter)
        assert cap_count == 4 and abs(cap_area-sum(expected_caps)) < 2e-5
        assert abs(surface_area-expected_surface) < 3e-5
        assert len(mesh['game_attributes']['uv1']) == len(mesh['game_attributes']['colors']) == 36
        result.update(cap_count=cap_count, cap_area=cap_area, expected_cap_area=sum(expected_caps),
                      expected_surface_area=expected_surface)
    return result


def run_backend(binary, out, program, reference):
    out.mkdir()
    client = Client(binary, out, reference)
    report, snapshots = {}, {}
    try:
        caps = client.call(dict(command='capabilities'))
        assert (caps['backend'] == 'explicit-reference') if reference else (caps['backend'] != 'explicit-reference' and caps['adapter'])
        report.update(backend=caps['backend'], adapter=caps['adapter'])
        for name in ['triangulate_faces', 'triangles_to_quads', 'vertex_slide', 'rip_edges', 'rip_vertices']:
            assert name in caps['operations']
            client.call(dict(command='describe_operation', operation=name))
        def revision():
            return client.call(dict(command='inspect'))['revision']
        def mesh():
            return client.call(dict(command='get_mesh'))['mesh']
        def apply(request_id, commands, ok=True):
            return client.call(dict(command='apply', request_id=request_id, expected_revision=revision(), commands=commands), ok=ok)
        raw = copy.deepcopy(program)
        raw['steps'] = raw['steps'][:8]
        apply('raw', [dict(command='define_program', program=raw)])
        snapshots['raw_default'] = mesh()
        report['raw_default'] = audit(snapshots['raw_default'], DEFAULT, False)
        client.call(dict(command='export_obj', path=str(out/'raw-mesh.obj')))
        apply('raw-regenerate', [dict(command='set_parameters', values=REGENERATED)])
        snapshots['raw_regenerated'] = mesh()
        report['raw_regenerated'] = audit(snapshots['raw_regenerated'], REGENERATED, False)
        before, base_revision = mesh(), revision()
        commands = [dict(command='replace_program', program=program)]
        prepared = client.call(dict(command='prepare', request_id='finish', expected_revision=base_revision, commands=commands))
        assert mesh() == before and revision() == base_revision, 'preview published early'
        client.call(dict(command='commit', token=prepared['token']))
        default = mesh()
        snapshots['default'] = default
        report['default'] = audit(default, DEFAULT, True)
        assert len(client.call(dict(command='resolve', name='raised.cap'))['references']) == 4
        replay = client.call(dict(command='apply', request_id='finish', expected_revision=base_revision, commands=commands))
        assert replay['receipt']['replayed'] and mesh() == default
        checkpoint = out/'document.json'
        client.call(dict(command='save', path=str(checkpoint)))
        if not reference:
            client.call(dict(command='view', path=str(out/'viewer.html')))
            client.call(dict(command='export_glb', path=str(out/'mesh.glb')))
        apply('regenerate', [dict(command='set_parameters', values=REGENERATED)])
        changed = mesh()
        snapshots['regenerated'] = changed
        report['regenerated'] = audit(changed, REGENERATED, True)
        for name, value in [('factor', 0), ('top_gap', 0), ('inset', 1.5)]:
            before_revision = revision()
            apply('invalid-'+name, [dict(command='set_parameters', values={name: value})], ok=False)
            assert mesh() == changed and revision() == before_revision, 'failed regeneration published'
        client.call(dict(command='undo', expected_revision=revision()))
        assert mesh() == default
        client.call(dict(command='redo', expected_revision=revision()))
        assert mesh() == changed
        client.call(dict(command='load', expected_revision=revision(), path=str(checkpoint)))
        assert mesh() == default
        apply('continue', [dict(command='set_parameters', values=REGENERATED)])
        continued = mesh()
        audit(continued, REGENERATED, True)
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
    report = dict(status='running', optimization='paused', purpose='bounded editable armor integration; no performance inference',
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
        report.update(status='pass', gpu_reference_full_mesh_equal=True,
                      all_five_topology_operations=True, independent_area_winding_boundary_components_and_aperture=True,
                      interior_field_reauthoring='UV0 and UV1 are projected from current planar positions before clearing the stored quad diagonal.')
    except BaseException as error:
        report.update(status='fail', error=str(error) or type(error).__name__)
        raise
    finally:
        save(out/'report.json', report)
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
