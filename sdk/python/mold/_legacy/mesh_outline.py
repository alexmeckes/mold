"""Small symmetric and sampled outline authoring over native polygon inputs.

Only authoring syntax is expanded; outputs use existing polygon coordinates.
Geometry validation, parameter replay and output roles remain native.
"""
from collections.abc import Mapping, Sequence
import copy
import math
from itertools import islice

from .mesh_indexed import _number as _literal, _scalar as _validate_scalar
from .mesh_profile import Polygon
from .mesh_program import Parameter, ParameterReference

__all__ = ["mirrored_polygon", "polygon_loop"]


def _scalar(value):
    # Same authored-f64 and bounded-Parameter policy as native indexed surfaces.
    _validate_scalar(value)
    return copy.deepcopy(dict(value)) if isinstance(value, Mapping) else value


def _negate(value):
    if isinstance(value, Parameter):
        return value.ref(scale=-1)
    if isinstance(value, ParameterReference):
        return value.parameter.ref(scale=-value.scale, offset=-value.offset)
    if isinstance(value, Mapping):
        return dict(value, scale=-value.get("scale", 1), offset=-value.get("offset", 0))
    return -value


def mirrored_polygon(chain, *, axis="u"):
    """Close a 2D chain with its reversed reflection about u=0 or v=0.

    ``axis='u'`` negates the first coordinate; ``axis='v'`` the second.
    An endpoint whose reflected coordinate is literal zero is emitted once.
    No other points are merged, and no current parameter values are sampled.
    Chain order determines winding. The native kernel validates simplicity,
    planarity, Scalar bounds and resource limits on build and regeneration.
    """
    if axis not in ("u", "v"):
        raise ValueError("axis must be 'u' or 'v'")
    # Bounded iteration also rejects accidentally infinite point generators.
    points = []
    for point in chain:
        if len(points) >= 64:
            raise ValueError("native profile polygons require 3..64 expanded points")
        try:
            point = tuple(islice(point, 3))
        except TypeError:
            raise ValueError("outline points require two native Scalars") from None
        if len(point) != 2:
            raise ValueError("outline points require two native Scalars")
        points.append(tuple(_scalar(value) for value in point))
    coordinate = 0 if axis == "u" else 1
    reflected = []
    for i in range(len(points) - 1, -1, -1):
        point = points[i]
        value = point[coordinate]
        if i in (0, len(points) - 1) and type(value) in (int, float) and value == 0:
            continue
        mirrored = list(point)
        mirrored[coordinate] = _negate(value)
        reflected.append(tuple(mirrored))
    if not 3 <= len(points) + len(reflected) <= 64:
        raise ValueError("native profile polygons require 3..64 expanded points")
    return Polygon(tuple(points + reflected))


def polygon_loop(radii, *, center=(0, 0), segments=32, clockwise=False,
                 rotation_degrees=0):
    """Sample an unclosed literal XY ellipse as 3..64 polygon vertices.

    Equal positive X/Y radii give a regular polygon. The first vertex is the
    local +X endpoint; rotation turns the entire ellipse counterclockwise about
    center, in degrees. Clockwise winding reverses the remaining vertices while
    retaining that anchor. No tolerance snapping, welding or rounding is applied.
    Inputs must be ordered literal pairs; collapsed Python vertices reject.
    The returned JSON-compatible list fits Polygon, prism outlines and
    plane-capped footprints; native geometry and represented-coordinate guards
    remain authoritative.
    """
    def pair(value, label):
        if not isinstance(value, Sequence) or isinstance(value, (str, bytes, bytearray)):
            raise ValueError(label + " requires an ordered pair of finite literal coordinates")
        try:
            result = tuple(islice(value, 3))
        except TypeError:
            raise ValueError(label + " requires two finite literal coordinates") from None
        if len(result) != 2 or not all(_literal(v) for v in result):
            raise ValueError(label + " requires two finite literal coordinates")
        return result
    rx, ry = pair(radii, "radii")
    cx, cy = pair(center, "center")
    if rx <= 0 or ry <= 0:
        raise ValueError("radii must be positive")
    if type(segments) is not int or not 3 <= segments <= 64:
        raise ValueError("segments must be an integer in 3..64")
    if type(clockwise) is not bool:
        raise ValueError("clockwise must be a bool")
    if not _literal(rotation_degrees):
        raise ValueError("rotation_degrees must be a finite literal")
    rotation = math.radians(rotation_degrees)
    cosine, sine = math.cos(rotation), math.sin(rotation)
    points = []
    for index in range(segments):
        angle = math.tau * index / segments
        x, y = rx * math.cos(angle), ry * math.sin(angle)
        point = [cx + (x * cosine - y * sine), cy + (x * sine + y * cosine)]
        if not all(_literal(v) for v in point):
            raise ValueError("generated polygon coordinates must remain finite")
        points.append(point)
    if len(set(map(tuple, points))) != segments:
        raise ValueError("generated polygon vertices must remain distinct")
    if clockwise:
        points[1:] = reversed(points[1:])
    return points
