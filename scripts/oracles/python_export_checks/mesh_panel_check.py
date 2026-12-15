"""Independent, bounded indexed-cage/triangle correspondence audit. See panel-check.md."""
from collections import Counter
from fractions import Fraction
import math

from python_export_checks.mesh_obj_check import check_obj, read_obj

MAX_VERTICES = 256
MAX_FACES = 256
MAX_CORNERS = 1024
MAX_TRIANGLES = 2048


def simple_prism_checks(outline, height, *, plane="xy", origin=(0, 0, 0), tolerance):
    """Author an independent ``export_checks`` cage for a simple straight prism.

    All coordinates, positive height and tolerance are world metres. Principal
    frames match Plane.xy/xz/yz: positive depth follows +Z/-Y/+X respectively.
    Accept either outline winding, without changing coordinate values. No holes,
    collinear corners, custom frames, parameters or inferred export geometry.
    """
    def number(value):
        return (type(value) in (int, float) and abs(value) <= 1e30
                and math.isfinite(value) and float(value) == value)

    if type(plane) is not str or plane not in ("xy", "xz", "yz"):
        raise ValueError("plane must be 'xy', 'xz' or 'yz'")
    if not number(height) or height <= 0:
        raise ValueError("height must be finite, positive and <= 1e30")
    if not number(tolerance) or tolerance < 0:
        raise ValueError("tolerance must be finite, nonnegative and <= 1e30")
    if not isinstance(origin, (list, tuple)) or len(origin) != 3 or not all(map(number, origin)):
        raise ValueError("origin requires three finite XYZ coordinates with abs <= 1e30")
    if not isinstance(outline, (list, tuple)) or not 3 <= len(outline) <= 64:
        raise ValueError("outline requires 3 to 64 corners")
    if any(not isinstance(p, (list, tuple)) or len(p) != 2 or not all(map(number, p)) for p in outline):
        raise ValueError("outline requires finite UV pairs with abs <= 1e30")
    exact = [tuple(Fraction(x) for x in p) for p in outline]
    if not _simple(exact):
        raise ValueError("outline must be simple with no collinear corners")
    area = sum(a[0]*b[1]-b[0]*a[1] for a,b in zip(exact, exact[1:]+exact[:1]))
    order = list(range(len(outline)))
    if area < 0:
        order.reverse()
    def position(u, v, depth):
        offset = {"xy": (u, v, depth), "xz": (u, -depth, v), "yz": (depth, u, v)}[plane]
        return [origin[i]+offset[i] for i in range(3)]
    vertices = [position(u, v, depth) for depth in (0, height) for u,v in outline]
    if any(not number(x) for p in vertices for x in p):
        raise ValueError("placed coordinates must be finite with abs <= 1e30")
    n = len(outline)
    faces = [list(reversed(order)), [i+n for i in order]]
    faces += [[a, b, b+n, a+n] for a,b in zip(order, order[1:]+order[:1])]
    # Reuse cage guards on the represented authored arithmetic: placement must
    # not collapse or warp a target (e.g. tiny depth at a very large origin).
    for face in faces:
        _frame([vertices[i] for i in face], tolerance)
    return {"panels": {"vertices": vertices, "faces": faces, "tolerance": tolerance}}


def _orient(a, b, c):
    return (b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])


def _on(a, b, p):
    return (_orient(a, b, p) == 0 and all(min(a[i], b[i]) <= p[i] <= max(a[i], b[i]) for i in (0, 1)))


def _intersect(a, b, c, d):
    x, y, z, w = _orient(a,b,c), _orient(a,b,d), _orient(c,d,a), _orient(c,d,b)
    return (x*y < 0 and z*w < 0) or any((_on(a,b,c), _on(a,b,d), _on(c,d,a), _on(c,d,b)))


def _projection(points, drop):
    return [tuple(Fraction(p[i]) for i in range(3) if i != drop) for p in points]


def _simple(points):
    n = len(points)
    for i in range(n):
        if points[i] == points[(i+1)%n]:
            return False
        # Reject collinear corners too: no ambiguous straight boundary subdivision.
        if _orient(points[i-1], points[i], points[(i+1)%n]) == 0:
            return False
        for j in range(i+1, n):
            if j == i+1 or (i == 0 and j == n-1):
                continue
            if _intersect(points[i], points[(i+1)%n], points[j], points[(j+1)%n]):
                return False
    return True


def _frame(points, tolerance):
    exact = [tuple(Fraction(x) for x in p) for p in points]
    origin = exact[0]
    normal = [Fraction(0)] * 3
    for a,b in zip(exact, exact[1:]+exact[:1]):
        a,b = [a[i]-origin[i] for i in range(3)], [b[i]-origin[i] for i in range(3)]
        normal = [normal[i]+a[(i+1)%3]*b[(i+2)%3]-a[(i+2)%3]*b[(i+1)%3] for i in range(3)]
    if not any(normal):
        raise ValueError('degenerate polygon')
    drop = max(range(3), key=lambda i: abs(normal[i]))
    # Scale before converting: avoids overflow and preserves a usable plane normal.
    unit = [float(x/abs(normal[drop])) for x in normal]
    length = math.hypot(*unit)
    unit = [x/length for x in unit]
    if any(abs(math.fsum(float(p[i]-origin[i])*unit[i] for i in range(3))) > tolerance for p in exact):
        raise ValueError('nonplanar polygon beyond tolerance')
    projected = _projection(points, drop)
    if not _simple(projected):
        raise ValueError('non-simple or degenerate polygon')
    area = sum(a[0]*b[1]-b[0]*a[1] for a,b in zip(projected, projected[1:]+projected[:1]))
    return drop, 1 if area > 0 else -1


