"""Independent bounded rectangular-profile extrusion checks; see box-check.md."""
from python_export_checks.mesh_box_check import MAX_BOXES, MIN_LENGTH, _scalar, check_box_union

MAX_HOLES = 16


def profile_boxes(outer, holes, *, axis, interval):
    """Decompose authored rectangular material into exact coordinate-grid boxes.

    Profile coordinates use the two remaining XYZ axes, in increasing order.
    Openings must be strictly internal and pairwise disjoint, including boundaries.
    No coordinates are rounded, merged or inferred from the exported mesh.
    """
    if axis not in ('X', 'Y', 'Z'):
        raise ValueError('profile axis requires X, Y or Z')
    if (not isinstance(interval, (list, tuple)) or len(interval) != 2
            or not all(_scalar(v) for v in interval) or interval[0] >= interval[1]):
        raise ValueError('profile interval requires increasing finite metre coordinates')
    if not isinstance(holes, (list, tuple)) or len(holes) > MAX_HOLES:
        raise ValueError('profile holes requires at most 16 rectangles')
    for rect in [outer, *holes]:
        if not isinstance(rect, dict) or rect.keys() != {'min', 'max'}:
            raise ValueError('profile rectangles require exactly min and max')
        if any(not isinstance(rect[k], (list, tuple)) or len(rect[k]) != 2
               or not all(_scalar(v) for v in rect[k]) for k in ('min', 'max')):
            raise ValueError('profile rectangle coordinates require finite lossless metre pairs')
        if any(rect['min'][a] >= rect['max'][a] for a in range(2)):
            raise ValueError('profile rectangle min must be below max')
    for i, hole in enumerate(holes):
        if any(not (outer['min'][a] < hole['min'][a] < hole['max'][a] < outer['max'][a])
               for a in range(2)):
            raise ValueError('profile holes must be strictly inside outer rectangle')
        for other in holes[:i]:
            if not any(hole['max'][a] < other['min'][a]
                       or other['max'][a] < hole['min'][a] for a in range(2)):
                raise ValueError('profile holes must be disjoint, including boundaries')
    planes = [sorted({rect[k][a] for rect in [outer, *holes] for k in ('min', 'max')})
              for a in range(2)]
    if interval[1]-interval[0] < MIN_LENGTH or any(
            b-a < MIN_LENGTH for ps in planes for a,b in zip(ps, ps[1:])):
        raise ValueError('profile distinct coordinate planes must be at least 1e-30 metres apart')
    extrusion = 'XYZ'.index(axis)
    transverse = [a for a in range(3) if a != extrusion]
    boxes = []
    for u0,u1 in zip(planes[0], planes[0][1:]):
        for v0,v1 in zip(planes[1], planes[1][1:]):
            if any(h['min'][0] <= u0 and u1 <= h['max'][0]
                   and h['min'][1] <= v0 and v1 <= h['max'][1] for h in holes):
                continue
            lo, hi = [None]*3, [None]*3
            lo[extrusion], hi[extrusion] = interval
            lo[transverse[0]], hi[transverse[0]] = u0,u1
            lo[transverse[1]], hi[transverse[1]] = v0,v1
            boxes.append({'min': lo, 'max': hi})
            if len(boxes) > MAX_BOXES:
                raise ValueError('profile material grid exceeds 128 boxes')
    return boxes


def check_extruded_profile(path, outer, holes, *, axis, interval, tolerance,
                           grid_panels=False):
    """Check an independently authored rectangular extrusion with through-holes.

    Exhaustive represented-plane coverage supplements the sampled audit.
    Returns the box-union report with an additional authored-profile descriptor.
    """
    boxes = profile_boxes(outer, holes, axis=axis, interval=interval)
    report = check_box_union(path, boxes, tolerance=tolerance, grid_panels=grid_panels)
    report['profile'] = {'axis': axis, 'interval': list(interval),
                         'holes': len(holes), 'material_boxes': len(boxes)}
    if report['ok']:
        report['coverage'] = _coverage(path, boxes, tolerance=tolerance)
        if not report['coverage']['ok']:
            report['ok'] = False
            report['issues'].append({'code': 'profile_coverage_failed',
                                     'reason': report['coverage']['reason']})
    else:
        report['coverage'] = {'ok': False, 'reason': 'prerequisite_failed'}
    return report


def _area(poly):
    return abs(sum(a[0]*b[1]-a[1]*b[0]
                   for a,b in zip(poly, poly[1:]+poly[:1])))/2 if poly else 0


