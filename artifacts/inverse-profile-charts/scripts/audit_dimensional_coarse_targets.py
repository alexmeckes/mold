#!/usr/bin/env python3
"""Independently audit frozen coarse targets without executing model geometry.

Requires explicit stored diagonals on every selected quad. Output must be a new
ignored artifacts/local directory. The audit preserves the original f64 operation
order and promotes source coordinates through IEEE f32 before geometric arithmetic.
"""
import argparse
import hashlib
import json
import math
import struct
from pathlib import Path


def f32(value):
    return struct.unpack('<f', struct.pack('<f', value))[0]


def sub(a, b):
    return [a[i] - b[i] for i in range(3)]


def dot(a, b):
    return sum(a[i] * b[i] for i in range(3))


def cross(a, b):
    return [a[1]*b[2] - a[2]*b[1],
            a[2]*b[0] - a[0]*b[2],
            a[0]*b[1] - a[1]*b[0]]


def norm(a):
    return math.sqrt(dot(a, a))


def normal(points):
    return cross(sub(points[1], points[0]), sub(points[2], points[0]))


def stored_triangles(source, faces):
    triangles, boundary_edges = [], []
    for face_id in faces:
        face = source['faces'][str(face_id)]
        vertices = face['vertices']
        if len(vertices) != 4 or face.get('hole_starts', []):
            raise ValueError('selected faces must be quads without holes')
        diagonal = face['quad_diagonal']
        if diagonal not in ('zero_two', 'one_three'):
            raise ValueError('every selected quad must have an explicit diagonal')
        local = ([0, 1, 2], [0, 2, 3]) if diagonal == 'zero_two' else ([0, 1, 3], [1, 2, 3])
        for triangle_index, triangle in enumerate(local):
            triangles.append((face_id, triangle_index, [vertices[i] for i in triangle]))
        for i in range(4):
            boundary_edges.append((face_id, [vertices[i], vertices[(i+1) % 4]]))
    return triangles, boundary_edges


def geometry_metrics(vertices, triangles, boundary_edges):
    edges, altitudes = [], []
    for face_id, ids in boundary_edges:
        edges.append(dict(face=face_id, vertices=ids,
                          length=norm(sub(vertices[ids[0]], vertices[ids[1]]))))
    for face_id, triangle_index, ids in triangles:
        points = [vertices[v] for v in ids]
        area = norm(normal(points))
        lengths = [norm(sub(points[i], points[(i+1) % 3])) for i in range(3)]
        altitude = min(area / edge if edge else 0. for edge in lengths)
        altitudes.append(dict(face=face_id, triangle=triangle_index, vertices=ids,
                              altitude=altitude, double_area=area, positions=points))
    edges.sort(key=lambda row: row['length'])
    altitudes.sort(key=lambda row: row['altitude'])
    return dict(min_boundary_edge=edges[0], min_triangle_altitude=altitudes[0],
                feature=min(edges[0]['length'], altitudes[0]['altitude']),
                smallest_altitude_witnesses=altitudes[:16])


def orientation_failures(source, variants, triangles):
    failures = {name: [] for name in variants}
    for face_id, triangle_index, ids in triangles:
        original = [source[v] for v in ids]
        old_normal = normal(original)
        for name, vertices in variants.items():
            result = [vertices[v] for v in ids]
            new_normal = normal(result)
            denominator = norm(old_normal) * norm(new_normal)
            cosine = dot(old_normal, new_normal) / denominator if denominator else None
            if denominator == 0 or dot(old_normal, new_normal) <= 0:
                failures[name].append(dict(face=face_id, triangle=triangle_index,
                                          vertices=ids, cosine_to_source=cosine,
                                          source=original, result=result))
    return failures


def placement_audit(targets, ideal, represented, scale_name, scale):
    failures, conditioning = [], []
    for target in targets:
        vertex = target['vertex']
        point, rounded = ideal[vertex], represented[vertex]
        errors = [abs(a-b) for a, b in zip(point, rounded)]
        bound = scale * 2e-6
        if max(errors) > bound:
            failures.append(dict(vertex=vertex, ideal=point, nearest_f32=rounded,
                                 coordinate_errors=errors, max_error=max(errors), bound=bound))
        if max(map(abs, point)) > scale * 1e8:
            conditioning.append(vertex)
    failures.sort(key=lambda row: row['max_error'], reverse=True)
    return dict(scale_name=scale_name, scale=scale, bound=scale*2e-6,
                placement_failure_count=len(failures),
                operand_conditioning_failure_count=len(conditioning), all_failures=failures)


