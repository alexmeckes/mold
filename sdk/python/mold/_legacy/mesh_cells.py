"""Editable rectilinear cell boundaries using native indexed polygon actions."""
from collections.abc import Mapping
from fractions import Fraction
import math

from .mesh_indexed import (MAX_CORNERS, MAX_FACES, MAX_VERTICES, _scalar,
                          _sequence, indexed_surface)
from .mesh_program import Parameter, ParameterReference

__all__ = ["cell_solid"]
MAX_CELLS = 16384


def _interval(value):
    _scalar(value)
    if isinstance(value, Parameter):
        return value.min, value.max
    if isinstance(value, ParameterReference):
        ends = [float(bound) * float(value.scale) + float(value.offset)
                for bound in (value.parameter.min, value.parameter.max)]
        if not all(math.isfinite(end) for end in ends):
            raise ValueError("Plane bounds must evaluate to finite f64 values")
        return min(ends), max(ends)
    if isinstance(value, Mapping):
        raise ValueError("Plane references require a Parameter object with declared bounds")
    return value, value


def _affine(value):
    if isinstance(value, Parameter):
        return value, 1.0, 0.0
    if isinstance(value, ParameterReference):
        return value.parameter, float(value.scale), float(value.offset)
    return None


def _ordered_affine(left, right):
    """Sufficient full-domain order proof for one owner's equal-scale planes.

    Native evaluation rounds the shared multiplication first. For every such
    product t, exact (t + b) - (t + a) is b - a. Each separately rounded sum
    has error <= half an ulp at its rounded output (including subnormals).
    Monotonicity bounds output magnitudes by the four endpoint sums. Requiring
    the exact offset gap to exceed one maximum output ulp therefore preserves
    strict order over the entire domain, without sampling or cancellation.
    """
    a, b = _affine(left), _affine(right)
    if a is None or b is None:
        return False
    owner, scale, offset = a
    other, other_scale, other_offset = b
    if (owner is not other or scale != other_scale
            or math.copysign(1, scale) != math.copysign(1, other_scale)
            or not offset < other_offset):
        return False
    products = [float(bound) * scale for bound in (owner.min, owner.max)]
    sums = [product + shift for product in products for shift in (offset, other_offset)]
    if not all(math.isfinite(value) for value in products + sums):
        return False
    error_bound = Fraction(math.ulp(max(abs(value) for value in sums)))
    return Fraction(other_offset) - Fraction(offset) > error_bound


def _describe_plane(value):
    affine = _affine(value)
    if affine is None:
        return repr(value)
    owner, scale, offset = affine
    lo, hi = _interval(value)
    return f"{owner.name!r} * {scale!r} + {offset!r} (range {lo!r} to {hi!r})"


def _validate_axes(axes):
    conflicts = []
    for axis_name, axis in zip("XYZ", axes):
        _sequence(axis, "axis planes")
        if not 2 <= len(axis) <= MAX_VERTICES + 1:
            raise ValueError("Each axis requires 2..16385 planes")
        previous = None
        previous_scalar = None
        for index, scalar in enumerate(axis):
            lower, upper = _interval(scalar)
            if (previous is not None and not previous < lower
                    and not _ordered_affine(previous_scalar, scalar)):
                if len(conflicts) < 8:
                    conflicts.append(f"{axis_name}: plane {index-1} {_describe_plane(previous_scalar)} "
                                     f"and plane {index} {_describe_plane(scalar)}")
            previous = upper
            previous_scalar = scalar
    if conflicts:
        raise ValueError(
            "Plane bounds must remain strictly ascending and disjoint throughout the declared "
            "ranges. Conflicting neighbors (up to 8): " + "; ".join(conflicts)
            + ". Represent a shared coordinate with one grid plane. In box drawings reuse the "
            "same literal or the same parameter, scale and offset wherever operands share that plane."
        )


def cell_solid(x, y, z, cells, *, coordinate_bound=1e6,
               max_rounding_error=1e-5, material=0):
    """Return an indexed_surface action for occupied integer (x,y,z) cells.

    Plane intervals must be strictly disjoint in ascending order over all
    declared parameter bounds, or pass the equal-scale same-owner affine proof. Coordinates are copied without Python evaluation.
    Only exposed outward quads are emitted, sharing exact grid-corner vertices.
    Native validation decides manifoldness, intersections and precision validity.
    """
    axes = (x, y, z)
    _validate_axes(axes)
    if not isinstance(cells, (set, frozenset)):
        _sequence(cells, "cells")
    if not 1 <= len(cells) <= MAX_CELLS:
        raise ValueError("Require 1..16384 occupied cells")
    occupied = set()
    for cell in cells:
        _sequence(cell, "cell")
        if (len(cell) != 3 or any(type(c) is not int or not 0 <= c < len(axis)-1
                                  for c, axis in zip(cell, axes))):
            raise ValueError("Cells require three integer indices within plane bounds")
        key = tuple(cell)
        if key in occupied:
            raise ValueError("Duplicate occupied cell")
        occupied.add(key)
    # Fixed axis/direction order, with winding viewed from outside the solid.
    sides = (
        ("x_min", (-1,0,0), ((0,0,0),(0,0,1),(0,1,1),(0,1,0))),
        ("x_max", (1,0,0), ((1,0,0),(1,1,0),(1,1,1),(1,0,1))),
        ("y_min", (0,-1,0), ((0,0,0),(1,0,0),(1,0,1),(0,0,1))),
        ("y_max", (0,1,0), ((0,1,0),(0,1,1),(1,1,1),(1,1,0))),
        ("z_min", (0,0,-1), ((0,0,0),(0,1,0),(1,1,0),(1,0,0))),
        ("z_max", (0,0,1), ((0,0,1),(1,0,1),(1,1,1),(0,1,1))),
    )
    # Bound topology before allocating position/face arrays. Sparse grid extent
    # never causes a dense grid allocation.
    face_count = sum(tuple(c+d for c,d in zip(cell, delta)) not in occupied
                     for cell in occupied for _, delta, _ in sides)
    if face_count > MAX_FACES or face_count * 4 > MAX_CORNERS:
        raise ValueError("Cell boundary exceeds native face/corner limits")
    corners = set()
    for cell in occupied:
        for _, delta, offsets in sides:
            if tuple(c+d for c,d in zip(cell, delta)) not in occupied:
                for offset in offsets:
                    corners.add(tuple(c+d for c,d in zip(cell, offset)))
                    if len(corners) > MAX_VERTICES:
                        raise ValueError("Cell boundary exceeds native vertex limit")
    ordered = sorted(corners)
    indices = {corner: i for i, corner in enumerate(ordered)}
    positions = [[axes[a][corner[a]] for a in range(3)] for corner in ordered]
    faces, groups = [], {}
    for cell in sorted(occupied):
        for name, delta, offsets in sides:
            if tuple(c+d for c,d in zip(cell, delta)) in occupied:
                continue
            groups.setdefault(name, []).append(len(faces))
            faces.append([indices[tuple(c+d for c,d in zip(cell, offset))]
                          for offset in offsets])
    return indexed_surface(positions, faces, face_groups=groups,
                           coordinate_bound=coordinate_bound,
                           max_rounding_error=max_rounding_error, material=material)
