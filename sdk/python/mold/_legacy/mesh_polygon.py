"""Indexed polygon input and local ordinary edits, using only the native kernel.

Input indices are zero-based Python integers, never persistent entity IDs. Native
OBJ ingestion owns geometry validation and checked f64-to-f32 conversion.
"""
import copy
import math
import tempfile
import uuid
from pathlib import Path

from .mesh_program import ProgramDocument


def _vector(value, length, label):
    result = tuple(value)
    if len(result) != length or any(type(v) not in (int, float) or not math.isfinite(v)
                                    for v in result):
        raise ValueError(label + " must contain finite Python int/float coordinates")
    return result


class IndexedMesh:
    """Snapshot points and polygon rings; no welding, winding repair or triangulation.

    Geometry-only input: no loose edges, holes, UVs, custom normals or materials.
    The native importer supplies its default attributes and validates the result.
    """
    def __init__(self, points, faces):
        self.points = tuple(_vector(p, 3, "point") for p in points)
        self.faces = tuple(tuple(face) for face in faces)
        if not 1 <= len(self.points) <= 100000 or not 1 <= len(self.faces) <= 100000:
            raise ValueError("Require 1..100000 points and 1..100000 faces")
        for face in self.faces:
            if len(face) < 3:
                raise ValueError("Each face requires at least three indices")
            if any(type(i) is not int or not 0 <= i < len(self.points) for i in face):
                raise ValueError("Face indices must be zero-based Python ints within points")
            if len(set(face)) != len(face):
                raise ValueError("A face must not repeat an index, including its closing index")

    def obj(self):
        """Serialize authored numbers losslessly as text; Rust validates polygons."""
        lines = ["v " + " ".join(repr(v) for v in p) for p in self.points]
        lines += ["f " + " ".join(str(i + 1) for i in f) for f in self.faces]
        if any(len(line.encode("utf-8")) > 1024 * 1024 for line in lines):
            raise ValueError("OBJ line exceeds 1 MiB")
        text = "\n".join(lines) + "\n"
        if len(text.encode("utf-8")) > 16 * 1024 * 1024:
            raise ValueError("OBJ input exceeds 16 MiB")
        return text


def vertex_bounds(minimum, maximum, *, count):
    """Inclusive represented-coordinate selection with an exact native count guard."""
    minimum = _vector(minimum, 3, "minimum")
    maximum = _vector(maximum, 3, "maximum")
    if any(lo > hi for lo, hi in zip(minimum, maximum)):
        raise ValueError("minimum must not exceed maximum")
    if type(count) is not int or not 1 <= count <= 100000:
        raise ValueError("Require 1 <= count <= 100000")
    return {"source": {"kind": "query", "query": {"kind": "vertex_bounds",
            "min": minimum, "max": maximum}}, "entity_kind": "vertex",
            "min_count": count, "max_count": count}


