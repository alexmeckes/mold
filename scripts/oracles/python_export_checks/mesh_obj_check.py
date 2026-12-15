"""Bounded, standard-library audits of represented, triangulated world-space OBJ.

No welding, triangulation, coordinate rounding, or global intersection test occurs.
"""

from collections import Counter, defaultdict
import argparse
import json
import math
from pathlib import Path


MAX_BYTES = 32 * 1024 * 1024
MAX_LINE_BYTES = 16 * 1024
MAX_VERTICES = 250_000
MAX_TRIANGLES = 250_000
MAX_ATTRIBUTES = 500_000
MAX_ABS_COORDINATE = 1e90
SAMPLE_LIMIT = 8


class ObjCheckError(ValueError):
    """Unsupported, malformed, nonfinite, or over-budget OBJ input."""


def read_obj(path):
    """Return (positions, triangles), preserving represented floats and indices.

    Positions are XYZ float tuples; triangle indices are zero-based. OBJ indices,
    including UV/normal suffixes, are checked against records seen at that line.
    Raises ObjCheckError with file/line context; never repairs the input.
    """
    path = Path(path)
    positions, triangles = [], []
    attributes = {"vt": 0, "vn": 0}
    total_bytes = 0
    line_number = 0

    def fail(message):
        raise ObjCheckError(f"{path}:{line_number}: {message}")

    def numbers(fields):
        try:
            values = tuple(float(field) for field in fields)
        except (ValueError, OverflowError):
            fail("expected numeric coordinates")
        if any(not math.isfinite(value) or abs(value) > MAX_ABS_COORDINATE for value in values):
            fail(f"coordinates must be finite and abs <= {MAX_ABS_COORDINATE:g}")
        return values

    def index(token, count, kind):
        # Bound integer conversion before handing attacker-sized tokens to int().
        digits = token[1:] if token[:1] in {"+", "-"} else token
        if not digits or len(token) > 12 or not digits.isascii() or not digits.isdigit():
            fail(f"invalid {kind} index {token[:40]!r}")
        value = int(token)
        resolved = value - 1 if value > 0 else count + value
        if value == 0 or not 0 <= resolved < count:
            fail(f"{kind} index {token!r} out of range for {count} preceding records")
        return resolved

    try:
        with path.open("rb") as stream:
            while True:
                raw = stream.readline(MAX_LINE_BYTES + 1)
                if not raw:
                    break
                line_number += 1
                total_bytes += len(raw)
                if len(raw) > MAX_LINE_BYTES:
                    fail(f"line exceeds {MAX_LINE_BYTES} bytes")
                if total_bytes > MAX_BYTES:
                    fail(f"file exceeds {MAX_BYTES} bytes")
                try:
                    fields = raw.decode("utf-8").split("#", 1)[0].split()
                except UnicodeDecodeError:
                    fail("expected UTF-8 text")
                if not fields:
                    continue
                kind, values = fields[0], fields[1:]
                if kind == "v":
                    if len(values) not in (3, 4):
                        fail("v requires XYZ and optional homogeneous weight 1")
                    xyz = numbers(values)
                    if len(xyz) == 4 and xyz[3] != 1:
                        fail("world-coordinate audit requires homogeneous vertex weight 1")
                    positions.append(xyz[:3])
                    if len(positions) > MAX_VERTICES:
                        fail(f"vertex budget exceeded ({MAX_VERTICES})")
                elif kind in attributes:
                    if (kind == "vt" and len(values) not in (1, 2, 3)) or (kind == "vn" and len(values) != 3):
                        fail(f"invalid {kind} coordinate count")
                    numbers(values)
                    attributes[kind] += 1
                    if sum(attributes.values()) > MAX_ATTRIBUTES:
                        fail(f"UV/normal record budget exceeded ({MAX_ATTRIBUTES})")
                elif kind == "f":
                    if len(values) != 3:
                        fail("audit requires already triangulated f records (exactly three corners)")
                    triangle = []
                    for corner in values:
                        parts = corner.split("/")
                        if len(parts) > 3 or not parts[0]:
                            fail(f"invalid face corner {corner[:40]!r}")
                        triangle.append(index(parts[0], len(positions), "vertex"))
                        if len(parts) >= 2 and parts[1]:
                            index(parts[1], attributes["vt"], "texture")
                        if len(parts) == 3 and parts[2]:
                            index(parts[2], attributes["vn"], "normal")
                        if (len(parts) == 2 and not parts[1]) or (len(parts) == 3 and not parts[2]):
                            fail(f"incomplete face corner {corner[:40]!r}")
                    triangles.append(tuple(triangle))
                    if len(triangles) > MAX_TRIANGLES:
                        fail(f"triangle budget exceeded ({MAX_TRIANGLES})")
                elif kind not in {"o", "g", "s", "mtllib", "usemtl"}:
                    fail(f"unsupported OBJ record {kind[:40]!r}; only triangle surfaces are audited")
    except OSError as error:
        raise ObjCheckError(f"{path}: {error}") from error
    return positions, triangles


