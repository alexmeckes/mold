#!/usr/bin/env python3
"""Compare pre-shell, flat profile surfaces on the same physical XY lattice.

Inputs are already evaluated meshes: this utility performs no subdivision or
alignment. It reads represented triangle surfaces (including quad_diagonal),
requires a single height at every sample, and never drops uncovered samples.
Finite normals come from equal physical four-point height stencils, not cage
valence or a topology-dependent energy. Results do not establish limit-surface
smoothness, continuous extrema, or downstream shell/bend quality.
"""
import argparse
import gzip
import hashlib
import json
import math
from pathlib import Path


DEFAULT_REGIONS = [
    dict(name='lower_rib_cap_floor', x_min=-.21875, x_max=.21875,
         y_min=-3.109375, y_max=-2.890625, nx=25, ny=25,
         target_plane=[0., 1., 3.125]),
    dict(name='upper_rib_cap_floor', x_min=-.21875, x_max=.21875,
         y_min=-1.859375, y_max=-1.640625, nx=25, ny=25,
         target_plane=[0., -1., -1.625]),
]


def triangles(mesh):
    """Use represented diagonal policy; reject unsupported polygon conventions."""
    out = []
    for face in mesh['faces'].values():
        if face.get('hole_starts'):
            raise ValueError('metric supports triangle/quad faces without holes')
        points = [tuple(mesh['vertices'][str(v)]) for v in face['vertices']]
        if any(len(p) != 3 or not all(math.isfinite(x) for x in p) for p in points):
            raise ValueError('metric requires finite three-dimensional vertices')
        if len(points) == 3:
            indices = [(0, 1, 2)]
        elif len(points) == 4:
            diagonal = face.get('quad_diagonal')
            if diagonal in (None, 'zero_two'):
                indices = [(0, 1, 2), (0, 2, 3)]
            elif diagonal == 'one_three':
                indices = [(0, 1, 3), (1, 2, 3)]
            else:
                raise ValueError(f'unknown quad diagonal {diagonal!r}')
        else:
            raise ValueError('metric supports only triangle/quad faces')
        out.extend(tuple(points[i] for i in tri) for tri in indices)
    return out


def height_at(tris, x, y, height_tolerance=1e-7):
    """Vertical line intersection, rejecting genuinely layered/folded samples."""
    hits = []
    for a, b, c in tris:
        if x < min(a[0], b[0], c[0])-1e-12 or x > max(a[0], b[0], c[0])+1e-12:
            continue
        if y < min(a[1], b[1], c[1])-1e-12 or y > max(a[1], b[1], c[1])+1e-12:
            continue
        u, v = (b[0]-a[0], b[1]-a[1]), (c[0]-a[0], c[1]-a[1])
        determinant = u[0]*v[1]-u[1]*v[0]
        span = max(abs(t) for t in (*u, *v))
        if abs(determinant) <= 1e-14*span*span:
            continue
        q = (x-a[0], y-a[1])
        s = (q[0]*v[1]-q[1]*v[0])/determinant
        t = (u[0]*q[1]-u[1]*q[0])/determinant
        if min(s, t, 1-s-t) >= -1e-10:
            hits.append(a[2]+s*(b[2]-a[2])+t*(c[2]-a[2]))
    if not hits:
        raise ValueError(f'no represented surface at XY {(x, y)}')
    if max(hits)-min(hits) > height_tolerance:
        raise ValueError(f'multiple surface heights at XY {(x, y)}: {min(hits)}..{max(hits)}')
    # Duplicated edge/diagonal hits agree within the declared tolerance.
    return (max(hits)+min(hits))/2


def rms(values):
    return math.sqrt(sum(v*v for v in values)/len(values))


