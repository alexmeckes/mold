#!/usr/bin/env python3
"""Independent finite-grid measurements against an authored Hermite rib runout.

Both inputs are evaluated meshes in the same flat XY frame. A changed target
shape is intentional: the old linear cap is also measured against the new target.
This is neither a limit-surface bound nor a proof of continuous smoothness.
"""
import math

from profile_transition_metrics import DEFAULT_REGIONS, height_at, rms, triangles


def hermite(t, start_slope, end_slope):
    """Unit depth from the full-height root (t=0) to the zero-height tip (t=1)."""
    return (2*t**3 - 3*t**2 + 1
            + (t**3 - 2*t**2 + t)*start_slope
            + (t**3 - t**2)*end_slope)


def normal(a, b, c, d, dx, dy):
    zx, zy = ((b-a)+(d-c))/(2*dx), ((c-a)+(d-b))/(2*dy)
    length = math.sqrt(1 + zx*zx + zy*zy)
    return (-zx/length, -zy/length, 1/length)


def angle(a, b):
    cross = (a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0])
    return math.atan2(math.sqrt(sum(v*v for v in cross)), sum(x*y for x, y in zip(a, b)))


def measure(mesh, region, target):
    nx, ny = region['nx'], region['ny']
    dx = (region['x_max']-region['x_min'])/(nx-1)
    dy = (region['y_max']-region['y_min'])/(ny-1)
    xs = [region['x_min']+i*dx for i in range(nx)]
    ys = [region['y_min']+j*dy for j in range(ny)]
    local = [tri for tri in triangles(mesh)
             if max(p[0] for p in tri) >= xs[0] and min(p[0] for p in tri) <= xs[-1]
             and max(p[1] for p in tri) >= ys[0] and min(p[1] for p in tri) <= ys[-1]]
    actual = [[height_at(local, x, y) for x in xs] for y in ys]
    expected = [[target(x, y) for x in xs] for y in ys]
    errors = [a-b for ar, br in zip(actual, expected) for a, b in zip(ar, br)]

    def normals(grid):
        return [[normal(grid[j][i], grid[j][i+1], grid[j+1][i], grid[j+1][i+1], dx, dy)
                 for i in range(nx-1)] for j in range(ny-1)]

    actual_normals, expected_normals = normals(actual), normals(expected)
    normal_errors = [angle(a, b) for ar, br in zip(actual_normals, expected_normals) for a, b in zip(ar, br)]
    variations = [angle(n, other)/distance
                  for j, row in enumerate(actual_normals) for i, n in enumerate(row)
                  for other, distance in ((row[i+1] if i+1 < len(row) else None, dx),
                                          (actual_normals[j+1][i] if j+1 < len(actual_normals) else None, dy))
                  if other is not None]
    return dict(samples=nx*ny, height_error_rms=rms(errors), height_error_max=max(map(abs, errors)),
                normal_error_rms_degrees=math.degrees(rms(normal_errors)),
                normal_error_max_degrees=math.degrees(max(normal_errors)),
                finite_normal_variation_rms_radians_per_unit=rms(variations),
                finite_normal_variation_max_radians_per_unit=max(variations))


def compare(baseline, curved, depth=.25, length=.25, start_slope=0., end_slope=0.):
    reports = []
    for region in DEFAULT_REGIONS:
        upper = region['name'].startswith('upper')
        root = -1.875 if upper else -2.875
        direction = 1 if upper else -1
        target = lambda x, y: depth*hermite(direction*(y-root)/length, start_slope, end_slope)
        before, after = measure(baseline, region, target), measure(curved, region, target)
        reports.append(dict(region=region, baseline=before, curved=after,
                            curved_minus_baseline={key:after[key]-before[key] for key in before if key != 'samples'}))
    return dict(metric_version=1, coordinate_frame='authored flat pre-shell XY; no alignment',
                target=dict(kind='Hermite depth fade', depth=depth, length=length,
                            normalized_start_slope=start_slope, normalized_end_slope=end_slope),
                sampling='same inclusive physical XY grids and four-point normal stencils in both meshes and target',
                comparison='both variants measured against the same new curved target, not their respective targets',
                limitations='finite represented triangle samples; intentional shape change; no analytic continuity, shell or bend guarantee',
                regions=reports)
