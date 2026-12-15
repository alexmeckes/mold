"""Bounded independent triangle-OBJ/axis-aligned box union and difference audits.

Coordinates are native Z-up metres. See box-check.md for the sampled guarantee.
"""
from collections import defaultdict
from fractions import Fraction
from itertools import product
import math

from python_export_checks.mesh_obj_check import check_obj, read_obj
from python_export_checks import mesh_panel_check


MAX_BOXES = 128
MAX_GRID_CELLS = 100_000
MAX_OCCUPANCY_VISITS = 1_000_000
MAX_RECTANGLES = 4096
MAX_VERTICES = 8192
MAX_TRIANGLES = 8192
MAX_DISTANCE_PAIRS = 2_000_000
MAX_ABS_COORDINATE = 1e30
MIN_LENGTH = 1e-30
SAMPLE_LIMIT = 8
GRID_PANEL_SCOPE = 'exposed_grid_rectangle_correspondence'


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


def _rect_samples(rect):
    axis, _, plane, transverse, bounds = rect
    for uv in product(*[(lo, lo+(hi-lo)/2, hi) for lo,hi in bounds]):
        p = [plane]*3
        for i,x in zip(transverse, uv):
            p[i] = x
        yield tuple(p)


def _rect_distance(p, rect):
    axis, _, plane, transverse, bounds = rect
    distances = [p[axis]-plane]
    for i,(lo,hi) in zip(transverse, bounds):
        distances.append(max(lo-p[i], 0, p[i]-hi))
    return math.hypot(*distances)


def _orient_sign(a, b, c):
    left = (b[0]-a[0])*(c[1]-a[1])
    right = (b[1]-a[1])*(c[0]-a[0])
    value = left-right
    if abs(value) > 1e-14*(abs(left)+abs(right)):
        return 1 if value > 0 else -1
    # Only ambiguous floating-point predicates use exact binary-value arithmetic.
    a,b,c = [tuple(Fraction(x) for x in p) for p in (a,b,c)]
    value = (b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])
    return (value > 0)-(value < 0)


def _frame(points):
    a,b,c = points
    u,v = [b[i]-a[i] for i in range(3)], [c[i]-a[i] for i in range(3)]
    lengths = [math.dist(x,y) for x,y in ((a,b),(b,c),(c,a))]
    if min(lengths) < MIN_LENGTH:
        return None
    scale = max(lengths)
    u,v = [x/scale for x in u], [x/scale for x in v]
    normal = [u[(i+1)%3]*v[(i+2)%3]-u[(i+2)%3]*v[(i+1)%3] for i in range(3)]
    length = math.hypot(*normal)
    if length == 0:
        return None
    normal = [x/length for x in normal]
    drop = max(range(3), key=lambda i: abs(normal[i]))
    keep = [i for i in range(3) if i != drop]
    projected = [tuple(p[i] for i in keep) for p in points]
    sign = _orient_sign(*projected)
    if sign == 0:
        return None
    edges = [(p,q,math.dist(p,q)) for p,q in ((a,b),(b,c),(c,a))]
    return points, normal, keep, projected, sign, edges


def _segment_distance(p, a, b, length):
    if p == a or p == b:
        return 0.0
    unit = [(b[i]-a[i])/length for i in range(3)]
    along = max(0.0, min(length, math.fsum((p[i]-a[i])*unit[i] for i in range(3))))
    return math.hypot(*(p[i]-a[i]-along*unit[i] for i in range(3)))


def _triangle_distance(p, frame):
    points, normal, keep, projected, sign, edges = frame
    height = math.fsum((p[i]-points[0][i])*normal[i] for i in range(3))
    q = tuple(p[i]-height*normal[i] for i in keep)
    if all(_orient_sign(a,b,q)*sign >= 0 for a,b in zip(projected, projected[1:]+projected[:1])):
        return abs(height)
    return min(_segment_distance(p,a,b,length) for a,b,length in edges)