def _components(nodes, adjacency):
    """Connected node sets, ordered by their lowest index."""
    remaining = set(nodes)
    result = []
    for seed in sorted(nodes):
        if seed not in remaining:
            continue
        remaining.remove(seed)
        component, pending = [], [seed]
        while pending:
            current = pending.pop()
            component.append(current)
            for neighbor in adjacency.get(current, ()):
                if neighbor in remaining:
                    remaining.remove(neighbor)
                    pending.append(neighbor)
        result.append(component)
    return result


def _expected_mismatches(report, expected, prefix=""):
    if not isinstance(expected, dict):
        raise ValueError("expected must be a nested dictionary of exact report values")
    mismatches = []
    for key in expected:
        if not isinstance(key, str) or key not in report or key in {"expected_mismatches", "ok"}:
            raise ValueError(f"unknown or unsupported expected field {prefix + str(key)!r}")
    for key in sorted(expected):
        actual, wanted = report[key], expected[key]
        name = prefix + key
        if isinstance(wanted, dict):
            if not isinstance(actual, dict):
                raise ValueError(f"expected field {name!r} is not an object")
            mismatches.extend(_expected_mismatches(actual, wanted, name + "."))
        elif actual != wanted:
            mismatches.append({"field": name, "expected": wanted, "actual": actual})
    return mismatches


def check_obj(path, *, expected=None):
    """Return a compact JSON-compatible topology/quality report; see obj-check.md.

    Parse failures raise ObjCheckError. Geometric/topological defects and exact
    expected-value mismatches instead return ok=False with bounded witnesses.
    """
    positions, triangles = read_obj(path)
    return _check_mesh(positions, triangles, expected=expected)


