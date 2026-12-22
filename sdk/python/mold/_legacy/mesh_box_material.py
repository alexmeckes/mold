"""Exact represented box material comparisons, independent of grid subdivision."""
from collections import defaultdict
from copy import deepcopy
import struct

from .mesh_box_check import _expected, _expected_difference
from .mesh_dimension_policy import _resolve_dimensions


def _boundary_signature(rectangles):
    """Canonical finite differences of oriented planar rectangle indicators.

    Each rectangle contributes four signed corner events. Adjacent subdivisions
    cancel exactly, leaving the same map for the same oriented material boundary.
    Coordinates are represented binary32 values; no tolerance, area arithmetic,
    cross-product grid or triangulation correspondence is involved.
    """
    events = defaultdict(int)
    for axis, sign, plane, _, ((u0, u1), (v0, v1)) in rectangles:
        for u, v, weight in ((u0, v0, 1), (u1, v0, -1),
                             (u0, v1, -1), (u1, v1, 1)):
            events[axis, plane, u, v] += sign * weight
    return {key: value for key, value in events.items() if value}


def _represented_box_material(target, *, target_values=None):
    """Resolve an audited box drawing, then derive its binary32 material boundary.

    The caller retains the original f64 target and independent quality checks.
    This additional comparison uses the native Scalar operation order followed
    by the ordinary geometry's binary32 conversion, including interior planes.
    Existing independent box budgets and boundary guards still apply per state.
    """
    kind = target['kind']
    if kind not in ('box_union', 'box_difference'):
        raise ValueError('Represented box material requires a box drawing')
    geometry = {'boxes'} | ({'cutters'} if kind == 'box_difference' else set())
    arguments = {key: deepcopy(target[key]) for key in geometry}

    def native_affines(node):
        if isinstance(node, dict):
            if 'parameter' in node:
                # Drawing construction emits both fields even when omitted by
                # the author: native evaluation is (value * scale) + offset.
                node.setdefault('scale', 1)
                node.setdefault('offset', 0)
            else:
                for value in node.values():
                    native_affines(value)
        elif isinstance(node, list):
            for value in node:
                native_affines(value)

    native_affines(arguments)
    _resolve_dimensions(arguments, geometry, target.get('dimensions', {}), target_values)
    for boxes in arguments.values():
        for box in boxes:
            for side in ('min', 'max'):
                try:
                    box[side] = [struct.unpack('=f', struct.pack('=f', float(value)))[0]
                                 for value in box[side]]
                except (OverflowError, struct.error):
                    raise ValueError('Box coordinate exceeds represented f32 range') from None
    rectangles, _ = (_expected(arguments['boxes']) if kind == 'box_union' else
                     _expected_difference(arguments['boxes'], arguments['cutters']))
    return _boundary_signature(rectangles)


def _require_box_material_change(target, new_values):
    if _represented_box_material(target) == _represented_box_material(target, target_values=new_values):
        raise ValueError('Dimension edit leaves represented box material unchanged')
