"""Bounded independent triangle-OBJ/axis-aligned box union and difference audits.

Coordinates are native Z-up metres. See box-check.md for the sampled guarantee.
"""
from collections import defaultdict
from itertools import product
import math

from .mesh_rust_checks import verify


MAX_BOXES = 128
MAX_GRID_CELLS = 100_000
MAX_OCCUPANCY_VISITS = 1_000_000
MAX_RECTANGLES = 4096
MAX_VERTICES = 8192
MAX_TRIANGLES = 8192
MAX_DISTANCE_PAIRS = 2_000_000
MAX_ABS_COORDINATE = 1e30
MIN_LENGTH = 1e-30


def _scalar(value):
    # Compare magnitude before float conversion: even enormous Python ints fail
    # predictably, without OverflowError or unintended coordinate rounding.
    return (type(value) in (int, float) and abs(value) <= MAX_ABS_COORDINATE
            and math.isfinite(value) and float(value) == value)


def _component_count(nodes, adjacency):
    remaining = set(nodes)
    count = 0
    while remaining:
        seed = remaining.pop()
        count += 1
        pending = [seed]
        while pending:
            for other in adjacency[pending.pop()]:
                if other in remaining:
                    remaining.remove(other)
                    pending.append(other)
    return count


def _rect_corners(rect):
    axis, sign, plane, transverse, bounds = rect
    corners = []
    for u,v in ((0,0),(1,0),(1,1),(0,1)):
        p = [plane]*3
        p[transverse[0]], p[transverse[1]] = bounds[0][u], bounds[1][v]
        corners.append(tuple(p))
    # Increasing transverse coordinates give +X, -Y, +Z respectively.
    if sign != (1 if axis % 2 == 0 else -1):
        corners.reverse()
    return corners


def _grid_cage(rectangles):
    vertices, indices, faces = [], {}, []
    for rect in rectangles:
        face = []
        for p in _rect_corners(rect):
            if p not in indices:
                indices[p] = len(vertices)
                vertices.append(p)
            face.append(indices[p])
        faces.append(face)
    return vertices, faces


def _boundary_shells(rectangles):
    """Audit the exact compressed-grid boundary's combinatorial manifoldness."""
    edges, incident = defaultdict(list), defaultdict(set)
    for index,rect in enumerate(rectangles):
        corners = _rect_corners(rect)
        for p in corners:
            incident[p].add(index)
        for a,b in zip(corners, corners[1:]+corners[:1]):
            edges[tuple(sorted((a,b)))].append(index)
    if any(len(uses) != 2 for uses in edges.values()):
        raise ValueError('box union boundary is nonmanifold (edge-only contacts are unsupported)')
    adjacency = defaultdict(set)
    links = defaultdict(lambda: defaultdict(set))
    for (a,b),(i,j) in edges.items():
        adjacency[i].add(j)
        adjacency[j].add(i)
        for vertex in (a,b):
            links[vertex][i].add(j)
            links[vertex][j].add(i)
    if any(_component_count(faces, links[vertex]) != 1 for vertex,faces in incident.items()):
        raise ValueError('box union boundary is nonmanifold (vertex-only contacts are unsupported)')
    return _component_count(range(len(rectangles)), adjacency)


def _validate_boxes(boxes, name):
    if not isinstance(boxes, (list, tuple)) or not 1 <= len(boxes) <= MAX_BOXES:
        raise ValueError(f'{name} requires 1 to 128 axis-aligned boxes')
    for box in boxes:
        if not isinstance(box, dict) or set(box) != {'min', 'max'}:
            raise ValueError('each box requires exactly min and max')
        for key in ('min', 'max'):
            p = box[key]
            if not isinstance(p, (list, tuple)) or len(p) != 3 or not all(_scalar(x) for x in p):
                raise ValueError('box coordinates require finite, losslessly representable XYZ with abs <= 1e30')
        if any(box['min'][i] >= box['max'][i] for i in range(3)):
            raise ValueError('each box min must be strictly less than max on every axis')


def _grid_spans(boxes, kind):
    axes = [sorted({float(box[key][i]) for box in boxes for key in ('min', 'max')}) for i in range(3)]
    if any(b-a < MIN_LENGTH for axis in axes for a,b in zip(axis, axis[1:])):
        raise ValueError('distinct box coordinate planes must be at least 1e-30 metres apart')
    shape = [len(axis)-1 for axis in axes]
    cells = math.prod(shape)
    if cells > MAX_GRID_CELLS:
        raise ValueError(f'box {kind} grid budget exceeded: {cells} > {MAX_GRID_CELLS} cells')
    indices = [{x:i for i,x in enumerate(axis)} for axis in axes]
    spans = [[range(indices[i][box['min'][i]], indices[i][box['max'][i]]) for i in range(3)] for box in boxes]
    visits = sum(math.prod(map(len, span)) for span in spans)
    if visits > MAX_OCCUPANCY_VISITS:
        raise ValueError(f'box occupancy budget exceeded: {visits} > {MAX_OCCUPANCY_VISITS} visits')
    return axes, cells, spans, visits


