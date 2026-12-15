"""Bounded axis-line material queries on actual triangular world-space OBJ.

Predicates and depths use exact rationals of represented f64 values. Tolerance
applies only to expected interval endpoints. This checks orientation along the
requested lines, not global intersections or nesting of unprobed shells.
Reported depths are nearest f64 values; unrepresentable interval separation
rejects. Expected comparisons retain exact rational intersection depths.
"""

from collections import defaultdict
from fractions import Fraction
from functools import cmp_to_key
import math

from python_export_checks.mesh_obj_check import MAX_ABS_COORDINATE, ObjCheckError, _check_mesh, read_obj


MAX_PROBES = 32
MAX_BATCHED_PROBES = 1024
MAX_TRIANGLES = 100_000
MAX_PROBE_TRIANGLE_TESTS = 2_000_000
MAX_EXACT_TRIANGLE_TESTS = 20_000
MAX_SECTOR_TESTS = 100_000
MAX_INTERVALS = 4096
MAX_FRACTION_BITS = 16384


def _number(value, label):
    if type(value) not in (int, float):
        raise ValueError(f"{label} must be a finite f64 number")
    try:
        result = float(value)
    except (ValueError, OverflowError):
        raise ValueError(f"{label} must be a finite f64 number") from None
    if not math.isfinite(result) or abs(result) > MAX_ABS_COORDINATE or result != value:
        raise ValueError(f"{label} must be a finite representable f64 within coordinate bounds")
    return result


def validate_material_probes(probes, *, tolerance, require_expected=False):
    """Validate the public query shape before reading a mesh or building a model.

    Returns a normalized copy. Explicit expectations may be empty (wholly void).
    The two `at` coordinates follow XYZ order with the queried axis omitted.
    """
    tolerance = _number(tolerance, "tolerance")
    if tolerance < 0:
        raise ValueError("tolerance must be nonnegative")
    if type(require_expected) is not bool:
        raise ValueError("require_expected must be boolean")
    if not isinstance(probes, dict) or not 1 <= len(probes) <= MAX_PROBES:
        raise ValueError(f"probes must map 1 to {MAX_PROBES} names to probe objects")
    normalized = {}
    interval_count = 0
    for name, probe in probes.items():
        if not isinstance(name, str) or not name or len(name) > 256:
            raise ValueError("probe names must contain 1 to 256 characters")
        if (not isinstance(probe, dict) or set(probe) - {"axis", "at", "expected"}
                or not {"axis", "at"} <= set(probe)):
            raise ValueError(f"probe {name!r} requires axis, at and optional expected only")
        axis = probe["axis"]
        if not isinstance(axis, str) or axis not in ("X", "Y", "Z"):
            raise ValueError(f"probe {name!r} axis must be X, Y or Z")
        at = probe["at"]
        if not isinstance(at, (list, tuple)) or len(at) != 2:
            raise ValueError(f"probe {name!r} at requires two world coordinates")
        item = {"axis": axis, "at": [_number(v, "at coordinate") for v in at]}
        if require_expected and "expected" not in probe:
            raise ValueError(f"probe {name!r} requires explicit expected material intervals")
        if "expected" in probe:
            expected = probe["expected"]
            if not isinstance(expected, (list, tuple)) or len(expected) > MAX_INTERVALS:
                raise ValueError(f"probe {name!r} expected must be a bounded interval list")
            intervals = []
            for interval in expected:
                if not isinstance(interval, (list, tuple)) or len(interval) != 2:
                    raise ValueError("expected intervals require [lower, upper] endpoints")
                lo, hi = (_number(v, "expected endpoint") for v in interval)
                if lo >= hi or (intervals and lo <= intervals[-1][1]):
                    raise ValueError("expected intervals must have positive length and be sorted, disjoint and separated")
                intervals.append([lo, hi])
            interval_count += len(intervals)
            if interval_count > MAX_INTERVALS:
                raise ValueError("expected interval budget exceeded")
            item["expected"] = intervals
        normalized[name] = item
    return normalized


def _bounded(value):
    if max(value.numerator.bit_length(), value.denominator.bit_length()) > MAX_FRACTION_BITS:
        raise ObjCheckError("exact arithmetic numerator/denominator budget exceeded")
    return value


def _orient(a, b, c):
    return _bounded((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]))


def _cross(a, b):
    return _bounded(a[0] * b[1] - a[1] * b[0])


def _angle_order(a, b):
    # Start at +X; no trigonometry or approximate angular classification.
    half_a = a[1] < 0 or (a[1] == 0 and a[0] < 0)
    half_b = b[1] < 0 or (b[1] == 0 and b[0] < 0)
    if half_a != half_b:
        return 1 if half_a else -1
    cross = _cross(a, b)
    return -1 if cross > 0 else 1 if cross < 0 else 0