def check_panels(path, vertices, faces, *, tolerance):
    """Check a triangle OBJ against an oriented indexed cage in world metres.

    Cage indices are zero-based. No welding, rounding, or diagonal prescription.
    Invalid cage/settings raise ValueError; export defects return ok=False.
    """
    if type(tolerance) not in (int, float) or tolerance < 0 or tolerance > 1e30 or not math.isfinite(tolerance) or float(tolerance) != tolerance:
        raise ValueError('tolerance must be finite, nonnegative and <= 1e30')
    if not isinstance(vertices, (list,tuple)) or not 3 <= len(vertices) <= MAX_VERTICES:
        raise ValueError('require 3 to 256 cage vertices')
    for p in vertices:
        if not isinstance(p,(list,tuple)) or len(p) != 3 or any(type(x) not in (int,float) or abs(x)>1e30 or not math.isfinite(x) or float(x) != x for x in p):
            raise ValueError('require finite XYZ coordinates with abs <= 1e30')
    if not isinstance(faces,(list,tuple)) or not 1 <= len(faces) <= MAX_FACES:
        raise ValueError('require 1 to 256 cage faces')
    if any(not isinstance(f,(list,tuple)) or not 3 <= len(f) <= 64 for f in faces) or sum(map(len,faces)) > MAX_CORNERS:
        raise ValueError('require 3 to 64 corners per face and <= 1024 total')
    for f in faces:
        if any(type(i) is not int or not 0 <= i < len(vertices) for i in f) or len(set(f)) != len(f):
            raise ValueError('face indices must be distinct, in-range integers')
    if set(i for f in faces for i in f) != set(range(len(vertices))):
        raise ValueError('cage contains unused vertices')
    frames = [_frame([vertices[i] for i in f], tolerance) for f in faces]
    positions, triangles = read_obj(path)
    issues = []
    def fail(code):
        return {'ok': False, 'issues': [code], 'tolerance': tolerance}
    if len(positions) != len(vertices):
        return fail('vertex_count_mismatch')
    if len(triangles) > MAX_TRIANGLES:
        return fail('triangle_budget_exceeded')
    mapping = []
    for p in positions:
        matches = [i for i,v in enumerate(vertices) if math.dist(p,v) <= tolerance]
        if len(matches) != 1:
            return fail('ambiguous_or_missing_vertex_match')
        mapping.append(matches[0])
    if len(set(mapping)) != len(vertices):
        return fail('vertex_correspondence_not_bijective')
    represented = [None]*len(vertices)
    for p,i in zip(positions,mapping):
        represented[i] = p
    groups = [[] for _ in faces]
    domains = [set(f) for f in faces]
    for t in triangles:
        mapped = tuple(mapping[i] for i in t)
        candidates = [i for i,domain in enumerate(domains) if set(mapped) <= domain]
        if len(candidates) != 1:
            return fail('ambiguous_or_unassigned_triangle')
        groups[candidates[0]].append(mapped)
    projections = {drop: (_projection(vertices, drop), _projection(represented, drop))
                   for drop in {drop for drop, _ in frames}}
    for index,(f,(drop,sign),ts) in enumerate(zip(faces,frames,groups)):
        try:
            # Represented faces must also remain simple and planar within tolerance.
            _frame([represented[i] for i in f], tolerance)
        except ValueError:
            issues.append({'face':index,'code':'invalid_represented_polygon'})
            continue
        authored2, actual2 = projections[drop]
        if not _simple([actual2[i] for i in f]):
            issues.append({'face':index,'code':'invalid_represented_projection'})
            continue
        uses = Counter()
        valid = len(ts) == len(f)-2
        for t in ts:
            a,b,c = t
            valid &= (_orient(authored2[a],authored2[b],authored2[c])*sign > 0 and
                      _orient(actual2[a],actual2[b],actual2[c])*sign > 0)
            uses.update(zip(t,t[1:]+t[:1]))
        boundary = set(zip(f,tuple(f[1:])+tuple(f[:1])))
        for a,b in set(uses) | boundary:
            if (a,b) in boundary:
                valid &= uses[a,b] == 1 and uses[b,a] == 0
            elif (b,a) not in boundary:
                valid &= uses[a,b] == 1 and uses[b,a] == 1
        if not valid:
            issues.append({'face':index,'code':'panel_orientation_or_coverage'})
    topology = check_obj(path)
    return {'ok': not issues and topology['ok'], 'tolerance': tolerance,
            'counts': {'vertices':len(vertices),'faces':len(faces),'triangles':len(triangles)},
            'issues':issues, 'obj':topology}