def _clip(poly, boundary):
    """Exact convex polygon intersection; boundary is counterclockwise."""
    for a,b in zip(boundary, boundary[1:]+boundary[:1]):
        output = []
        def side(p):
            return (b[0]-a[0])*(p[1]-a[1])-(b[1]-a[1])*(p[0]-a[0])
        for p,q in zip(poly, poly[1:]+poly[:1]):
            sp,sq = side(p),side(q)
            if sp >= 0:
                output.append(p)
            if (sp < 0 < sq) or (sq < 0 < sp):
                t = sp/(sp-sq)
                output.append(tuple(p[i]+t*(q[i]-p[i]) for i in range(2)))
            elif sp < 0 and sq == 0:
                output.append(q)
        poly = output
        if not poly:
            break
    return poly


def _coverage(path, boxes, *, tolerance=0):
    from collections import defaultdict
    from fractions import Fraction as F
    from python_export_checks.mesh_box_check import _expected
    from python_export_checks.mesh_obj_check import read_obj
    rectangles, _ = _expected(boxes)
    positions,triangles = read_obj(path)
    authored = [sorted({F(rect[k][a]) for rect in boxes for k in ('min','max')})
                for a in range(3)]
    observed = [set() for _ in range(3)]
    for indices in triangles:
        points = [positions[i] for i in indices]
        axes = [a for a in range(3) if len({p[a] for p in points}) == 1]
        if len(axes) != 1:
            return {'ok': False, 'reason': 'triangle_not_exactly_axis_planar'}
        a = axes[0]
        observed[a].add(F(points[0][a]))
    maps, displacement = [], []
    for authored_axis, observed_axis in zip(authored, observed):
        observed_axis = sorted(observed_axis)
        if len(authored_axis) != len(observed_axis):
            return {'ok': False, 'reason': 'coordinate_plane_count_mismatch'}
        if any(sum(abs(p-q) <= F(tolerance) for q in authored_axis) != 1
               for p in observed_axis) or any(
                sum(abs(p-q) <= F(tolerance) for q in observed_axis) != 1
                for p in authored_axis):
            return {'ok': False, 'reason': 'unmatched_or_ambiguous_coordinate_plane'}
        mapping = dict(zip(authored_axis, observed_axis))
        maps.append(mapping)
        displacement.append(max(abs(p-q) for p,q in mapping.items()))
    if sum(d*d for d in displacement) > F(tolerance)**2:
        return {'ok': False, 'reason': 'coordinate_transport_exceeds_tolerance'}
    expected = defaultdict(list)
    for axis,sign,plane,transverse,bounds in rectangles:
        (u0,u1),(v0,v1) = [[maps[a][F(v)] for v in bound]
                            for a,bound in zip(transverse,bounds)]
        expected[(axis,sign,maps[axis][F(plane)])].append(
            [(u0,v0),(u1,v0),(u1,v1),(u0,v1)])
    actual = defaultdict(list)
    for indices in triangles:
        points = [positions[i] for i in indices]
        axes = [a for a in range(3) if len({p[a] for p in points}) == 1]
        if len(axes) != 1:
            return {'ok': False, 'reason': 'triangle_not_exactly_axis_planar'}
        axis = axes[0]
        transverse = [a for a in range(3) if a != axis]
        poly = [tuple(F(p[a]) for a in transverse) for p in points]
        cross = ((poly[1][0]-poly[0][0])*(poly[2][1]-poly[0][1])
                 -(poly[1][1]-poly[0][1])*(poly[2][0]-poly[0][0]))
        sign = (1 if cross > 0 else -1)*(1 if axis != 1 else -1)
        if cross < 0:
            poly.reverse()
        actual[(axis,sign,F(points[0][axis]))].append(poly)
    work = sum(len(ps)*len(expected.get(key, [])) + len(ps)*(len(ps)-1)//2
               for key,ps in actual.items())
    if work > 2_000_000:
        return {'ok': False, 'reason': 'coverage_pair_budget_exceeded'}
    for key,polys in actual.items():
        rects = expected.get(key, [])
        for i,poly in enumerate(polys):
            if sum(_area(_clip(poly, r)) for r in rects) != _area(poly):
                return {'ok': False, 'reason': 'triangle_spans_void_or_wrong_plane'}
            if any(_area(_clip(poly, other)) > 0 for other in polys[:i]):
                return {'ok': False, 'reason': 'overlapping_triangle_coverage'}
    for key,rects in expected.items():
        if sum(map(_area, actual.get(key, []))) != sum(map(_area, rects)):
            return {'ok': False, 'reason': 'incomplete_surface_coverage'}
    return {'ok': True, 'policy': 'exact_represented_planar_area_coverage_v1',
            'pairs': work, 'transport_max_axis_displacement': [float(d) for d in displacement],
            'transport_policy': 'sorted_axis_plane_bijection_v1'}
