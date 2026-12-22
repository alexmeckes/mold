"""Independent bounded rectangular-profile extrusion checks; see box-check.md."""
from .mesh_box_check import MAX_BOXES, MIN_LENGTH, _scalar
from .mesh_rust_checks import verify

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
    return verify("extruded_profile", path=path, options={
        "outer": outer, "holes": holes, "axis": axis, "interval": interval,
        "tolerance": tolerance, "grid_panels": grid_panels,
    })