def statistics(tris, region):
    nx, ny = region['nx'], region['ny']
    if not isinstance(nx, int) or not isinstance(ny, int) or not (3 <= nx <= 257 and 3 <= ny <= 257):
        raise ValueError('each lattice dimension must be an integer in [3,257]')
    bounds = [region[k] for k in ('x_min', 'x_max', 'y_min', 'y_max')]
    plane = region['target_plane']
    if len(plane) != 3 or not all(math.isfinite(x) for x in bounds+list(plane)):
        raise ValueError('region bounds and target plane must be finite')
    xmin, xmax, ymin, ymax = bounds
    if xmin >= xmax or ymin >= ymax:
        raise ValueError('region bounds must have positive extent')
    dx, dy = (xmax-xmin)/(nx-1), (ymax-ymin)/(ny-1)
    local = [t for t in tris if max(p[0] for p in t) >= xmin and min(p[0] for p in t) <= xmax
             and max(p[1] for p in t) >= ymin and min(p[1] for p in t) <= ymax]
    xs, ys = [xmin+i*dx for i in range(nx)], [ymin+j*dy for j in range(ny)]
    heights = [[height_at(local, x, y) for x in xs] for y in ys]
    residuals = [[heights[j][i]-(plane[0]*x+plane[1]*y+plane[2])
                  for i, x in enumerate(xs)] for j, y in enumerate(ys)]
    flat = [v for row in residuals for v in row]
    transverse = [max(row)-min(row) for row in residuals]
    normals = []
    for j in range(ny-1):
        row = []
        for i in range(nx-1):
            zx = ((heights[j][i+1]-heights[j][i])+(heights[j+1][i+1]-heights[j+1][i]))/(2*dx)
            zy = ((heights[j+1][i]-heights[j][i])+(heights[j+1][i+1]-heights[j][i+1]))/(2*dy)
            length = math.sqrt(1+zx*zx+zy*zy)
            row.append((-zx/length, -zy/length, 1/length))
        normals.append(row)
    variation = []
    for j, row in enumerate(normals):
        for i, n in enumerate(row):
            for other, distance in ((row[i+1] if i+1 < len(row) else None, dx),
                                    (normals[j+1][i] if j+1 < len(normals) else None, dy)):
                if other is not None:
                    # atan2 remains accurate for tiny angular differences.
                    cross = (n[1]*other[2]-n[2]*other[1], n[2]*other[0]-n[0]*other[2], n[0]*other[1]-n[1]*other[0])
                    angle = math.atan2(math.sqrt(sum(v*v for v in cross)), sum(a*b for a,b in zip(n,other)))
                    variation.append(angle/distance)
    return dict(samples=nx*ny, height_error_rms=rms(flat), height_error_max=max(map(abs, flat)),
                height_error_mean=sum(flat)/len(flat), transverse_residual_range_rms=rms(transverse),
                transverse_residual_range_max=max(transverse),
                finite_normal_variation_rms_radians_per_unit=rms(variation),
                finite_normal_variation_max_radians_per_unit=max(variation))


def compare_meshes(baseline, refined, regions=None):
    regions = DEFAULT_REGIONS if regions is None else regions
    if not regions or len(regions) > 32:
        raise ValueError('supply one through 32 physical sample regions')
    a, b = triangles(baseline), triangles(refined)
    reports = []
    for region in regions:
        old, new = statistics(a, region), statistics(b, region)
        reports.append(dict(region=region, baseline=old, refined=new,
                            refined_minus_baseline={k:new[k]-old[k] for k in old if k != 'samples'}))
    return dict(metric_version=1, coordinate_frame='authored flat pre-shell XY; no automatic alignment',
                sampling='inclusive uniform physical XY lattice; full coverage required in both meshes',
                height_agreement_tolerance=1e-7,
                barycentric_inclusion_tolerance=1e-10, projected_degeneracy_relative_tolerance=1e-14,
                lattice_dimension_bounds=[3,257], region_count_bounds=[1,32],
                target_plane_convention='z = target_plane[0]*x + target_plane[1]*y + target_plane[2]',
                finite_normal_definition='normalized (-dz/dx,-dz/dy,1) from four equal physical height samples per lattice cell',
                limitations='finite represented-triangle samples; no continuous extrema, analytic limit-surface, shell or bend guarantee; no pass/fail improvement threshold',
                regions=reports)


def read_mesh(path):
    path = Path(path)
    with (gzip.open(path, 'rt') if path.suffix == '.gz' else path.open()) as handle:
        return json.load(handle)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline', required=True, type=Path)
    parser.add_argument('--refined', required=True, type=Path)
    parser.add_argument('--regions', type=Path, help='JSON array overriding the declared receiver cap domains')
    parser.add_argument('--out', type=Path)
    args = parser.parse_args()
    regions = json.loads(args.regions.read_text()) if args.regions else None
    report = compare_meshes(read_mesh(args.baseline), read_mesh(args.refined), regions)
    report['inputs'] = {name:dict(path=str(path), sha256=hashlib.sha256(path.read_bytes()).hexdigest())
                        for name,path in [('baseline',args.baseline),('refined',args.refined)]}
    rendered = json.dumps(report, indent=2, allow_nan=False)+'\n'
    if args.out:
        with args.out.open('x') as handle:
            handle.write(rendered)
    else:
        print(rendered, end='')


if __name__ == '__main__':
    main()
