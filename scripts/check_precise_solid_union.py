#!/usr/bin/env python3
"""Check the frozen two-state angled bracket from existing JSONL response logs.

This offline check never builds or executes the engine. Analytic volume is
independent of engine clipping: the overlap in tool coordinates is
-.5 <= v <= .5, 0 <= u <= (1-y)/.8 - .75*v, with height .75.
"""
import argparse
from collections import Counter, defaultdict
import json
import math
from pathlib import Path


def require(condition, message):
    if not condition:
        raise ValueError(message)


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def cross(a, b):
    return [a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0]]


def check_mesh(mesh, expected):
    vertices, faces = mesh['vertices'], mesh['faces']
    edges = defaultdict(list)
    neighbors = defaultdict(set)
    materials = Counter()
    terms = []
    attributes = mesh['game_attributes']
    colors = {3: [0.25, 0.5, 0.75, 1.0], 7: [0.75, 0.25, 0.5, 1.0]}
    for fid, face in faces.items():
        ids = face['vertices']
        n = len(ids)
        require(n in (3, 4) and not face.get('hole_starts'), 'unexpected face shape')
        require(face.get('shading', 'flat') == 'flat', 'operand shading changed')
        material = face['material']
        require(material in colors, 'unexpected face material')
        materials[material] += 1
        require(attributes['colors'][fid] == [colors[material]] * n,
                'operand color was not preserved')
        uv0, uv1 = face['corner_uvs'], attributes['uv1'][fid]
        require(len(uv0) == len(uv1) == n, 'corner channel cardinality')
        require(uv0 == uv1 and all(math.isfinite(x) for uv in uv0 for x in uv),
                'matching source UV0/UV1 charts were not preserved')
        points = [vertices[str(v)] for v in ids]
        require(all(math.isfinite(x) for p in points for x in p), 'nonfinite position')
        triangles = ([(0, 1, 3), (1, 2, 3)]
                     if n == 4 and face.get('quad_diagonal') == 'one_three'
                     else [(0, 1, 2)] + ([(0, 2, 3)] if n == 4 else []))
        terms.extend(dot(points[a], cross(points[b], points[c])) / 6
                     for a, b, c in triangles)
        for a, b in zip(ids, ids[1:] + ids[:1]):
            edges[tuple(sorted((a, b)))].append((a, b))
            neighbors[a].add(b)
            neighbors[b].add(a)
    require(set(materials) == set(colors), 'both operand surfaces must survive')
    require(all(len(owners) == 2 and owners[0] == owners[1][::-1]
                for owners in edges.values()), 'surface is not welded, closed and oriented')
    used = set(neighbors)
    require(used == {int(v) for v in vertices}, 'unused or missing vertex')
    reached, pending = set(), [next(iter(used))]
    while pending:
        v = pending.pop()
        if v not in reached:
            reached.add(v)
            pending.extend(neighbors[v] - reached)
    require(reached == used, 'union has multiple connected components')
    require(len(vertices) - len(edges) + len(faces) == 2, 'unexpected Euler characteristic')
    volume = math.fsum(terms)
    require(abs(volume - expected) < 2e-11,
            f'independent volume mismatch: {volume} != {expected}')
    return dict(expected_volume=expected, signed_volume=volume,
                absolute_volume_error=abs(volume - expected), vertices=len(vertices),
                faces=len(faces), edges=len(edges), components=1,
                euler_characteristic=2, material_faces=dict(materials),
                closed_oriented=True, operand_colors_and_uv1_preserved=True)


def read_log(path):
    responses = [json.loads(line) for line in path.read_text().splitlines() if line.strip()]
    require(responses and all(r.get('ok') is True for r in responses),
            f'unsuccessful response in {path}')
    results = [r['result'] for r in responses]
    meshes = [r['mesh'] for r in results if 'mesh' in r]
    require(len(meshes) == 2, 'expected exactly baseline and edited mesh responses')
    reports = [check_mesh(mesh, expected)
               for mesh, expected in zip(meshes, (113 / 32, 467 / 128))]
    return results, meshes, reports


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('reference', type=Path, help='reference JSONL response log')
    parser.add_argument('--gpu', type=Path, help='actual-device JSONL response log')
    args = parser.parse_args()
    results, meshes, reports = read_log(args.reference)
    require(results[0]['backend'] == 'explicit-reference'
            and results[0]['adapter'] is None, 'reference log is not explicit CPU execution')
    report = dict(reference_log=str(args.reference), states=reports,
                  reference_executor=results[0]['backend'], gpu_compared=False)
    if args.gpu:
        gpu_results, gpu_meshes, gpu_reports = read_log(args.gpu)
        require(gpu_results[0]['backend'] != 'explicit-reference'
                and gpu_results[0]['adapter'] is not None, 'GPU log has no actual adapter')
        require(meshes == gpu_meshes, 'CPU/device meshes or attributes differ')
        require(reports == gpu_reports, 'CPU/device independent checks differ')
        report.update(gpu_log=str(args.gpu), gpu_executor=gpu_results[0]['backend'],
                      gpu_adapter=gpu_results[0]['adapter'],
                      gpu_compared=True, meshes_exactly_equal=True)
    print(json.dumps(report, indent=2, sort_keys=True))


if __name__ == '__main__':
    main()