def _triangle_samples(points):
    yield from points
    for a,b in zip(points, points[1:]+points[:1]):
        yield tuple(a[i]+(b[i]-a[i])/2 for i in range(3))
    yield tuple(math.fsum(p[i]/3 for p in points) for i in range(3))


def check_box_union(path, boxes, *, tolerance, grid_panels=False):
    """Audit a triangle OBJ against an independently authored physical box union.

    Invalid expectations/settings and exceeded expectation budgets raise ValueError;
    malformed OBJ raises ObjCheckError. Export defects return a bounded report with
    ok=False. By default this is a finite sampled audit, not a Hausdorff proof.
    grid_panels=True also requires exhaustive correspondence to outward exposed
    grid rectangles, with exactly their corners and two triangles per rectangle.
    """
    if not _scalar(tolerance) or tolerance < 0:
        raise ValueError('tolerance requires a finite, nonnegative value <= 1e30')
    if type(grid_panels) is not bool:
        raise ValueError('grid_panels requires a boolean')
    rectangles, counts = _expected(boxes)
    return _check_boundary(path, rectangles, counts, tolerance=tolerance,
                           grid_panels=grid_panels, kind='union')


def check_box_difference(path, boxes, cutters, *, tolerance, grid_panels=False):
    """Audit exported material against independent union(boxes)-union(cutters).

    Cavities use inward-facing boundary shells; through openings and disconnected
    material are supported. Reject nonmanifold boundaries, ineffective subtraction
    and empty material. Default coverage is finite sampled; grid_panels adds exact
    correspondence to each exposed compressed-grid rectangle and its two triangles.
    """
    if not _scalar(tolerance) or tolerance < 0:
        raise ValueError('tolerance requires a finite, nonnegative value <= 1e30')
    if type(grid_panels) is not bool:
        raise ValueError('grid_panels requires a boolean')
    rectangles, counts = _expected_difference(boxes, cutters)
    return _check_boundary(path, rectangles, counts, tolerance=tolerance,
                           grid_panels=grid_panels, kind='difference')