def _check_mesh(positions, triangles, *, expected=None):
    """Audit an already parsed mesh without rereading or changing its records."""
    edges, incident = defaultdict(list), defaultdict(list)
    triangle_keys, geometry_keys = set(), set()
    duplicate_triangles, geometric_duplicates, zero_area = [], [], []
    areas = []
    for face, triangle in enumerate(triangles):
        a, b, c = triangle
        for vertex in set(triangle):
            incident[vertex].append(face)
        for start, end in ((a, b), (b, c), (c, a)):
            edges[tuple(sorted((start, end)))].append((face, start, end))
        key = tuple(sorted(triangle))
        geometry_key = tuple(sorted(positions[vertex] for vertex in triangle))
        if key in triangle_keys:
            duplicate_triangles.append(face + 1)
        if geometry_key in geometry_keys:
            geometric_duplicates.append(face + 1)
        triangle_keys.add(key)
        geometry_keys.add(geometry_key)
        p, q, r = (positions[vertex] for vertex in triangle)
        u, v = [q[i] - p[i] for i in range(3)], [r[i] - p[i] for i in range(3)]
        cross = (u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0])
        area = math.hypot(*cross) / 2
        areas.append(area)
        if area == 0:
            zero_area.append(face + 1)

    adjacency = defaultdict(set)
    boundary = defaultdict(set)
    nonmanifold_edges, winding = [], []
    for edge, uses in edges.items():
        if len(uses) > 2 or edge[0] == edge[1]:
            nonmanifold_edges.append(edge)
        if len(uses) == 2 and uses[0][1:] == uses[1][1:]:
            winding.append(edge)
        if len(uses) == 1:
            a, b = edge
            boundary[a].add(b)
            boundary[b].add(a)
        first = uses[0][0]
        for face, _, _ in uses[1:]:
            if face != first:
                adjacency[first].add(face)
                adjacency[face].add(first)

    nonmanifold_vertices = []
    for vertex, faces in incident.items():
        link = defaultdict(list)
        malformed = False
        for face in faces:
            others = [other for other in triangles[face] if other != vertex]
            if len(others) != 2 or others[0] == others[1]:
                malformed = True
                continue
            a, b = others
            link[a].append(b)
            link[b].append(a)
        degrees = [len(neighbors) for neighbors in link.values()]
        boundary_degree = len(boundary.get(vertex, ()))
        connected = len(_components(link, link)) == 1
        cycle = degrees and all(degree == 2 for degree in degrees) and boundary_degree == 0
        chain = degrees.count(1) == 2 and all(degree in (1, 2) for degree in degrees) and boundary_degree == 2
        if malformed or not connected or not (cycle or chain):
            nonmanifold_vertices.append(vertex + 1)

    components = _components(range(len(triangles)), adjacency)
    boundary_components = _components(boundary, boundary)
    boundary_loops = sum(all(len(boundary[v]) == 2 for v in component) for component in boundary_components)
    position_counts = Counter(positions)
    orphan_vertices = [vertex + 1 for vertex in range(len(positions)) if vertex not in incident]
    edge_manifold = not nonmanifold_edges
    vertex_manifold = not nonmanifold_vertices
    oriented = not winding and edge_manifold
    closed = bool(triangles) and not boundary and edge_manifold and vertex_manifold
    signed_volume = None
    if closed and oriented and not zero_area and not geometric_duplicates:
        # A per-component origin improves translation stability; negative inner
        # shells remain negative and contribute to the total signed volume.
        volumes = []
        for component in components:
            origin = positions[triangles[min(component)][0]]
            terms = []
            for face in component:
                p, q, r = ([positions[vertex][axis] - origin[axis] for axis in range(3)] for vertex in triangles[face])
                terms.append((p[0] * (q[1] * r[2] - q[2] * r[1]) + p[1] * (q[2] * r[0] - q[0] * r[2]) + p[2] * (q[0] * r[1] - q[1] * r[0])) / 6)
            volumes.append(math.fsum(terms))
        signed_volume = math.fsum(volumes)

    counts = {
        "vertices": len(positions), "used_vertices": len(incident),
        "edges": len(edges), "triangles": len(triangles), "components": len(components),
        "boundary_edges": sum(len(uses) == 1 for uses in edges.values()),
        "boundary_loops": boundary_loops, "boundary_nonloop_components": len(boundary_components) - boundary_loops,
        "orphan_vertices": len(orphan_vertices), "zero_area_triangles": len(zero_area),
        "duplicate_triangles": len(duplicate_triangles), "geometric_duplicate_triangles": len(geometric_duplicates),
        "duplicate_position_vertices": sum(count - 1 for count in position_counts.values()),
        "nonmanifold_edges": len(nonmanifold_edges), "nonmanifold_vertices": len(nonmanifold_vertices),
        "winding_conflicts": len(winding),
    }
    issues = []
    for code, witnesses in (
        ("nonmanifold_edges", sorted(nonmanifold_edges)), ("nonmanifold_vertices", sorted(nonmanifold_vertices)),
        ("winding_conflicts", sorted(winding)), ("zero_area_triangles", zero_area),
        ("duplicate_triangles", duplicate_triangles), ("geometric_duplicate_triangles", geometric_duplicates),
        ("orphan_vertices", orphan_vertices),
    ):
        if witnesses:
            samples = [[v + 1 for v in edge] for edge in witnesses[:SAMPLE_LIMIT]] if code in {"nonmanifold_edges", "winding_conflicts"} else witnesses[:SAMPLE_LIMIT]
            issues.append({"code": code, "count": len(witnesses), "samples": samples})
    if not triangles:
        issues.append({"code": "empty_surface", "count": 1, "samples": []})
    report = {
        "ok": not issues,
        "counts": counts,
        "topology": {"edge_manifold": edge_manifold, "vertex_manifold": vertex_manifold,
                     "consistently_oriented": oriented, "closed": closed,
                     "euler_characteristic": len(incident) - len(edges) + len(triangles)},
        "bounds": {"min": [min(p[i] for p in positions) for i in range(3)],
                   "max": [max(p[i] for p in positions) for i in range(3)]} if positions else None,
        "area": {"total": math.fsum(areas), "min": min(areas), "max": max(areas)} if areas else None,
        "max_abs_coordinate": max((abs(value) for p in positions for value in p), default=None),
        "signed_volume": signed_volume,
        "self_intersections": "not_checked",
        "issues": issues,
        "expected_mismatches": [],
    }
    if expected is not None:
        report["expected_mismatches"] = _expected_mismatches(report, expected)
        report["ok"] = report["ok"] and not report["expected_mismatches"]
    return report