class PolygonDocument(ProgramDocument):
    """Ordinary native mesh, sharing save/load/export with ProgramDocument.

    build explicitly replaces the document via import_obj. Local transforms edit
    the existing native mesh atomically, without rebuilding or importing it.
    """
    def build(self, mesh, *, coordinate_bound=1e6, max_rounding_error=1e-5):
        if not isinstance(mesh, IndexedMesh):
            raise TypeError("mesh must be IndexedMesh")
        text = mesh.obj()
        revision = self.client.inspect()["revision"]
        # A temporary file is transport only; native checkpoints are self-contained.
        # Retain it on uncertain delivery so recover() can finish the exact request.
        with tempfile.NamedTemporaryFile(mode="w", suffix=".obj", encoding="utf-8",
                                         delete=False) as source:
            source.write(text)
            path = Path(source.name)
        try:
            return self.client.call({"command": "import_obj", "path": str(path),
                "expected_revision": revision,
                "options": {"units_scale": 1.0, "coordinate_bound": coordinate_bound,
                    "max_rounding_error": max_rounding_error,
                    "triangulate": False, "repair": "reject"}})
        finally:
            if self.client.pending_request is None:
                path.unlink(missing_ok=True)

    def transform(self, target, *, offset=(0, 0, 0),
                  matrix=((1, 0, 0), (0, 1, 0), (0, 0, 1)), goals=()):
        """Transform only a count-checked vertex target in one guarded transaction.

        Matrix acts about the origin, followed by offset. Shared incident faces
        change shape; all resulting geometry must pass native validation. Targets
        re-resolve at publication. Use Client.prepare for preview/commit workflows.
        """
        if target.get("entity_kind") != "vertex":
            raise ValueError("transform requires a native vertex target")
        offset = _vector(offset, 3, "offset")
        matrix = tuple(_vector(row, 3, "matrix row") for row in matrix)
        if len(matrix) != 3:
            raise ValueError("matrix requires three rows")
        return self.client.apply([{"command": "apply_to_target", "target": target,
            "operation": {"kind": "transform", "matrix": matrix, "offset": offset}}],
            goals=goals)

    def transform_bounds(self, minimum, maximum, *, count, **transform):
        """Locally edit vertices in an inclusive box, rejecting unexpected counts."""
        return self.transform(vertex_bounds(minimum, maximum, count=count), **transform)

    def map_vertices(self, fn, *, count=None, coordinate_bound=1e6,
                     max_rounding_error=1e-5, goals=()):
        """Map one represented snapshot to authored XYZ positions atomically.

        fn(x, y, z) returns three finite Python numbers, or None to skip a
        vertex. Skipping requires an exact count of non-None returns. Values are
        sent unchanged to the ordinary kernel's checked f64-to-f32 boundary.
        Any intervening request on this client invalidates the snapshot.
        """
        if not callable(fn):
            raise TypeError("fn must be callable")
        if count is not None and (type(count) is not int or not 0 <= count <= 100000):
            raise ValueError("Require 0 <= count <= 100000")
        for label, value in (("coordinate_bound", coordinate_bound),
                             ("max_rounding_error", max_rounding_error)):
            if type(value) not in (int, float) or not math.isfinite(value) or value < 0:
                raise ValueError(label + " must be finite and nonnegative")
        goals = copy.deepcopy(list(goals))
        generation = []
        source = self.client._call({"command": "inspect"}, on_send=lambda:
            generation.append(self.client._send_generation + 1))
        if not isinstance(source, dict) or not isinstance(source.get("mesh"), dict):
            raise ValueError("inspect must supply a complete ordinary vertex snapshot")
        revision = source.get("revision")
        mesh = source["mesh"]
        vertices = mesh.get("vertex_details")
        if (type(revision) is not int or not 0 <= revision < 2**64
                or not isinstance(vertices, dict)
                or type(mesh.get("vertices")) is not int
                or mesh["vertices"] != len(vertices) or len(vertices) > 100000):
            raise ValueError("inspect must supply a complete ordinary vertex snapshot")
        # Validate every identity and position before invoking user code. Entity
        # keys are decimal u64s, never floats or input-array indices.
        snapshot = []
        for identity, position in vertices.items():
            if (not isinstance(identity, str) or not identity.isascii()
                    or not identity.isdecimal() or len(identity) > 20):
                raise ValueError("inspect supplied an invalid vertex identity")
            vertex = int(identity)
            if str(vertex) != identity or vertex >= 2**64:
                raise ValueError("inspect supplied an invalid vertex identity")
            snapshot.append((vertex, _vector(position, 3, "source position")))
        updates = []
        selected_count = 0
        for vertex, position in snapshot:
            authored = fn(*position)
            if authored is not None:
                authored = _vector(authored, 3, "mapped position")
                selected_count += 1
                if authored != position:
                    updates.append({"vertex": vertex, "position": authored})
        if count is None and selected_count != len(snapshot):
            raise ValueError("Skipping vertices requires an explicit count")
        if count is not None and selected_count != count:
            raise ValueError("Mapped vertex count does not match count")

        def guard():
            if self.client._closed:
                raise RuntimeError("Client is closed")
            if self.client._pending is not None:
                raise RuntimeError("A response is pending; call recover() before another request")
            if self.client._send_generation != generation[0]:
                raise RuntimeError("Vertex snapshot is stale after an intervening client request")

        commands = []
        if updates:
            commands.append({"command": "operation", "operation": {
                "kind": "set_vertex_positions", "parameters": {"updates": updates,
                    "coordinate_bound": coordinate_bound,
                    "max_rounding_error": max_rounding_error}}})
        if goals:
            commands.append({"command": "check_goals", "goals": goals})
        if not commands:
            with self.client._lock:
                guard()
            return None
        return self.client._call({"command": "apply", "expected_revision": revision,
            "request_id": str(uuid.uuid4()), "commands": commands}, on_send=guard)