def _check_boundary(path, rectangles, counts, *, tolerance, grid_panels, kind):
    # Union deliberately keeps its complete historical report shape and keys.
    positions, triangles = read_obj(path)
    counts.update(vertices=len(positions), triangles=len(triangles),
                  triangle_samples=7*len(triangles), rectangle_samples=9*len(rectangles))
    pairs = len(triangles)*len(rectangles)*16
    counts['distance_pairs'] = pairs
    report = {'ok': False, 'tolerance': tolerance, 'units': 'metres', 'up_axis': 'Z',
              'policy': 'bidirectional_surface_samples_v1', 'counts': counts, 'issues': [],
              'surface': None, 'obj': None, 'grid_panels': None,
              'limitations': ['finite_samples_not_hausdorff', 'global_self_intersections_not_checked']}
    if grid_panels:
        report['grid_panels'] = {'ok': False, 'status': 'not_run', 'scope': GRID_PANEL_SCOPE,
                                 'issues': [{'code': f'preliminary_box_{kind}_checks_failed'}]}

    def fail(code, **details):
        report['issues'].append({'code': code, **details})
        return report

    if len(positions) > MAX_VERTICES or len(triangles) > MAX_TRIANGLES:
        return fail('obj_budget_exceeded', max_vertices=MAX_VERTICES, max_triangles=MAX_TRIANGLES)
    if any(abs(x) > MAX_ABS_COORDINATE for p in positions for x in p):
        return fail('obj_coordinate_range', max_abs_coordinate=MAX_ABS_COORDINATE)
    if pairs > MAX_DISTANCE_PAIRS:
        return fail('distance_pair_budget_exceeded', limit=MAX_DISTANCE_PAIRS)
    if grid_panels:
        cage_vertices, cage_faces = _grid_cage(rectangles)
        counts.update(grid_panel_vertices=len(cage_vertices), grid_panel_faces=len(cage_faces))
        limits = {'vertices': mesh_panel_check.MAX_VERTICES,
                  'faces': mesh_panel_check.MAX_FACES,
                  'corners': mesh_panel_check.MAX_CORNERS,
                  'triangles': mesh_panel_check.MAX_TRIANGLES}
        if (len(cage_vertices) > limits['vertices'] or len(cage_faces) > limits['faces']
                or 4*len(cage_faces) > limits['corners'] or len(positions) > limits['vertices']
                or len(triangles) > limits['triangles']):
            report['grid_panels'] = {'ok': False, 'status': 'rejected', 'scope': GRID_PANEL_SCOPE,
                                     'issues': [{'code': 'grid_panel_budget_exceeded', 'limits': limits}]}
            return fail('grid_panel_budget_exceeded', limits=limits)
    topology = check_obj(path)
    report['obj'] = topology
    if not topology['ok'] or not topology['topology']['closed'] or not topology['topology']['consistently_oriented']:
        return fail('requires_closed_consistently_oriented_manifold')
    counts['actual_boundary_shells'] = topology['counts']['components']
    if counts['actual_boundary_shells'] != counts['expected_boundary_shells']:
        fail('boundary_shell_count_mismatch', expected=counts['expected_boundary_shells'],
             actual=counts['actual_boundary_shells'])
    if 'expected_euler_characteristic' in counts:
        actual_euler = topology['topology']['euler_characteristic']
        counts['actual_euler_characteristic'] = actual_euler
        if actual_euler != counts['expected_euler_characteristic']:
            fail('euler_characteristic_mismatch', expected=counts['expected_euler_characteristic'],
                 actual=actual_euler)
    frames = [_frame([positions[i] for i in t]) for t in triangles]
    invalid = [i+1 for i,frame in enumerate(frames) if frame is None]
    if invalid:
        return fail('degenerate_or_numerically_unsupported_triangles', count=len(invalid),
                    samples=invalid[:SAMPLE_LIMIT], min_edge_length=MIN_LENGTH)
    actual_bad, orientation_bad, expected_bad = [], [], []
    actual_max = expected_max = 0.0
    for index,frame in enumerate(frames):
        wrong_distance = wrong_orientation = False
        axis = max(range(3), key=lambda i: abs(frame[1][i]))
        for p in _triangle_samples(frame[0]):
            nearest, outward = math.inf, False
            for rect in rectangles:
                distance = _rect_distance(p,rect)
                nearest = min(nearest, distance)
                outward |= (rect[0] == axis and frame[1][axis]*rect[1] > 0
                            and distance <= tolerance)
            actual_max = max(actual_max, nearest)
            wrong_distance |= nearest > tolerance
            # Normals are geometric; supplied OBJ normals are not trusted. Require
            # a nearby exposed rectangle with the same dominant axis and sign.
            wrong_orientation |= not outward
        if wrong_distance:
            actual_bad.append(index+1)
        if wrong_orientation:
            orientation_bad.append(index+1)
    for index,rect in enumerate(rectangles):
        wrong = False
        for p in _rect_samples(rect):
            nearest = min(_triangle_distance(p,frame) for frame in frames)
            expected_max = max(expected_max, nearest)
            wrong |= nearest > tolerance
        if wrong:
            expected_bad.append(index)
    report['surface'] = {f'triangle_to_{kind}_max': actual_max, f'{kind}_to_triangle_max': expected_max,
                         'triangles_off_surface_count': len(actual_bad),
                         'triangles_without_outward_match_count': len(orientation_bad),
                         'uncovered_rectangles_count': len(expected_bad)}
    for code, bad in (('triangles_off_expected_surface', actual_bad),
                      ('triangles_without_outward_match', orientation_bad),
                      ('expected_surface_not_covered', expected_bad)):
        if bad:
            fail(code, count=len(bad), samples=bad[:SAMPLE_LIMIT])
    if grid_panels:
        proof = mesh_panel_check.check_panels(path, cage_vertices, cage_faces, tolerance=tolerance)
        proof.update(status='checked', scope=GRID_PANEL_SCOPE)
        report['grid_panels'] = proof
        if not proof['ok']:
            fail('grid_panel_correspondence_failed')
    report['ok'] = not report['issues']
    return report