def check_landmarks(path, points, *, tolerance, cover_all=False):
    """Measure distances from authored landmarks to used OBJ positions in file units.

    With cover_all, also measure from each used OBJ position to the nearest
    landmark. Vertex multiplicity and topology are separate checks.
    """
    def finite_scalar(value):
        return (type(value) in (int, float) and abs(value) <= MAX_ABS_COORDINATE
                and float(value) == value)

    if not finite_scalar(tolerance) or tolerance < 0 or type(cover_all) is not bool:
        raise ValueError("Require finite nonnegative tolerance and boolean cover_all")
    if not isinstance(points, (list, tuple)) or not 1 <= len(points) <= 4096:
        raise ValueError("Provide 1 to 4096 XYZ landmarks")
    for point in points:
        if (not isinstance(point, (list, tuple)) or len(point) != 3
                or not all(finite_scalar(x) for x in point)):
            raise ValueError("Each landmark requires three finite, representable coordinates")
    positions, triangles = read_obj(path)
    used = sorted({index for face in triangles for index in face})
    if not used:
        raise ObjCheckError("Landmark check requires at least one exported triangle")
    if len(used) * len(points) > 8_000_000:
        raise ObjCheckError("Landmark check exceeds eight million vertex/landmark pairs")
    nearest = [math.inf] * len(points)
    worst_vertex = None
    worst_distance = -1.0
    for index in used:
        vertex_min = math.inf
        for i, point in enumerate(points):
            distance = math.dist(positions[index], point)
            if distance < nearest[i]:
                nearest[i] = distance
            if distance < vertex_min:
                vertex_min = distance
        if vertex_min > worst_distance:
            worst_vertex, worst_distance = index, vertex_min
    worst_landmark = max(range(len(points)), key=nearest.__getitem__)
    return {"ok": nearest[worst_landmark] <= tolerance and (not cover_all or worst_distance <= tolerance),
            "tolerance": tolerance, "landmarks": len(points), "used_vertices": len(used),
            "landmark_to_vertex_max": nearest[worst_landmark], "landmark_index": worst_landmark,
            "cover_all": cover_all, "vertex_to_landmark_max": worst_distance,
            "obj_vertex_number": worst_vertex + 1}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", type=Path)
    parser.add_argument("--expected", help="JSON object of exact report expectations")
    args = parser.parse_args()
    try:
        result = check_obj(args.path, expected=json.loads(args.expected) if args.expected else None)
    except (ObjCheckError, ValueError) as error:
        print(json.dumps({"ok": False, "error": str(error)}, sort_keys=True, allow_nan=False))
        return 2
    print(json.dumps(result, sort_keys=True, separators=(",", ":"), allow_nan=False))
    return 0 if result["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