def audit(fixture, catalog):
    source, faces = fixture['source'], fixture['faces']
    source_points = {int(v): list(map(f32, p)) for v, p in source['vertices'].items()}
    ideal = dict(source_points)
    for target in catalog['targets']:
        vertex = target['vertex']
        if source_points[vertex] != target['source']:
            raise ValueError(f'catalog source differs from exact source f32 at {vertex}')
        ideal[vertex] = target['ideal']
    represented = {v: list(map(f32, p)) for v, p in ideal.items()}
    triangles, boundary_edges = stored_triangles(source, faces)
    variants = dict(ideal=ideal, represented_f32=represented)
    geometry = {name: geometry_metrics(points, triangles, boundary_edges)
                for name, points in [('source_f64_from_exact_f32', source_points),
                                     *variants.items()]}
    if geometry['source_f64_from_exact_f32']['feature'] != catalog['scale']:
        raise ValueError('independent source feature differs from catalog scale')
    orientation = orientation_failures(source_points, variants, triangles)
    placement = [placement_audit(catalog['targets'], ideal, represented, name, scale)
                 for name, scale in [('kernel_source_scale', catalog['scale']),
                                     ('ideal_result_scale', geometry['ideal']['feature'])]]
    changes = [dict(vertex=t['vertex'], distance=norm(sub(t['ideal'], source_points[t['vertex']])))
               for t in catalog['targets']]
    changes.sort(key=lambda row: row['distance'], reverse=True)
    anchored_failures, max_anchored_error = [], 0.
    for target in catalog['targets']:
        vertex = target['vertex']
        point, anchor = ideal[vertex], source_points[vertex]
        reconstructed = [anchor[i] + f32(point[i]-anchor[i]) for i in range(3)]
        error = max(abs(point[i]-reconstructed[i]) for i in range(3))
        max_anchored_error = max(max_anchored_error, error)
        if error > geometry['ideal']['feature'] * 2e-6:
            anchored_failures.append(vertex)
    return dict(
        executor='independent Python f64 arithmetic from exact source-f32 bits and stored quad diagonals; no geometry publication/recipe/GPU execution',
        source_selected_faces=len(faces), source_controls=len(catalog['targets']),
        source_triangles=len(triangles),
        triangulation=f'all{len(faces)}quads use explicit stored zero_two/one_three, reproduced exactly; no ear-clipping inference',
        geometry=geometry, orientation_failure_counts={k: len(v) for k, v in orientation.items()},
        orientation_failures=orientation, placement=placement,
        anchored_storage=dict(placement_failures=anchored_failures,
                              max_coordinate_error=max_anchored_error),
        largest_control_changes=changes[:16],
        note='independently recomputed source feature exactly equals kernel catalog scale; source f32 values are promoted before f64 arithmetic, matching kernel source operands; result audit also uses f64')


def file_record(path):
    return dict(path=str(path), sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
                bytes=path.stat().st_size)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--fixture', required=True, type=Path)
    parser.add_argument('--catalog', required=True, type=Path)
    parser.add_argument('--out', required=True, type=Path)
    args = parser.parse_args()
    if not args.out.resolve().is_relative_to(Path('artifacts/local').resolve()):
        parser.error('--out must be a fresh directory under artifacts/local')
    report = audit(json.loads(args.fixture.read_text()), json.loads(args.catalog.read_text()))
    report['inputs'] = [file_record(p) for p in [args.fixture, args.catalog]]
    args.out.mkdir(parents=True, exist_ok=False)
    report_path = args.out / 'report.json'
    report_path.write_text(json.dumps(report, indent=2) + '\n')
    manifest = dict(script=file_record(Path(__file__)),
                    report=file_record(report_path), inputs=report['inputs'])
    (args.out / 'manifest.json').write_text(json.dumps(manifest, indent=2) + '\n')
    print(json.dumps(dict(report=str(report_path),
                          placement_failures=[r['placement_failure_count'] for r in report['placement']],
                          orientation_failures=report['orientation_failure_counts'])))


if __name__ == '__main__':
    main()
