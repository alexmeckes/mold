"""Bounded rectilinear box constructions through native indexed cell boundaries."""
from collections.abc import Mapping

from .mesh_cells import MAX_CELLS, _interval, _validate_axes, cell_solid
from .mesh_indexed import _sequence
from .mesh_program import Parameter, ParameterReference

__all__ = ["box_solid", "box_difference"]
MAX_BOXES = 256
MAX_GRID_CELLS = MAX_CELLS
MAX_OCCUPANCY_WORK = 65536


def _number_key(value):
    # Validation has already established lossless binary64 representability.
    # hex preserves signed zero; there is no decimal rounding or tolerance.
    return float(value).hex()


def _plane_key(value):
    if isinstance(value, Parameter):
        return ("parameter", id(value))
    if isinstance(value, ParameterReference):
        return ("reference", id(value.parameter), _number_key(value.scale),
                _number_key(value.offset))
    return ("literal", _number_key(value))


def box_solid(boxes, *, coordinate_bound=1e6, max_rounding_error=1e-5, material=0):
    """Return one native indexed action for the union of axis-aligned boxes.

    Each box is {'min': [x,y,z], 'max': [x,y,z]} in model units. Planes accept
    finite literals and declared Parameter/affine references. Distinct planes
    must remain strictly ordered over their full declared domains. Authored
    Scalars are retained; no floating-point welding or Boolean clipping occurs.
    """
    return _box_action(boxes, coordinate_bound=coordinate_bound,
                       max_rounding_error=max_rounding_error, material=material)


def box_difference(boxes, cutters, *, coordinate_bound=1e6,
                   max_rounding_error=1e-5, material=0):
    """Return an editable ordinary action for union(boxes) minus union(cutters).

    Stock and cutters use box_solid's exact min/max Scalars and complete-domain
    plane-order proof. Require nonempty stock and cutters, at most 256 boxes
    total, a compressed grid of at most 16384 cells, and at most 65536 summed
    stock/cutter span visits. All authored planes count, including outside cuts.
    At least one occupied stock cell must be removed; individual outside or
    redundant cutters may have no effect when another cutter removes stock.
    Empty results reject through cell_solid; native validation rejects pinches,
    other nonmanifold boundaries, and represented-coordinate precision failures.
    The six directional face groups include both exterior and cut surfaces.
    No coordinates are rounded, welded, clipped or evaluated into literals.
    """
    _sequence(cutters, "cutters")
    if not 1 <= len(cutters) < MAX_BOXES:
        raise ValueError("Require 1..255 cutters and at most 256 boxes total")
    return _box_action(boxes, cutters=cutters, coordinate_bound=coordinate_bound,
                       max_rounding_error=max_rounding_error, material=material)


def _box_action(boxes, *, cutters=None, coordinate_bound, max_rounding_error, material):
    _sequence(boxes, "boxes")
    if not 1 <= len(boxes) <= MAX_BOXES:
        raise ValueError("Require 1..256 boxes")
    stock_count = len(boxes)
    if cutters is not None:
        if stock_count + len(cutters) > MAX_BOXES:
            raise ValueError("Require at most 256 stock boxes and cutters total")
        boxes = list(boxes) + list(cutters)
    planes = [{}, {}, {}]
    declarations = {}
    bounds = []
    for box in boxes:
        if not isinstance(box, Mapping) or set(box) != {"min", "max"}:
            raise ValueError("Each box requires exactly min and max")
        ends = []
        for side in ("min", "max"):
            point = _sequence(box[side], "box " + side)
            if len(point) != 3:
                raise ValueError("Box min/max require three Scalars")
            keys = []
            for axis, value in enumerate(point):
                interval = _interval(value)
                owner = (value if isinstance(value, Parameter) else
                         value.parameter if isinstance(value, ParameterReference) else None)
                if owner is not None:
                    definition = tuple(_number_key(n) for n in
                                       (owner.value, owner.min, owner.max))
                    if owner.name in declarations and declarations[owner.name] != definition:
                        raise ValueError("Conflicting declarations for parameter " + owner.name)
                    declarations[owner.name] = definition
                key = _plane_key(value)
                planes[axis].setdefault(key, (value, interval))
                keys.append(key)
            ends.append(keys)
        bounds.append(ends)
    axes, indices = [], []
    for axis in planes:
        ordered = sorted(axis, key=lambda key: axis[key][1][0])
        axes.append([axis[key][0] for key in ordered])
        indices.append({key: index for index, key in enumerate(ordered)})
    grid_count = 1
    for axis in axes:
        grid_count *= len(axis) - 1
    if grid_count > MAX_GRID_CELLS:
        raise ValueError("Compressed box grid exceeds 16384 cells")
    # Share the complete cell_solid domain/order proof before expanding spans.
    _validate_axes(axes)
    spans = []
    work = 0
    for lower, upper in bounds:
        start = tuple(indices[a][lower[a]] for a in range(3))
        stop = tuple(indices[a][upper[a]] for a in range(3))
        count = 1
        for lo, hi in zip(start, stop):
            if lo >= hi:
                raise ValueError("Box min must remain strictly below max on every axis")
            count *= hi - lo
        work += count
        if work > MAX_OCCUPANCY_WORK:
            raise ValueError("Box occupancy work exceeds 65536 span visits")
        spans.append((start, stop))
    occupied = set()
    stock_cells = None
    for number, (start, stop) in enumerate(spans):
        subtract = cutters is not None and number >= stock_count
        if subtract and stock_cells is None:
            stock_cells = len(occupied)
        for i in range(start[0], stop[0]):
            for j in range(start[1], stop[1]):
                for k in range(start[2], stop[2]):
                    if subtract:
                        occupied.discard((i, j, k))
                    else:
                        occupied.add((i, j, k))
    if cutters is not None and len(occupied) == stock_cells:
        raise ValueError("Cutters must remove at least one occupied stock cell")
    return cell_solid(*axes, occupied, coordinate_bound=coordinate_bound,
                      max_rounding_error=max_rounding_error, material=material)
