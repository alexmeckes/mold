"""Bounded sampled triangle surfaces over :class:`mesh_polygon.IndexedMesh`.

Rows advance v, columns advance u. Default winding follows du cross dv; each
ordinary cell uses its lower-left to upper-right diagonal. Native import owns
geometric validation. No welding, resampling, winding repair or caps are added.
"""
from collections.abc import Sequence
import math

from .mesh_polygon import IndexedMesh

__all__ = ["sampled_surface", "profile_surface"]
_MAX_ITEMS = 100000


def _flags(wrap_u, wrap_v, flip):
    if any(type(flag) is not bool for flag in (wrap_u, wrap_v, flip)):
        raise ValueError("wrap_u, wrap_v and flip must be Python bools")


def _count(value, wrap, label):
    if type(value) is not int or not (3 if wrap else 2) <= value <= _MAX_ITEMS:
        raise ValueError(label + " requires 2..100000 samples, or 3..100000 when wrapped")
    return value


def _budget(points, faces):
    if not 1 <= points <= _MAX_ITEMS or not 1 <= faces <= _MAX_ITEMS:
        raise ValueError("Surface exceeds native limits of 100000 points or 100000 triangles")


def _sequence(value, label):
    if not isinstance(value, Sequence) or isinstance(value, (str, bytes, bytearray)):
        raise TypeError(label + " must be a sized sequence (not an iterator)")
    return value


def _finite(value):
    if type(value) not in (int, float):
        return False
    try:
        return math.isfinite(value)
    except OverflowError:
        return False


def _point(value):
    value = _sequence(value, "point")
    if len(value) != 3 or not all(_finite(v) for v in value):
        raise ValueError("Each point requires three finite Python int/float coordinates")
    return tuple(value)


def _domain(value, label):
    value = _sequence(value, label)
    if len(value) != 2 or not all(_finite(v) for v in value):
        raise ValueError(label + " requires two increasing finite numbers")
    lo, hi = value
    if lo >= hi or not _finite(hi - lo):
        raise ValueError(label + " requires a finite positive span")
    return lo, hi


def _mesh(rows, wrap_u, wrap_v, flip):
    points = []
    indices = []
    for row in rows:
        start = len(points)
        points.extend(_point(p) for p in row)
        indices.append(tuple(range(start, len(points))))
    faces = []
    for j in range(len(rows) if wrap_v else len(rows) - 1):
        lower, upper = indices[j], indices[(j + 1) % len(rows)]
        width = max(len(lower), len(upper))
        for i in range(width if wrap_u else width - 1):
            k = (i + 1) % width
            if len(lower) == 1:
                cell = ((lower[0], upper[k], upper[i]),)
            elif len(upper) == 1:
                cell = ((lower[i], lower[k], upper[0]),)
            else:
                a, b, c, d = lower[i], lower[k], upper[k], upper[i]
                cell = ((a, b, c), (a, c, d))
            faces.extend(tuple(reversed(face)) if flip else face for face in cell)
    return IndexedMesh(points, faces)


def sampled_surface(point, *, u_count, v_count, u_range=(0, 1), v_range=(0, 1),
                    wrap_u=False, wrap_v=False, flip=False):
    """Sample ``point(u, v) -> (x, y, z)`` into a regular triangle surface.

    Open domains include both endpoints; wrapped domains omit the upper endpoint
    and connect the last sample to the first using shared indices. u varies
    fastest. Counts and native point/triangle budgets are checked before invoking
    point. Coordinates remain authored Python numbers until native validation.
    For collapsed end rows use profile_surface with an explicit single point.
    """
    _flags(wrap_u, wrap_v, flip)
    u_count = _count(u_count, wrap_u, "u_count")
    v_count = _count(v_count, wrap_v, "v_count")
    _budget(u_count * v_count,
            2 * (u_count if wrap_u else u_count - 1)
            * (v_count if wrap_v else v_count - 1))
    if not callable(point):
        raise TypeError("point must be callable")
    u_lo, u_hi = _domain(u_range, "u_range")
    v_lo, v_hi = _domain(v_range, "v_range")

    def parameter(i, count, lo, hi, wrap):
        # Preserve authored open endpoints, including the sign of a zero.
        if i == 0:
            return lo
        if not wrap and i == count - 1:
            return hi
        return lo + (hi - lo) * (i / (count if wrap else count - 1))

    rows = []
    for j in range(v_count):
        v = parameter(j, v_count, v_lo, v_hi, wrap_v)
        rows.append([_point(point(parameter(i, u_count, u_lo, u_hi, wrap_u), v))
                     for i in range(u_count)])
    return _mesh(rows, wrap_u, wrap_v, flip)


def profile_surface(rows, *, wrap_u=False, wrap_v=False, flip=False):
    """Connect authored rows without resampling or changing correspondence.

    rows and each row must be sized sequences; all regular rows have equal width.
    A single point in the first and/or last row declares a pole fan, only with
    open v. At least one regular row is required. Wrapped u closes every row;
    wrapped v closes the row sequence. Never duplicate a wrapped endpoint.
    Topology budgets are checked from lengths before coordinates are read.
    """
    _flags(wrap_u, wrap_v, flip)
    rows = _sequence(rows, "rows")
    row_count = _count(len(rows), wrap_v, "row count")
    lengths = []
    width = None
    for j in range(row_count):
        row = _sequence(rows[j], "row")
        length = len(row)
        if length == 1:
            if wrap_v or j not in (0, row_count - 1):
                raise ValueError("A pole is allowed only at an open v endpoint")
        else:
            _count(length, wrap_u, "regular row width")
            if width is not None and length != width:
                raise ValueError("All regular rows require equal width")
            width = length
        lengths.append(length)
    if width is None:
        raise ValueError("At least one regular row is required")
    pole_count = lengths.count(1)
    segments_u = width if wrap_u else width - 1
    segments_v = row_count if wrap_v else row_count - 1
    _budget(sum(lengths), segments_u * (2 * segments_v - pole_count))
    return _mesh(rows, wrap_u, wrap_v, flip)
