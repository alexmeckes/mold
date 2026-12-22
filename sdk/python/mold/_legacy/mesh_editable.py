"""Small solids with automatically named ordinary program parameters."""
import math
import sys

from .mesh_indexed import _number, _sequence, ring_solid
from .mesh_program import Parameter, Program

__all__ = ["editable_box", "editable_prism", "editable_loft"]

# Two controls per point or ring. The prism also needs a height.
_MAX_PARAMETERS = 64


def _literal(value, name):
    if not _number(value):
        raise ValueError(f"{name} must be a finite, losslessly representable f64 number")
    return float(value)


def _control(name, value, *, positive=False):
    value = _literal(value, name)
    if positive and value <= 0:
        raise ValueError(f"{name} must be positive")
    lower = math.ulp(0.0) if positive else -sys.float_info.max
    return Parameter(name, value, lower, sys.float_info.max)


def _solid(rows, triangles, coordinate_bound, max_rounding_error, material):
    action = ring_solid(rows, side_triangles=triangles, material=material,
                        coordinate_bound=_literal(coordinate_bound, "coordinate_bound"),
                        max_rounding_error=_literal(max_rounding_error, "max_rounding_error"))
    return Program().add("body", action)


def _extrude(points, height, coordinate_bound, max_rounding_error, material):
    rows = [[(x, y, z) for x, y in points] for z in (0, _control("height", height, positive=True))]
    return _solid(rows, False, coordinate_bound, max_rounding_error, material)


def editable_box(width, depth, height, *, coordinate_bound=1e6, max_rounding_error=1e-5, material=0):
    """Return a width/depth/height Program centered in XY with its base at z=0."""
    w = _control("width", width, positive=True)
    d = _control("depth", depth, positive=True)
    points = [(w.ref(x), d.ref(y)) for x, y in ((-.5, -.5), (.5, -.5), (.5, .5), (-.5, .5))]
    return _extrude(points, height, coordinate_bound, max_rounding_error, material)


def editable_prism(points, height, *, coordinate_bound=1e6, max_rounding_error=1e-5, material=0):
    """Extrude a CCW XY footprint from z=0 with shared x0, y0, ... and height controls."""
    if not 3 <= len(_sequence(points, "points")) <= (_MAX_PARAMETERS - 1) // 2:
        raise ValueError("Require 3..31 footprint points within the 64-parameter budget")
    footprint = []
    for i, point in enumerate(points):
        if len(_sequence(point, "point")) != 2:
            raise ValueError("Each point requires [x, y]")
        x, y = point
        footprint.append((_control(f"x{i}", x), _control(f"y{i}", y)))
    return _extrude(footprint, height, coordinate_bound, max_rounding_error, material)


def editable_loft(rows, *, sides, coordinate_bound=1e6, max_rounding_error=1e-5, material=0):
    """Join increasing [z, center_x, center_y, radius] rows with z0, radius0, ... controls."""
    if not 2 <= len(_sequence(rows, "rows")) <= _MAX_PARAMETERS // 2:
        raise ValueError("Require 2..32 loft rows within the 64-parameter budget")
    if type(sides) is not int or not 3 <= sides <= 64:
        raise ValueError("Require 3..64 sides for polygon caps")
    angles = [math.tau * i / sides for i in range(sides)]
    directions = [(math.cos(a), math.sin(a)) for a in angles]
    rings = []
    previous = -math.inf
    for i, row in enumerate(rows):
        if len(_sequence(row, "row")) != 4:
            raise ValueError("Each row requires [z, center_x, center_y, radius]")
        z, cx, cy, radius = row
        level = _control(f"z{i}", z)
        if level.value <= previous:
            raise ValueError("Loft levels must be strictly increasing")
        previous = level.value
        cx = _literal(cx, f"center_x{i}")
        cy = _literal(cy, f"center_y{i}")
        r = _control(f"radius{i}", radius, positive=True)
        rings.append([(r.ref(x, cx), r.ref(y, cy), level) for x, y in directions])
    return _solid(rings, True, coordinate_bound, max_rounding_error, material)
