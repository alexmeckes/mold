"""Author native indexed polygon programs without evaluating their Scalar values.

Local indices address authored arrays. Geometry validation, triangulation, f64
parameter evaluation and checked f32 conversion belong to the native kernel.
"""
from collections.abc import Mapping, Sequence
import copy
import math
import re

from .mesh_program import Parameter, ParameterReference, Program

__all__ = ["Parameter", "Program", "indexed_surface", "ring_solid"]

MAX_VERTICES = 16384
MAX_FACES = 16384
MAX_CORNERS = 65536


def _sequence(value, label):
    if not isinstance(value, Sequence) or isinstance(value, (str, bytes, bytearray)):
        raise ValueError(label + " must be a sized sequence")
    return value


def _number(value):
    if type(value) not in (int, float):
        return False
    try:
        return math.isfinite(value) and float(value) == value
    except OverflowError:
        return False


def _scalar(value):
    if _number(value):
        return
    if isinstance(value, Parameter):
        if (not isinstance(value.name, str) or not value.name
                or not all(_number(x) for x in (value.value, value.min, value.max))
                or not value.min <= value.value <= value.max):
            raise ValueError("Require a named finite Parameter within its bounds")
        return
    if isinstance(value, ParameterReference):
        if not isinstance(value.parameter, Parameter):
            raise ValueError("ParameterReference requires a Parameter")
        _scalar(value.parameter)
        if _number(value.scale) and _number(value.offset):
            return
    if (isinstance(value, Mapping) and set(value) <= {"parameter", "scale", "offset"}
            and isinstance(value.get("parameter"), str) and value["parameter"]
            and _number(value.get("scale", 1)) and _number(value.get("offset", 0))):
        return
    raise ValueError("Require a finite literal, Parameter or native affine Scalar reference")


def _indices(values, size, label, minimum=1):
    _sequence(values, label)
    if not minimum <= len(values) <= size:
        raise ValueError(label + " has an invalid count")
    result = []
    seen = set()
    for index in values:
        if type(index) is not int or not 0 <= index < size or index in seen:
            raise ValueError(label + " requires distinct local integer indices within bounds")
        result.append(index)
        seen.add(index)
    return result


def _groups(groups, size, label):
    if groups is None:
        return {}
    if not isinstance(groups, Mapping) or len(groups) > 64:
        raise ValueError(label + " must be a mapping with at most 64 groups")
    memberships = 0
    for values in groups.values():
        _sequence(values, label)
        memberships += len(values)
        if memberships > 65536:
            raise ValueError("Groups exceed 65536 memberships")
    result = {}
    for name, values in groups.items():
        if not isinstance(name, str) or not re.fullmatch(r"[A-Za-z][A-Za-z0-9_]{0,63}", name):
            raise ValueError("Group names require ASCII letters, digits or underscore, starting with a letter (1..64 characters)")
        result[name] = _indices(values, size, label + "." + name)
    return result


def indexed_surface(positions, faces, *, face_groups=None, vertex_groups=None,
                    coordinate_bound=1e6, max_rounding_error=1e-5, material=0):
    """Return an indexed_surface action for Program.add(name, action).

    Coordinates and precision guards accept native Scalars, including Parameter
    objects. Literal guards are checked here; dynamic guards are checked natively.
    Sized inputs are copied. No positions are computed, welded or reordered.
    """
    _sequence(positions, "positions")
    _sequence(faces, "faces")
    if not 3 <= len(positions) <= MAX_VERTICES or not 1 <= len(faces) <= MAX_FACES:
        raise ValueError("Require 3..16384 positions and 1..16384 faces")
    corners = 0
    for face in faces:
        _sequence(face, "face")
        corners += len(face)
        if not 3 <= len(face) <= 64 or corners > MAX_CORNERS:
            raise ValueError("Require 3..64 corners per face and at most 65536 total corners")
    _scalar(coordinate_bound)
    _scalar(max_rounding_error)
    if _number(coordinate_bound) and coordinate_bound <= 0:
        raise ValueError("coordinate_bound must be positive")
    if _number(max_rounding_error) and max_rounding_error < 0:
        raise ValueError("max_rounding_error must be nonnegative")
    if type(material) is not int or not 0 <= material <= 0xffffffff:
        raise ValueError("material must be a u32 integer")
    points = []
    for point in positions:
        _sequence(point, "position")
        if len(point) != 3:
            raise ValueError("Each position requires three Scalars")
        for value in point:
            _scalar(value)
        points.append(copy.deepcopy(list(point)))
    fg = _groups(face_groups, len(faces), "face_groups")
    vg = _groups(vertex_groups, len(points), "vertex_groups")
    if sum(map(len, fg.values())) + sum(map(len, vg.values())) > 65536:
        raise ValueError("Groups exceed 65536 combined memberships")
    params = {"positions": points,
              "faces": [_indices(face, len(points), "face", 3) for face in faces],
              "face_groups": fg,
              "vertex_groups": vg,
              "coordinate_bound": copy.deepcopy(coordinate_bound),
              "max_rounding_error": copy.deepcopy(max_rounding_error), "material": material}
    return {"kind": "indexed_surface", "params": params}


