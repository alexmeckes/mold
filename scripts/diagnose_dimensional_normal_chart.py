#!/usr/bin/env python3
"""Independent frozen-mouth inverse normal-chart diagnostic, not candidate acceptance.

Enumerates unchanged background triangles and solves p=b(u,v)+h*n(u,v) using
finite-difference Newton steps and pivoted elimination. It calls no kernel solver.
"""
import argparse
import hashlib
import math
from pathlib import Path
from check import ROOT, fresh_output, save
from verify_full_profile_junctions import read
from verify_surface_profiles import source_samples


def linear(matrix, rhs):
    """Solve a three-variable Newton system with partial pivoting.

    A small pivot returns no step; it does not authorize a weaker geometric
    tolerance or an alternate axis. Inputs and operation order stay explicit.
    """
    rows = [list(row) + [value] for (row, value) in zip(matrix, rhs)]
    for column in range(3):
        pivot = max(range(column, 3), key=lambda i: abs(rows[i][column]))
        (rows[column], rows[pivot]) = (rows[pivot], rows[column])
        scale = rows[column][column]
        if abs(scale) < 1e-14:
            return None
        rows[column] = [x / scale for x in rows[column]]
        for i in range(3):
            if i != column:
                scale = rows[i][column]
                rows[i] = [x - scale * y for (x, y) in zip(rows[i], rows[column])]
    return [row[3] for row in rows]


def inverse(point, points, normals):
    """Find one bounded inverse on a single immutable represented triangle.

    The XY projection supplies the seed for these graph-surface fixtures. Newton
    uses normalized barycentric vertex normals and finite-difference columns.
    Fixed seed, iteration, residual, barycentric and depth bounds make this a
    diagnostic solver, not a global root-exclusion or uniqueness certificate.
    """

    def evaluate(q):
        """Evaluate baseline plus signed relief along the interpolated normal."""
        weights = [1 - q[0] - q[1], q[0], q[1]]
        base = [sum((w * p[k] for (w, p) in zip(weights, points))) for k in range(3)]
        normal = [sum((w * n[k] for (w, n) in zip(weights, normals))) for k in range(3)]
        length = math.sqrt(sum((x * x for x in normal)))
        if length <= 1e-12:
            raise ValueError('unresolved normal')
        normal = [x / length for x in normal]
        return ([base[k] + q[2] * normal[k] for k in range(3)], base, normal)
    (a, b, c) = points
    determinant = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    if abs(determinant) < 1e-14:
        return None
    u = ((point[0] - a[0]) * (c[1] - a[1]) - (point[1] - a[1]) * (c[0] - a[0])) / determinant
    v = ((b[0] - a[0]) * (point[1] - a[1]) - (b[1] - a[1]) * (point[0] - a[0])) / determinant
    q = [u, v, 0.0]
    if min(1 - u - v, u, v) < -0.2:
        return None
    try:
        (_, base, n) = evaluate(q)
        q[2] = sum(((p - b) * x for (p, b, x) in zip(point, base, n)))
        for iteration in range(24):
            (actual, base, n) = evaluate(q)
            residual = [p - a for (p, a) in zip(point, actual)]
            error = math.sqrt(sum((x * x for x in residual)))
            if error <= 1e-11:
                if min(1 - q[0] - q[1], q[0], q[1]) < -1e-08 or abs(q[2]) > 1.0:
                    return None
                return dict(
                    base=base, normal=n, signed_relief=q[2], residual=error,
                    iterations=iteration,
                    barycentric=[1 - q[0] - q[1], q[0], q[1]],
                )
            columns = []
            for k in range(3):
                shifted = q.copy()
                shifted[k] += 1e-06
                (values, _, _) = evaluate(shifted)
                columns.append([(x - y) / 1e-06 for (x, y) in zip(values, actual)])
            delta = linear([[columns[j][i] for j in range(3)] for i in range(3)], residual)
            if delta is None:
                return None
            q = [x + y for (x, y) in zip(q, delta)]
            if max(map(abs, q)) > 100.0:
                return None
    except ValueError:
        return None
    return None