def _exposed_rectangles(axes, occupied, kind):
    rectangles = []
    for cell in sorted(occupied):
        for axis in range(3):
            transverse = [i for i in range(3) if i != axis]
            for sign in (-1, 1):
                neighbor = list(cell)
                neighbor[axis] += sign
                if tuple(neighbor) in occupied:
                    continue
                if len(rectangles) == MAX_RECTANGLES:
                    raise ValueError(f'box {kind} exposed rectangle budget exceeded: > {MAX_RECTANGLES}')
                plane = axes[axis][cell[axis] + (sign > 0)]
                bounds = [(axes[i][cell[i]], axes[i][cell[i]+1]) for i in transverse]
                rectangles.append((axis, sign, plane, transverse, bounds))
    return rectangles


def _expected(boxes):
    _validate_boxes(boxes, 'boxes')
    axes, cells, spans, visits = _grid_spans(boxes, 'union')
    occupied = set()
    for span in spans:
        occupied.update(product(*span))
    rectangles = _exposed_rectangles(axes, occupied, 'union')
    shells = _boundary_shells(rectangles)
    return rectangles, {'boxes': len(boxes), 'grid_cells': cells, 'occupied_cells': len(occupied),
                        'occupancy_visits': visits, 'exposed_rectangles': len(rectangles),
                        'expected_boundary_shells': shells}


def _expected_difference(boxes, cutters):
    """Derive material cells from authored coordinate intervals, without probes.

    This expectation uses neither the constructor nor exported mesh coordinates.
    Additive and cutter occupancy are separate unions, so overlaps and duplicate
    cutters remove material once. Exterior cutter planes remain in the grid and
    count toward every budget, even when those cutters do not remove material.
    """
    _validate_boxes(boxes, 'boxes')
    _validate_boxes(cutters, 'cutters')
    axes, cells, spans, visits = _grid_spans(list(boxes)+list(cutters), 'difference')
    additive, removed = set(), set()
    for index, span in enumerate(spans):
        (additive if index < len(boxes) else removed).update(product(*span))
    occupied = additive-removed
    if not occupied:
        raise ValueError('box difference must retain positive material volume')
    if occupied == additive:
        raise ValueError('box difference requires effective overall subtraction')
    rectangles = _exposed_rectangles(axes, occupied, 'difference')
    shells = _boundary_shells(rectangles)
    vertices, faces = _grid_cage(rectangles)
    edges = {tuple(sorted((a,b))) for face in faces
             for a,b in zip(face, face[1:]+face[:1])}
    return rectangles, {'boxes': len(boxes), 'cutters': len(cutters),
                        'grid_cells': cells, 'occupied_cells': len(occupied),
                        'removed_cells': len(additive)-len(occupied),
                        'occupancy_visits': visits, 'exposed_rectangles': len(rectangles),
                        'expected_boundary_shells': shells,
                        'expected_euler_characteristic': len(vertices)-len(edges)+len(faces)}


def check_box_union(path, boxes, *, tolerance, grid_panels=False):
    """Audit a triangle OBJ against an independently authored physical box union.

    Invalid expectations/settings and exceeded expectation budgets raise ValueError;
    malformed OBJ raises ObjCheckError. Export defects return a bounded report with
    ok=False. By default this is a finite sampled audit, not a Hausdorff proof.
    grid_panels=True also requires exhaustive correspondence to outward exposed
    grid rectangles, with exactly their corners and two triangles per rectangle.
    """
    return verify("box_union", path=path, options={
        "boxes": boxes, "tolerance": tolerance, "grid_panels": grid_panels,
    })


def check_box_difference(path, boxes, cutters, *, tolerance, grid_panels=False):
    """Audit exported material against independent union(boxes)-union(cutters).

    Cavities use inward-facing boundary shells; through openings and disconnected
    material are supported. Reject nonmanifold boundaries, ineffective subtraction
    and empty material. Default coverage is finite sampled; grid_panels adds exact
    correspondence to each exposed compressed-grid rectangle and its two triangles.
    """
    return verify("box_difference", path=path, options={
        "boxes": boxes, "cutters": cutters, "tolerance": tolerance,
        "grid_panels": grid_panels,
    })