def ring_solid(rows, *, side_triangles, cap_start=True, cap_end=True,
               coordinate_bound=1e6, max_rounding_error=1e-5, material=0):
    """Connect corresponding ordered 3D rings; return one native indexed action.

    Explicit side_triangles=True chooses diagonal a--c and triangles (a,b,c),
    (a,c,d). False emits planar quads (a,b,c,d). The start cap reverses its
    row and the end cap keeps its row; each cap is one polygon. Ring winding
    must be counterclockwise viewed from the advancing end. No repair occurs.
    """
    _sequence(rows, "rows")
    if any(type(flag) is not bool for flag in (side_triangles, cap_start, cap_end)):
        raise ValueError("side_triangles, cap_start and cap_end must be bools")
    if not 2 <= len(rows) <= 64:
        raise ValueError("Require 2..64 matching rings")
    width = len(_sequence(rows[0], "row"))
    if width < 3 or ((cap_start or cap_end) and width > 64):
        raise ValueError("Each ring requires at least three points; polygon caps permit at most 64")
    for row in rows:
        if len(_sequence(row, "row")) != width:
            raise ValueError("All rings require matching point counts")
    side_count = (len(rows)-1) * width * (2 if side_triangles else 1)
    face_count = side_count + cap_start + cap_end
    corners = (len(rows)-1)*width*(6 if side_triangles else 4) + width*(cap_start+cap_end)
    if len(rows)*width > MAX_VERTICES or face_count > MAX_FACES or corners > MAX_CORNERS:
        raise ValueError("Rings exceed native indexed topology limits")
    positions = [point for row in rows for point in row]
    faces = []
    for row in range(len(rows)-1):
        for column in range(width):
            nxt = (column+1) % width
            a, b = row*width+column, row*width+nxt
            c, d = (row+1)*width+nxt, (row+1)*width+column
            faces.extend(((a,b,c), (a,c,d)) if side_triangles else ((a,b,c,d),))
    face_groups = {"side": list(range(side_count))}
    if cap_start:
        face_groups["start_cap"] = [len(faces)]
        faces.append(tuple(reversed(range(width))))
    if cap_end:
        face_groups["end_cap"] = [len(faces)]
        faces.append(tuple(range((len(rows)-1)*width, len(rows)*width)))
    vertex_groups = {"row_" + str(row): list(range(row*width, (row+1)*width))
                     for row in range(len(rows))}
    return indexed_surface(positions, faces, face_groups=face_groups, vertex_groups=vertex_groups,
                           coordinate_bound=coordinate_bound, max_rounding_error=max_rounding_error,
                           material=material)


def _retained_program(program):
    """Match typed indexed-program wire numbers and omitted empty group defaults."""
    from .mesh_parameter_guard import parameter_value

    def numeric(value):
        if type(value) in (int, float):
            return float(parameter_value(value))
        if isinstance(value, dict):
            return {key: numeric(child) for key, child in value.items()}
        if isinstance(value, list):
            return [numeric(child) for child in value]
        return value

    program = numeric(program)
    for step in program['steps']:
        action = step['action']
        if action['kind'] == 'indexed_surface':
            for field in ('face_groups', 'vertex_groups'):
                if action['params'].get(field) == {}:
                    del action['params'][field]
    return program
