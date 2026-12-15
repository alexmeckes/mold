"""Bounded finite correspondence probes for ordinary native sampled surfaces.

This inspection is opt-in. It establishes neither a global Hausdorff distance nor
an analytic curvature bound. It never executes Python expression text.
"""
import math
import struct

_MAX_NODES, _MAX_DEPTH = 256, 32
_MAX_FACES, _MAX_PROBES, _MAX_WORK = 32768, 229376, 16000000
_WEIGHTS = ((1., 0., 0.), (0., 1., 0.), (0., 0., 1.),
            (.5, .5, 0.), (0., .5, .5), (.5, 0., .5), (1/3, 1/3, 1/3))


def _require(condition, message):
    if not condition:
        raise ValueError("Field check: " + message)


def _number(value):
    _require(type(value) in (int, float), "expected finite f64")
    try:
        result = float(value)
    except OverflowError:
        result = math.inf
    _require(math.isfinite(result) and (type(value) is float or result == value),
             "expected lossless finite f64")
    return result


def _id(value):
    _require(type(value) is int and 0 < value <= 2**64-1, "expected native u64 entity ID")
    return value


def _vector(value, size):
    _require(type(value) is list and len(value) == size, "invalid coordinate vector")
    return tuple(_number(x) for x in value)


def _f32(value):
    try:
        return struct.unpack("f", struct.pack("f", value))[0]
    except (OverflowError, struct.error) as error:
        raise ValueError("Field check: invalid native f32 coordinate") from error


def _cycle(triangle):
    return min(triangle[i:] + triangle[:i] for i in range(3))