def _check_fan(hits, point, budget):
    """Require one transverse local sheet, including diagonal/vertex hits.

    Splitting the projected tangent circle at every incident edge ray permits
    an exact one-cover check. Independent coincident sheets have different
    index supports and cannot be mistaken for a shared triangulation edge.
    """
    support = hits[0][1]
    signs = {hit[2] for hit in hits}
    if any(hit[1] != support for hit in hits) or len(signs) != 1:
        raise ObjCheckError("ambiguous coincident or tangent boundary hits")
    if len(support) == 3:
        if len(hits) != 1:
            raise ObjCheckError("coincident independent triangle interiors")
        return
    rays = []
    for _, _, _, vertices, _ in hits:
        for vertex in vertices:
            ray = (vertex[0] - point[0], vertex[1] - point[1])
            if ray != (0, 0):
                rays.append(ray)
    rays.sort(key=cmp_to_key(_angle_order))
    unique = []
    for ray in rays:
        if not unique or _angle_order(unique[-1], ray):
            unique.append(ray)
    if len(unique) < 2:
        raise ObjCheckError("ambiguous projected boundary fan")
    budget["sectors"] += len(unique) * len(hits)
    if budget["sectors"] > MAX_SECTOR_TESTS:
        raise ObjCheckError("boundary fan sector budget exceeded")
    for i, a in enumerate(unique):
        b = unique[(i + 1) % len(unique)]
        cross = _cross(a, b)
        if cross == 0:
            direction = (-a[1], a[0])  # Opposite rays: open semicircle.
        else:
            sign = 1 if cross > 0 else -1
            direction = (sign * (a[0] + b[0]), sign * (a[1] + b[1]))
        covers = 0
        for _, _, _, _, constraints in hits:
            if all(_cross(edge, direction) * sign > 0 for edge, sign in constraints):
                covers += 1
        if covers != 1:
            raise ObjCheckError("ambiguous tangent, folded or overlapping projected boundary fan")


def _line_intervals(positions, triangles, axis, at, budget):
    transverse = [i for i in range(3) if i != axis]
    point = tuple(Fraction(v) for v in at)
    events = defaultdict(list)
    exact_positions = {}
    for triangle in triangles:
        projected_float = [tuple(positions[v][i] for i in transverse) for v in triangle]
        if any(at[i] < min(p[i] for p in projected_float)
               or at[i] > max(p[i] for p in projected_float) for i in range(2)):
            continue
        budget["exact"] += 1
        if budget["exact"] > MAX_EXACT_TRIANGLE_TESTS:
            raise ObjCheckError("exact candidate triangle budget exceeded")
        xyz = []
        for vertex in triangle:
            if vertex not in exact_positions:
                exact_positions[vertex] = tuple(_bounded(Fraction(v)) for v in positions[vertex])
            xyz.append(exact_positions[vertex])
        projected = [tuple(p[i] for i in transverse) for p in xyz]
        a, b, c = projected
        area = _orient(a, b, c)
        if not area:
            edge = next(((p, q) for p, q in ((a, b), (b, c), (c, a)) if p != q), None)
            if edge is None or _orient(*edge, point) == 0:
                raise ObjCheckError("probe lies in a coplanar triangle boundary")
            continue
        sign = 1 if area > 0 else -1
        weights = [_orient(b, c, point), _orient(c, a, point), _orient(a, b, point)]
        if any(weight * sign < 0 for weight in weights):
            continue
        depth = _bounded(sum(w * p[axis] for w, p in zip(weights, xyz)) / area)
        support = tuple(sorted(vertex for vertex, weight in zip(triangle, weights) if weight))
        constraints = []
        for weight, (start, end) in zip(weights, ((b, c), (c, a), (a, b))):
            if not weight:
                constraints.append(((end[0] - start[0], end[1] - start[1]), sign))
        normal_sign = sign * (-1 if axis == 1 else 1)
        events[depth].append((depth, support, normal_sign, projected, constraints))
    intervals = []
    start = None
    for depth, hits in sorted(events.items()):
        _check_fan(hits, point, budget)
        entering = hits[0][2] < 0
        if entering:
            if start is not None:
                raise ObjCheckError("probe boundaries do not alternate proper entry and exit")
            start = depth
        else:
            if start is None:
                raise ObjCheckError("probe exits before entering: inverted or overlapping solid")
            intervals.append((start, depth))
            if len(intervals) > MAX_INTERVALS:
                raise ObjCheckError("actual material interval budget exceeded")
            start = None
    if start is not None:
        raise ObjCheckError("probe has an unmatched material entry")
    return intervals


