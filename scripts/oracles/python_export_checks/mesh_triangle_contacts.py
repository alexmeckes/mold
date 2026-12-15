"""Exact, bounded self-contact audit of exported OBJ triangles.

Exactness is with respect to the binary64 coordinates returned by ``read_obj``,
not the unrounded decimal strings in the file. No epsilon, welding, coordinate
rounding, or topology repair is used. Only a common indexed vertex or edge may
be shared by two triangles; coincident triangle interiors are always improper.

Limits are 1,000 triangles, 499,500 inclusive AABB pair tests and 100,000 exact
narrow-phase candidates. The underlying OBJ reader has additional input limits.
Empty surfaces, zero-area triangles and exhausted budgets raise ValueError;
they never produce a passing or partial audit. This audits triangle contact,
not closedness, orientation, containment, or the source modeling document.
"""

from fractions import Fraction

from python_export_checks.mesh_obj_check import read_obj


MAX_TRIANGLES = 1_000
MAX_PAIRS = 499_500
MAX_EXACT_CANDIDATES = 100_000
SAMPLE_LIMIT = 8


def _sub(a, b):
    return tuple(x - y for x, y in zip(a, b))


def _cross(a, b):
    return (a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0])


def _dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def _orient(a, b, p):
    return (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])


def _integer_positions(positions, triangles):
    # All finite binary64 values are dyadic rationals. One common power-of-two
    # denominator gives exact integer predicates, including for subnormal values.
    # read_obj's finite/coordinate bounds also bound the integer bit lengths.
    used = sorted({vertex for triangle in triangles for vertex in triangle})
    ratios = {index: tuple(value.as_integer_ratio() for value in positions[index])
              for index in used}
    denominator = max(d for point in ratios.values() for _, d in point)
    return {index: tuple(n * (denominator // d) for n, d in point)
            for index, point in ratios.items()}


def _section_interval(points, distances, axis):
    """Exact scalar interval where a triangle meets another triangle's plane."""
    values = [point[axis] for point, distance in zip(points, distances) if distance == 0]
    for i, j in ((0, 1), (1, 2), (2, 0)):
        di, dj = distances[i], distances[j]
        if (di < 0 < dj) or (dj < 0 < di):
            values.append(Fraction(points[i][axis] * dj - points[j][axis] * di,
                                   dj - di))
    return (min(values), max(values)) if values else None


def _deduplicate_polygon(points):
    result = []
    for point in points:
        if not result or point != result[-1]:
            result.append(point)
    if len(result) > 1 and result[0] == result[-1]:
        result.pop()
    return result


def _coplanar_intersection(a, b):
    """Clip a triangle by three exact inclusive 2D half planes.

    The resulting convex polygon may degenerate to a segment or point. Keeping
    boundary points is essential: unindexed point and edge touches are defects.
    """
    winding = 1 if _orient(*b) > 0 else -1
    polygon = list(a)
    for i, j in ((0, 1), (1, 2), (2, 0)):
        if not polygon:
            break
        clipped = []
        previous = polygon[-1]
        previous_side = winding * _orient(b[i], b[j], previous)
        for current in polygon:
            current_side = winding * _orient(b[i], b[j], current)
            if (previous_side < 0 <= current_side) or (current_side < 0 <= previous_side):
                t = Fraction(previous_side, previous_side - current_side)
                clipped.append(tuple(p + t * (q - p) for p, q in zip(previous, current)))
            if current_side >= 0:
                clipped.append(current)
            previous, previous_side = current, current_side
        polygon = _deduplicate_polygon(clipped)
    return polygon


def _on_segment(point, a, b):
    return (_orient(a, b, point) == 0
            and all(min(x, y) <= p <= max(x, y) for p, x, y in zip(point, a, b)))


def _coplanar_contact(a, b, normal, common):
    # Dropping a nonzero normal coordinate is injective on the common plane.
    drop = max(range(3), key=lambda axis: abs(normal[axis]))
    project = lambda point: tuple(value for axis, value in enumerate(point) if axis != drop)
    polygon = _coplanar_intersection([project(p) for p in a], [project(p) for p in b])
    if not polygon:
        return None
    area = any(_orient(polygon[0], polygon[1], point) != 0 for point in polygon[2:]) if len(polygon) > 2 else False
    if area:
        return "coplanar_area_overlap"
    if len(common) == 1 and all(point == project(common[0]) for point in polygon):
        return None
    if len(common) == 2 and all(_on_segment(point, *map(project, common)) for point in polygon):
        return None
    return ("improper_segment_contact" if any(point != polygon[0] for point in polygon[1:])
            else "improper_point_contact")


def _contact(a, b, normal_a, normal_b, common):
    distances_b = tuple(_dot(normal_a, _sub(point, a[0])) for point in b)
    if all(value > 0 for value in distances_b) or all(value < 0 for value in distances_b):
        return None
    if all(value == 0 for value in distances_b):
        return _coplanar_contact(a, b, normal_a, common)
    distances_a = tuple(_dot(normal_b, _sub(point, b[0])) for point in a)
    if all(value > 0 for value in distances_a) or all(value < 0 for value in distances_a):
        return None
    direction = _cross(normal_a, normal_b)
    # Parallel distinct planes were rejected by the strict-sided tests above.
    axis = max(range(3), key=lambda axis: abs(direction[axis]))
    interval_a = _section_interval(a, distances_a, axis)
    interval_b = _section_interval(b, distances_b, axis)
    if interval_a is None or interval_b is None:
        return None
    low, high = max(interval_a[0], interval_b[0]), min(interval_a[1], interval_b[1])
    if low > high:
        return None
    if len(common) == 1 and low == high == common[0][axis]:
        return None
    if len(common) == 2 and (min(p[axis] for p in common) <= low
                             and high <= max(p[axis] for p in common)):
        return None
    return "improper_segment_contact" if low < high else "improper_point_contact"


def check_self_intersections(path):
    """Return a JSON-compatible report, or raise ValueError for invalid input.

    ``tested_pairs`` counts inclusive AABB candidates examined by the exact
    narrow phase. ``issue_count`` counts all improper face pairs, once per pair.
    ``issues`` groups these by contact dimension, retaining the first eight
    ``samples`` per kind as pairs of one-based OBJ face indices. All candidates
    are examined even when the retained examples are full. A segment contact
    includes noncoplanar crossings as well as unindexed boundary-edge touches.
    """
    positions, triangles = read_obj(path)
    triangle_count = len(triangles)
    if not 1 <= triangle_count <= MAX_TRIANGLES:
        raise ValueError(f"Triangle contact audit requires 1 to {MAX_TRIANGLES} triangles")
    pair_count = triangle_count * (triangle_count - 1) // 2
    if pair_count > MAX_PAIRS:
        raise ValueError(f"Triangle contact audit exceeds {MAX_PAIRS} pair tests")

    exact = _integer_positions(positions, triangles)
    points = [tuple(exact[index] for index in triangle) for triangle in triangles]
    normals = [_cross(_sub(b, a), _sub(c, a)) for a, b, c in points]
    for face, normal in enumerate(normals, 1):
        if normal == (0, 0, 0):
            raise ValueError(f"Triangle contact audit rejects zero-area face {face}")

    # Finite float ordering gives the exact same inclusive bound comparisons as
    # the represented coordinates. No arithmetic or expansion enters broad phase.
    bounds = [(tuple(min(positions[v][axis] for v in triangle) for axis in range(3)),
               tuple(max(positions[v][axis] for v in triangle) for axis in range(3)))
              for triangle in triangles]
    candidates = []
    for i in range(triangle_count):
        lower_a, upper_a = bounds[i]
        for j in range(i + 1, triangle_count):
            lower_b, upper_b = bounds[j]
            if all(lower_a[axis] <= upper_b[axis] and lower_b[axis] <= upper_a[axis]
                   for axis in range(3)):
                candidates.append((i, j))
                if len(candidates) > MAX_EXACT_CANDIDATES:
                    raise ValueError(f"Triangle contact audit exceeds {MAX_EXACT_CANDIDATES} exact candidates")

    issues = {}
    issue_count = 0
    for i, j in candidates:
        common = [exact[index] for index in sorted(set(triangles[i]) & set(triangles[j]))]
        code = _contact(points[i], points[j], normals[i], normals[j], common)
        if code is not None:
            issue_count += 1
            issue = issues.setdefault(code, {"code": code, "count": 0, "samples": []})
            issue["count"] += 1
            if len(issue["samples"]) < SAMPLE_LIMIT:
                issue["samples"].append([i + 1, j + 1])
    return {"ok": issue_count == 0, "scope": "exported_obj_triangles",
            "triangle_count": triangle_count, "tested_pairs": len(candidates),
            "issue_count": issue_count, "issues": [issues[code] for code in sorted(issues)]}
