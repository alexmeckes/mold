#!/usr/bin/env python3
"""Read-only frozen-mouth diagnostic; output must be a fresh local directory."""
import argparse
import gzip
import hashlib
import json
import math
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT/'scripts'))
from verify_surface_profiles import source_samples
from verify_subdivision_surface_control import closest


def sub(a, b):
    return [x-y for x, y in zip(a, b)]


def dot(a, b):
    return sum(x*y for x, y in zip(a, b))


def unit(a):
    return [x/math.sqrt(dot(a, a)) for x in a]


def barycentric(q, points):
    a, b, c = points
    u, v, w = sub(b, a), sub(c, a), sub(q, a)
    aa, ab, bb, wa, wb = dot(u, u), dot(u, v), dot(v, v), dot(w, u), dot(w, v)
    determinant = aa*bb-ab*ab
    y, z = (bb*wa-ab*wb)/determinant, (aa*wb-ab*wa)/determinant
    return [1-y-z, y, z]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', required=True, type=Path)
    args = parser.parse_args()
    output = args.out.resolve()
    assert output.is_relative_to((ROOT/'artifacts/local').resolve())
    output.mkdir(parents=True, exist_ok=False)
    paths = {
        'background': 'artifacts/surface-topology-transitions/workflow/reference/source/model.mesh.json.gz',
        'witnesses': 'docs/examples/full-profile-junction-witnesses.json',
        'source_checkpoint': 'artifacts/surface-topology-transitions/workflow/compact-reference-checkpoint/baseline.native.json.gz',
        'normal_oracle': 'scripts/verify_surface_profiles.py',
        'closest_point_oracle': 'scripts/verify_subdivision_surface_control.py',
    }
    hashes = {name: dict(path=path, sha256=hashlib.sha256((ROOT/path).read_bytes()).hexdigest()) for name, path in paths.items()}
    with gzip.open(ROOT/paths['background'], 'rt') as stream:
        background = json.load(stream)
    witness = json.loads((ROOT/paths['witnesses']).read_text())
    triangles, normals = source_samples(background, lambda point: True)
    report = dict(scope='Independent diagnostic of immutable witness positions using nearest represented triangle and area-weighted geometric normals; not a kernel execution or quality pass',
                  requested_radius=0.125, requested_signed_depth=-0.5, unchanged_anchor_tolerance=1e-5,
                  coordinate_axis='Each frozen witness declared cross_section_axis; kernel global area-frame axis can differ',
                  inputs=hashes, sections=[])
    for section in witness['sections']:
        coordinates, hits = [], []
        for point in section['positions']:
            candidates = []
            for i, (_, positions, _) in enumerate(triangles):
                hit = closest(point, positions)
                candidates.append((dot(sub(point, hit), sub(point, hit)), i, hit))
            distance_squared, i, hit = min(candidates)
            ids, positions, _ = triangles[i]
            weights = barycentric(hit, positions)
            normal = unit([sum(w*normals[key][k] for w, key in zip(weights, ids)) for k in range(3)])
            relief = dot(sub(point, hit), normal)
            coordinates.append([dot(point, section['frame']['cross_section_axis']), relief])
            reconstructed = [hit[k]+relief*normal[k] for k in range(3)]
            hits.append(dict(point=hit, normal=normal, distance=math.sqrt(distance_squared),
                             reconstruction_error=math.dist(point, reconstructed)))
        floor = coordinates[5][1]
        row = [[x, z*0.5/floor] for x, z in coordinates]
        fillets = []
        for start, corner, end in [(1, 2, 4), (10, 12, 13)]:
            a, c, b = row[start], row[corner], row[end]
            u, v = sub(c, a), sub(b, c)
            lu, lv = math.hypot(*u), math.hypot(*v)
            u, v = [x/lu for x in u], [x/lv for x in v]
            turn = math.atan2(u[0]*v[1]-u[1]*v[0], dot(u, v))
            trim = 0.125*math.tan(abs(turn)/2)
            deviation = max(abs((row[i][0]-origin[0])*direction[1]-(row[i][1]-origin[1])*direction[0])
                            for lo, hi, origin, direction in [(start, corner, a, u), (corner, end, c, v)]
                            for i in range(lo, hi+1))
            points = section['positions']
            wall = [corner, end] if start == 1 else [start, corner]
            wall_a, wall_b = (points[index] for index in wall)
            direction = unit(sub(wall_b, wall_a))
            physical_error = max(math.sqrt(max(0., dot(sub(points[i],wall_a), sub(points[i],wall_a))-dot(sub(points[i],wall_a),direction)**2))
                                 for i in range(wall[0],wall[1]+1))
            fillets.append(dict(stations=[start, corner, end], turn_degrees=math.degrees(turn),
                                collar_wall_lengths=[lu, lv], radius_trim=trim, radius_fits=trim < min(lu, lv),
                                chart_straightness_error=deviation, physical_3d_wall_chord_error=physical_error))
        report['sections'].append(dict(name=section['name'], projected_relief=[p[1] for p in coordinates],
                                       requested_floor_scale=0.5/floor, fillets=fillets, hits=hits))
    (output/'report.json').write_text(json.dumps(report, indent=2)+'\n')
    print(output/'report.json')


if __name__ == '__main__':
    main()