def check_field(snapshot, *, max_error=None):
    """Inspect seven uniform barycentric probes per actual represented triangle.

    Return JSON-safe error/normal summaries; raise ValueError on unsupported,
    ambiguous or invalid data, exceeded work policy or a failed max_error gate.
    max_error is an optional nonnegative finite model-unit Euclidean XYZ bound.
    """
    if max_error is not None:
        max_error = _number(max_error)
        _require(max_error >= 0, "max_error must be nonnegative")
    _require(type(snapshot) is dict, "expected an ordinary inspect snapshot")
    program, mesh = snapshot.get("program"), snapshot.get("mesh")
    _require(type(program) is dict and set(program) == {"version", "parameters", "steps"}
             and type(mesh) is dict, "ordinary stored program required")
    _require(program.get("version") == 1 and type(program.get("version")) is int,
             "unsupported program version")
    steps, parameters = program.get("steps"), program.get("parameters")
    _require(type(steps) is list and len(steps) == 1 and type(steps[0]) is dict,
             "exactly one sampled_surface step required")
    step = steps[0]
    _require(set(step) == {"name", "action"}, "invalid native program step")
    name, action = step.get("name"), step.get("action")
    _require(type(name) is str and 0 < len(name) <= 128 and type(action) is dict
             and set(action) == {"kind", "params"} and action["kind"] == "sampled_surface",
             "ordinary sampled_surface action required")
    _require(type(parameters) is dict and len(parameters) <= 64, "invalid parameter declarations")
    values = {}
    for key, declaration in parameters.items():
        _require(type(key) is str and 0 < len(key) <= 128 and type(declaration) is dict
                 and set(declaration) == {"value", "min", "max"}, "invalid named parameter")
        val, lo, hi = (_number(declaration[k]) for k in ("value", "min", "max"))
        _require(lo <= val <= hi, "parameter outside declared range")
        values[key] = val

    def scalar(value):
        if type(value) is not dict:
            return _number(value)
        _require({"parameter"} <= set(value) <= {"parameter", "scale", "offset"},
                 "unsupported Scalar")
        key = value["parameter"]
        _require(type(key) is str and key in values, "unknown Scalar parameter")
        return _number(values[key] * _number(value.get("scale", 1)) + _number(value.get("offset", 0)))

    params = action["params"]
    _require(type(params) is dict and set(params) == {"u", "v", "position", "orientation",
             "coordinate_bound", "max_rounding_error", "material"}, "invalid sampled_surface params")
    domains = []
    for axis in ("u", "v"):
        d = params[axis]
        _require(type(d) is dict and set(d) == {"range", "segments", "periodic"}, "invalid domain")
        _require(type(d["range"]) is list and len(d["range"]) == 2, "invalid domain range")
        lo, hi = map(scalar, d["range"])
        n, periodic = d["segments"], d["periodic"]
        _require(type(periodic) is bool and type(n) is int and (3 if periodic else 1) <= n <= 256,
                 "invalid domain segments/periodicity")
        _require(lo < hi and math.isfinite(hi-lo), "finite increasing domain required")
        domains.append((lo, hi, n, periodic))
    bound, rounding = scalar(params["coordinate_bound"]), scalar(params["max_rounding_error"])
    _require(bound > 0 and rounding >= 0, "invalid precision bounds")
    orientation, material = params["orientation"], params["material"]
    _require(orientation in ("u_cross_v", "v_cross_u") and type(material) is int
             and 0 <= material <= 2**32-1, "invalid orientation/material")
    position = params["position"]
    _require(type(position) is list and len(position) == 3, "three native expressions required")
    nodes = 0

    def compile_expr(e, depth=1):
        nonlocal nodes
        nodes += 1
        _require(nodes <= _MAX_NODES and depth <= _MAX_DEPTH, "expression node/depth policy exceeded")
        _require(type(e) is dict, "invalid native expression")
        op = e.get("op")
        if op in ("u", "v"):
            _require(set(e) == {"op"}, "invalid coordinate expression")
            return (op,)
        if op == "scalar":
            _require(set(e) == {"op", "value"}, "invalid scalar expression")
            return (op, scalar(e["value"]))
        if op in ("add", "sub", "mul", "div"):
            _require(set(e) == {"op", "left", "right"}, "invalid binary expression")
            return (op, compile_expr(e["left"], depth+1), compile_expr(e["right"], depth+1))
        _require(op in ("sin", "cos", "exp") and set(e) == {"op", "arg"}, "unknown native expression")
        return (op, compile_expr(e["arg"], depth+1))

    expressions = [compile_expr(e) for e in position]

    def evaluate(e, u, v):
        op = e[0]
        if op == "u":
            return u
        if op == "v":
            return v
        if op == "scalar":
            return e[1]
        a = evaluate(e[1], u, v)
        if op in ("sin", "cos", "exp"):
            result = {"sin": math.sin, "cos": math.cos, "exp": math.exp}[op](a)
        else:
            b = evaluate(e[2], u, v)
            if op == "add":
                result = a+b
            elif op == "sub":
                result = a-b
            elif op == "mul":
                result = a*b
            else:
                _require(b != 0, "division by zero at probe")
                result = a/b
        _require(math.isfinite(result), "nonfinite expression at probe")
        return result

    nu, nv = domains[0][2], domains[1][2]
    periodic_u, periodic_v = domains[0][3], domains[1][3]
    cols, rows = nu + (not periodic_u), nv + (not periodic_v)
    face_count, vertex_count = 2*nu*nv, cols*rows
    probes = face_count * len(_WEIGHTS)
    _require((nu+1)*(nv+1) <= 16384 and (nu+1)*(nv+1)*nodes <= 2000000,
             "native sample/work policy exceeded")
    _require(face_count <= _MAX_FACES and probes <= _MAX_PROBES and probes*nodes <= _MAX_WORK,
             "finite probe/work policy exceeded; no coarser fallback")
    faces, vertices = mesh.get("face_details"), mesh.get("vertex_details")
    _require(type(faces) is list and len(faces) == face_count and type(vertices) is dict
             and len(vertices) == vertex_count, "mixed mesh or missing face/vertex details")
    for key, count in (("faces", face_count), ("triangles", face_count), ("vertices", vertex_count)):
        _require(type(mesh.get(key)) is int and mesh[key] == count, "inconsistent mesh counts")
    points = {}
    for key, point in vertices.items():
        _require(type(key) is str and len(key) <= 20 and key.isascii() and key.isdecimal(), "invalid vertex ID key")
        identity = _id(int(key))
        _require(str(identity) == key, "ambiguous vertex ID")
        q = tuple(_f32(x) for x in _vector(point, 3))
        _require(all(abs(x) <= bound for x in q), "represented position outside precision bounds")
        points[identity] = q

    # Native corner UVs describe the full authored cell, including seam endpoints.
    lattice = [{_f32(i/n): i for i in range(n+1)} for n in (nu, nv)]
    expected = set()
    for j in range(nv):
        for i in range(nu):
            a, b, c, d = (i, j), (i+1, j), (i+1, j+1), (i, j+1)
            for tri in ((a, b, c), (a, c, d)):
                expected.add(_cycle(tri if orientation == "u_cross_v" else (tri[0], tri[2], tri[1])))
    seen_faces, stations, station_ids, seen_triangles = set(), {}, {}, set()
    prepared = []
    for face in faces:
        _require(type(face) is dict, "invalid face detail")
        identity = _id(face.get("id"))
        ids, uvs = face.get("vertices"), face.get("corner_uvs")
        _require(identity not in seen_faces and type(ids) is list and len(ids) == 3
                 and type(uvs) is list and len(uvs) == 3 and face.get("hole_starts") == []
                 and type(face.get("material")) is int and face["material"] == material,
                 "invalid/duplicate native triangle")
        seen_faces.add(identity)
        _require(len({_id(x) for x in ids}) == 3 and all(x in points for x in ids), "invalid face vertex association")
        grid, domain_uvs = [], []
        for vertex, uv in zip(ids, uvs):
            uv = _vector(uv, 2)
            _require(all(0 <= x <= 1 for x in uv), "corner UV outside normalized domain")
            uv = tuple(_f32(x) for x in uv)
            _require(all(x in lattice[k] for k, x in enumerate(uv)), "corner UV is not native normalized lattice provenance")
            ij = tuple(lattice[k][x] for k, x in enumerate(uv))
            grid.append(ij)
            # Recover the native f64 station fraction after validating f32 UV provenance.
            domain_uvs.append((ij[0]/nu, ij[1]/nv))
            station = (ij[0] % cols, ij[1] % rows)
            _require(stations.setdefault(vertex, station) == station
                     and station_ids.setdefault(station, vertex) == vertex, "ambiguous vertex/UV provenance")
        triangle = _cycle(tuple(grid))
        _require(triangle in expected and triangle not in seen_triangles, "non-native triangle/UV association")
        seen_triangles.add(triangle)
        prepared.append((identity, [points[x] for x in ids], domain_uvs))
    _require(len(stations) == vertex_count and seen_triangles == expected, "incomplete native surface")
    outputs = snapshot.get("outputs")
    _require(type(outputs) is dict, "named native outputs required")
    for role, kind, ids in (("faces", "face", seen_faces), ("surface", "face", seen_faces),
                            ("vertices.samples", "vertex", set(points))):
        selection = outputs.get(name + "." + role)
        _require(type(selection) is dict and type(selection.get("entities")) is list
                 and len(selection["entities"]) == len(ids), "missing native output association")
        actual = set()
        for entity in selection["entities"]:
            _require(type(entity) is dict and set(entity) == {"kind", "id"}
                     and entity["kind"] == kind, "invalid native output entity")
            actual.add(_id(entity["id"]))
        _require(actual == ids, "mixed mesh or ambiguous native output association")

    maximum, squared_sum, rms_scale, worst = -1., 0., 0., None
    normal_min, normal_max = [math.inf]*3, [-math.inf]*3
    for identity, triangle, uv in prepared:
        a, b, c = triangle
        ab, ac = [b[k]-a[k] for k in range(3)], [c[k]-a[k] for k in range(3)]
        normal = [ab[1]*ac[2]-ab[2]*ac[1], ab[2]*ac[0]-ab[0]*ac[2], ab[0]*ac[1]-ab[1]*ac[0]]
        length = math.hypot(*normal)
        _require(math.isfinite(length) and length > 0, "degenerate represented triangle")
        for k in range(3):
            normal_min[k] = min(normal_min[k], normal[k]/length)
            normal_max[k] = max(normal_max[k], normal[k]/length)
        for probe, weights in enumerate(_WEIGHTS):
            represented = [sum(weights[i]*triangle[i][k] for i in range(3)) for k in range(3)]
            coords = [sum(weights[i]*uv[i][k] for i in range(3)) for k in range(2)]
            domain_coords = [d[0] if t == 0 else d[1] if t == 1 else d[0]+(d[1]-d[0])*t
                             for t, d in zip(coords, domains)]
            try:
                target = [evaluate(e, *domain_coords) for e in expressions]
            except (OverflowError, ZeroDivisionError) as error:
                raise ValueError("Field check: nonfinite expression at probe") from error
            _require(all(abs(x) <= bound for x in target), "field probe outside authored coordinate bound")
            error = math.hypot(*(represented[k]-target[k] for k in range(3)))
            _require(math.isfinite(error), "nonfinite correspondence error")
            if error > rms_scale:
                squared_sum = 1 + squared_sum*(rms_scale/error)**2
                rms_scale = error
            elif error:
                squared_sum += (error/rms_scale)**2
            if error > maximum:
                maximum, worst = error, {"face": identity, "probe": probe, "uv": coords}
    result = {"kind": "finite_sampled_field_correspondence", "faces": face_count, "probes": probes,
              "probe_policy": "triangle vertices, edge midpoints, centroid (7 uniform barycentric probes)",
              "max_error": maximum, "rms_error": rms_scale*math.sqrt(squared_sum/probes), "worst": worst,
              "oriented_unit_normals": {"min": normal_min, "max": normal_max}}
    if max_error is not None:
        _require(maximum <= max_error, f"sampled XYZ error {maximum:.17g} exceeds max_error {max_error:.17g}")
        result["error_limit"] = max_error
    return result