def _require_positive_volume(positions, triangles):
    """An exact necessary outward-orientation check, not a shell nesting proof.

    Closed triangle chains permit any shared origin. All coordinates are dyadic,
    so the accumulator denominator cannot grow through unrelated prime factors;
    the explicit bit bound also covers numerator growth and cancellation.
    """
    origin = tuple(Fraction(v) for v in positions[triangles[0][0]])
    relative = {}
    volume6 = Fraction(0)
    for triangle in triangles:
        points = []
        for vertex in triangle:
            if vertex not in relative:
                relative[vertex] = tuple(_bounded(Fraction(v) - o)
                                         for v, o in zip(positions[vertex], origin))
            points.append(relative[vertex])
        p, q, r = points
        determinant = _bounded(
            p[0] * (q[1] * r[2] - q[2] * r[1])
            + p[1] * (q[2] * r[0] - q[0] * r[2])
            + p[2] * (q[0] * r[1] - q[1] * r[0]))
        volume6 = _bounded(volume6 + determinant)
    if volume6 <= 0:
        raise ObjCheckError("material queries require positive exact net signed volume")


def check_material_intervals(path, probes, *, tolerance):
    """Return JSON-compatible actual material intervals and expectation results.

    Malformed inputs, invalid closed topology and ambiguous line hits raise
    ValueError. An ordinary expectation mismatch returns ok=False. The input is
    read once and the same parsed triangles receive the SDK topology audit.
    Returned depths are nearest f64; collapsed intervals or gaps reject before
    tolerance comparisons, which use exact rational depths. An exact positive
    net signed volume is required as a necessary outward-orientation condition.
    Inward cavity walls are allowed by proper entry/exit alternation; orientation
    of disconnected shells missed by all probes is not certified.
    """
    probes = validate_material_probes(probes, tolerance=tolerance)
    return _check_normalized_material_intervals(path, probes, tolerance=tolerance)


def check_material_intervals_batched(path, probes, *, tolerance):
    """Check up to 1024 named probes with one shared whole-request work budget.

    Every probe is validated before the OBJ is read. Logical batches retain the
    legacy probe limit, but do not reset triangle, exact-candidate or sector work
    budgets. All probe evidence is returned, including later-batch mismatches;
    malformed input, ambiguous geometry and exhausted budgets raise ValueError.
    """
    if not isinstance(probes, dict) or not 1 <= len(probes) <= MAX_BATCHED_PROBES:
        raise ValueError(f"probes must map 1 to {MAX_BATCHED_PROBES} names to probe objects")
    items = list(probes.items())
    normalized = {}
    batches = []
    expected_count = 0
    for start in range(0, len(items), MAX_PROBES):
        batch = validate_material_probes(dict(items[start:start + MAX_PROBES]),
                                         tolerance=tolerance)
        expected_count += sum(len(probe.get("expected", [])) for probe in batch.values())
        if expected_count > MAX_INTERVALS:
            raise ValueError("expected interval budget exceeded")
        normalized.update(batch)
        batches.append({"index": len(batches), "probe_names": list(batch),
                        "probe_count": len(batch)})
    report = _check_normalized_material_intervals(path, normalized, tolerance=tolerance)
    for batch in batches:
        batch["ok"] = all(report["probes"][name]["ok"] for name in batch["probe_names"])
    report.update(batch_size=MAX_PROBES, batch_count=len(batches),
                  probe_count=len(normalized), batches=batches)
    return report


def _check_normalized_material_intervals(path, probes, *, tolerance):
    positions, triangles = read_obj(path)
    if len(triangles) > MAX_TRIANGLES:
        raise ObjCheckError("material query triangle budget exceeded")
    if len(triangles) * len(probes) > MAX_PROBE_TRIANGLE_TESTS:
        raise ObjCheckError("probe/triangle test budget exceeded")
    topology = _check_mesh(positions, triangles)
    if (not topology["ok"] or not topology["topology"]["closed"]
            or not topology["topology"]["consistently_oriented"]):
        raise ObjCheckError("material queries require a closed, consistently oriented, nondegenerate manifold OBJ")
    _require_positive_volume(positions, triangles)
    budget = {"exact": 0, "sectors": 0}
    result = {}
    tolerance_exact = Fraction(tolerance)
    for name, probe in probes.items():
        actual = _line_intervals(positions, triangles, "XYZ".index(probe["axis"]), probe["at"], budget)
        reported = [[float(lo), float(hi)] for lo, hi in actual]
        endpoints = [endpoint for interval in reported for endpoint in interval]
        if any(left >= right for left, right in zip(endpoints, endpoints[1:])):
            raise ObjCheckError("nearest f64 depths collapse a material interval or separating gap")
        item = {"axis": probe["axis"], "at": probe["at"],
                "actual": reported, "ok": True}
        if "expected" in probe:
            expected = probe["expected"]
            item["expected"] = expected
            item["ok"] = (len(actual) == len(expected) and all(
                abs(endpoint - Fraction(wanted)) <= tolerance_exact
                for got, want in zip(actual, expected) for endpoint, wanted in zip(got, want)))
        result[name] = item
    return {"ok": all(item["ok"] for item in result.values()), "tolerance": float(tolerance),
            "probes": result, "self_intersections": "not_checked",
            "orientation": "checked_along_probes_only"}