def diagnose(background, witnesses):
    """Keep every frozen mouth sample and measure its recovered physical bands.

    Duplicate roots on shared triangles are merged only at the declared baseline
    and relief thresholds. Straightness uses frozen witness axes, independently
    of the kernel chart frame and its separate completeness certificate.
    """
    (triangles, normals) = source_samples(background, lambda p: True)
    sections = []
    for section in witnesses:
        samples = []
        for point in section['positions']:
            solutions = []
            for (index, (ids, points, _)) in enumerate(triangles):
                result = inverse(point, points, [normals[key] for key in ids])
                if result is not None:
                    duplicate = any(
                        math.dist(result['base'], old['base']) < 1e-07
                        and abs(result['signed_relief'] - old['signed_relief']) < 1e-07
                        for old in solutions
                    )
                    if not duplicate:
                        result['triangle'] = index
                        solutions.append(result)
            samples.append(dict(source=point, solutions=solutions, distinct_solution_count=len(solutions)))
        row = dict(name=section['name'], samples=samples)
        if all((sample['distinct_solution_count'] == 1 for sample in samples)):
            (a, b) = section['width_vertices']
            axis = section['frame']['cross_section_axis']
            (first, last) = (samples[a]['solutions'][0]['base'], samples[b]['solutions'][0]['base'])
            row['baseline_virtual_width_on_frozen_axis'] = abs(sum(((last[k] - first[k]) * axis[k] for k in range(3))))
            row['floor_signed_relief'] = samples[section['floor_vertex']]['solutions'][0]['signed_relief']
            recovered = [sample['solutions'][0] for sample in samples]
            row['signed_relief_extrema'] = [
                min(s['signed_relief'] for s in recovered),
                max(s['signed_relief'] for s in recovered),
            ]
            row['source_reconstruction_max'] = max((s['residual'] for s in recovered))
            chart = []
            for hit in recovered:
                transverse = sum(hit['base'][k] * axis[k] for k in range(3))
                chart.append([transverse, hit['signed_relief']])
            row['straightness_on_frozen_axis'] = []
            band_spans = [
                ('left_collar', 1, 2), ('left_wall', 2, 4),
                ('right_wall', 10, 12), ('right_collar', 12, 13),
            ]
            for name, lo, hi in band_spans:
                (a, b) = (chart[lo], chart[hi])
                delta = [b[k] - a[k] for k in range(2)]
                length = math.hypot(*delta)
                residuals = []
                for point in chart[lo:hi + 1]:
                    cross = (point[0] - a[0]) * delta[1] - (point[1] - a[1]) * delta[0]
                    residuals.append(abs(cross) / length)
                row['straightness_on_frozen_axis'].append(dict(
                    band=name, span=[lo, hi],
                    max_orthogonal_residual=max(residuals),
                    station_residuals=residuals,
                ))
        sections.append(row)
    uniquely_solved = sum(
        sample['distinct_solution_count'] == 1
        for section in sections
        for sample in section['samples']
    )
    return dict(
        scope=__doc__,
        solver='independent finite-difference Newton per unchanged triangle; diagnostic only',
        acceptance_claim=False,
        sections=sections,
        required_samples=45,
        uniquely_solved=uniquely_solved,
    )



def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    folder = fresh_output(args.out)
    background_path = ROOT / 'artifacts/surface-topology-transitions/workflow/reference/source/model.mesh.json.gz'
    witness_path = ROOT / 'docs/examples/full-profile-junction-witnesses.json'
    report = diagnose(read(background_path), read(witness_path)['sections'])
    report['completeness_limitation'] = 'one root found from bounded XY seeds per triangle; not a kernel exclusion certificate or general multiple-root proof'
    report['inputs_sha256'] = {}
    for path in (background_path, witness_path):
        report['inputs_sha256'][str(path.relative_to(ROOT))] = hashlib.sha256(path.read_bytes()).hexdigest()
    save(folder / 'report.json', report)
    print(f"{report['uniquely_solved']}/45 unique diagnostic solutions; {folder}/report.json")

if __name__ == '__main__':
    main()
