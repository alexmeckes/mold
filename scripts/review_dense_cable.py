"""Validate a swept game cable against its high-resolution editable design path."""
from collections import defaultdict
from fractions import Fraction
import math
from pathlib import Path
import argparse
import struct
import tempfile

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from review_hanging_cable import anchors
from mesh_kernel import Client, KernelError
from mesh_program import Parameter, Program, ProgramDocument
from verify_local_parts import composed_snapshot
from verify_environment_cottage import write_view

BINARY = ROOT / "target/release/mesh-cli"
STATIONS = 257
TOLERANCE = 0.001
SIDES = 12
RADIUS = 0.025
DEFICIT = 0.000005


def fixture():
    p = Program()
    height, length = anchors(-1)
    p.add("design", "define_catenary", start=[-1, 0, 0],
          end=[1, 0, Parameter("mount_height", height, 0, 1.5)],
          gravity_direction=[0, 0, -1], length=Parameter("cable_length", length, 1, 3),
          segments=STATIONS - 1, max_chord_deficit=DEFICIT)
    p.add("render_path", "derive_path", path="design",
          edit={"kind": "simplify", "max_deviation": Parameter("deviation", TOLERANCE, 0, 0.002),
                "max_stations": 64, "preserve_endpoint_chords": True})
    p.add("jacket", "define_profile", outer={"kind": "circle", "center": [0, 0],
                                            "radius": RADIUS, "segments": SIDES}, holes=[])
    p.add("surface", "sweep_path_resources", path="render_path", profile="jacket",
          up=[0, 1, 0], capped=True, material=1)
    return p


def squared_correspondence(source, retained, candidate):
    """Use exact rationals on original f64 stations vs actual candidate chords."""
    pts = [tuple(map(Fraction, p)) for p in source]
    corners = [tuple(map(Fraction, p)) for p in candidate]
    worst = Fraction(0)
    for j, (first, last) in enumerate(zip(retained, retained[1:])):
        a, b = corners[j:j + 2]
        axis = [y - x for x, y in zip(a, b)]
        squared = sum(v * v for v in axis)
        assert squared > 0
        previous = Fraction(0)
        for i in range(first, last + 1):
            delta = [p - x for p, x in zip(pts[i], a)]
            parameter = max(0, min(1, sum(x * y for x, y in zip(delta, axis)) / squared))
            if i == first or i == last:
                parameter = int(i == last)
            assert parameter >= previous
            previous = parameter
            distance = sum((x - parameter * y) ** 2 for x, y in zip(delta, axis))
            worst = max(worst, distance)
    # Between two adjacent stations, the difference between corresponding
    # points interpolates linearly. Its norm cannot exceed the endpoint maximum.
    assert worst <= Fraction(TOLERANCE) ** 2
    return math.sqrt(float(worst))


def ring_measurements(mesh, path, state):
    outputs = state["outputs"]
    faces = mesh["faces"]

    def role(name):
        return [faces[str(e["id"])] for e in outputs["surface." + name]["entities"]]

    start, = role("start_cap")
    end, = role("end_cap")
    walls = role("outer_walls")
    assert len(walls) == 2 * (len(path) - 1) * SIDES
    neighbors = defaultdict(set)
    for face in walls:
        assert face["material"] == 1 and len(face["corner_uvs"]) == len(face["vertices"])
        vertices = face["vertices"]
        for a, b in zip(vertices, vertices[1:] + vertices[:1]):
            neighbors[a].add(b)
            neighbors[b].add(a)
    ring, visited = set(start["vertices"]), set()
    center_error = radius_error = cap_plane_error = 0.
    for index, point in enumerate(path):
        assert len(ring) == SIDES and visited.isdisjoint(ring)
        points = [mesh["vertices"][str(v)] for v in ring]
        center = [sum(axis) / SIDES for axis in zip(*points)]
        center_error = max(center_error, math.dist(center, point))
        radius_error = max(radius_error, *(abs(math.dist(p, point) - RADIUS) for p in points))
        if index in (0, len(path) - 1):
            other = path[1] if index == 0 else path[-2]
            unit = [(x - y) / math.dist(other, point) for x, y in zip(other, point)]
            cap_plane_error = max(cap_plane_error, *(abs(sum(d * (x-y) for d, x, y in zip(unit, p, point))) for p in points))
        if index == len(path) - 1:
            assert ring == set(end["vertices"])
        visited.update(ring)
        ring = {v for u in ring for v in neighbors[u] if v not in visited}
    assert not ring and len(visited) == len(mesh["vertices"])
    assert max(center_error, radius_error, cap_plane_error) < 3e-7
    assert state["mesh"]["boundary_edges"] == 0 and state["mesh"]["components"] == 1
    return {"ring_center_error": center_error, "jacket_radius_error": radius_error,
            "socket_plane_error": cap_plane_error, "wall_triangles": len(walls)}


def measure(client, document, u0):
    state = client.inspect()
    key = {"document_id": state["document_id"], "revision": state["revision"]}
    design = document.inspect_path("design", **key)["report"]
    reduced = document.inspect_path("render_path", **key)["report"]["points"]
    original = design["points"]
    assert len(original) == STATIONS and 4 <= len(reduced) <= 64
    assert original[:2] == reduced[:2] and original[-2:] == reduced[-2:]
    numbers = {tuple(p): i for i, p in enumerate(original)}
    retained = [numbers[tuple(p)] for p in reduced]
    assert retained == sorted(set(retained))
    height, length = anchors(u0)
    assert original[-1] == [1, 0, height] and 0 < length-design["length"] <= DEFICIT
    expected = [[x - 1, 0, math.cosh(u0 + x) - math.cosh(u0)]
                for x in (2*i/(STATIONS-1) for i in range(STATIONS))]
    assert max(map(math.dist, original, expected)) < 2e-12
    mesh = client.call({"command": "get_mesh"})["mesh"]
    represented = [[struct.unpack("!f", struct.pack("!f", x))[0] for x in p] for p in reduced]
    metrics = ring_measurements(mesh, reduced, state)
    return mesh, dict(metrics, source_stations=len(original), render_stations=len(reduced),
                      design_length_deficit=length-design["length"], retained_source_indices=retained,
                      authored_deviation=squared_correspondence(original, retained, reduced),
                      represented_deviation=squared_correspondence(original, retained, represented))


def placed_asset(binary, reference, out, ordinary_meshes, backend):
    frame = {"translation": [1, 0, 0], "rotation": [[1, 0, 0], [0, 1, 0], [0, 0, 1]]}
    setup = [{"command": "define_part", "name": "jacket", "program": fixture().program()},
             {"command": "set_instances", "instances": [{"name": "cable", "part": "jacket",
              "placement": {"kind": "frame", "frame": frame}}]}]
    with Client(binary, reference=reference) as client:
        client.call({"command": "asset_begin", "expected_revision": 0})
        for index, u0 in enumerate((-1, -0.5)):
            height, length = anchors(u0)
            commands = setup if index == 0 else [{"command": "edit_part", "part": "jacket", "commands": [
                {"command": "set_parameters", "values": {"mount_height": height, "cable_length": length}}]}]
            client.call({"command": "asset_apply", "expected_revision": index,
                         "request_id": f"cable-{index}", "commands": commands})
            part = client.call({"command": "asset_get_mesh", "part": "jacket"})
            assembly = client.call({"command": "asset_assemble"})["assembly"]
            assert assembly["instances"][0]["frame"] == frame
            assert assembly["parts"]["jacket"]["pivot"] == [0, 0, 0]
            assert_polymesh_f32_exact(ordinary_meshes[index], part["mesh"])
            snapshot = composed_snapshot({"jacket": part}, assembly, backend, index+1)
            assert all(tuple(actual) == (p[0]+1, p[1], p[2]) for actual, p in
                       zip(snapshot["positions"], part["triangulation"]["positions"]))
            faces = list(part["mesh"]["faces"].values())
            caps = [f for f in faces if len(f["vertices"]) == SIDES]
            assert len(caps) == 2
            centers = []
            for face in caps:
                points = [part["mesh"]["vertices"][str(i)] for i in face["vertices"]]
                center = [sum(axis)/SIDES for axis in zip(*points)]
                centers.append([center[0]+1, center[1], center[2]])
            assert all(math.dist(a, b) < 3e-7 for a, b in zip(sorted(centers), [[0,0,0], [2,0,height]]))
        if not reference:
            view = out/"raised-cable.html"
            write_view(view, snapshot, {"1": {"base_color": [0.12, 0.3, 0.42], "roughness": 0.45}})
            view.write_text(view.read_text().replace("Cottage environment", "Raised cable"))
        with tempfile.TemporaryDirectory(dir=out) as scratch:
            native = Path(scratch)/"placed.native.json"
            client.call({"command": "asset_save", "path": str(native)})
            client.call({"command": "asset_load", "expected_revision": 2, "path": str(native)})
        assert client.call({"command":"asset_assemble"})["assembly"] == assembly
        assert_polymesh_f32_exact(client.call({"command":"asset_get_mesh", "part":"jacket"})["mesh"], ordinary_meshes[1])
    return {"part_origin": "midway between mount x coordinates", "instance_translation": [1,0,0],
            "maximum_allowed_world_mount_error": 3e-7, "asset_reopen": True}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=BINARY)
    binary = parser.parse_args().binary.resolve()
    out = Path(tempfile.mkdtemp(prefix="dense-cable-workflow-", dir=ROOT/"artifacts/local"))
    print(out, flush=True)
    summary = {"cli_sha256": digest(binary), "max_deviation": TOLERANCE,
               "source_max_chord_deficit": DEFICIT, "executors": []}
    reference_meshes = []
    for reference in (True, False):
        with Client(binary, reference=reference) as client:
            doc = ProgramDocument(client)
            receipt = doc.build(fixture(), detail="compact")["receipt"]
            backend = receipt["backend"]
            if not reference:
                assert "wgpu" in backend
            states = {}
            for index, (label, u0) in enumerate((("level", -1), ("raised", -0.5))):
                if index:
                    height, length = anchors(u0)
                    doc.set_parameters(mount_height=height, cable_length=length)
                mesh, states[label] = measure(client, doc, u0)
                if reference:
                    reference_meshes.append(mesh)
                else:
                    assert_polymesh_f32_exact(reference_meshes[index], mesh)
            revision = client.revision
            try:
                with client.prepare([{"command": "set_parameters", "values": {"deviation": 0}}],
                                    detail="compact"):
                    raise AssertionError("zero-error reduction unexpectedly fitted 64 stations")
            except KernelError as error:
                assert "station" in str(error).lower(), error
            assert client.revision == revision
            with tempfile.TemporaryDirectory(dir=out) as scratch:
                native = Path(scratch)/"jacket.native.json"
                client.save_current(native)
                doc.load(native, detail="compact")
            reopened, report = measure(client, doc, -0.5)
            assert_polymesh_f32_exact(reopened, mesh)
            assert report == states["raised"]
            summary["executors"].append({"backend": backend, "states": states, "native_reopen": True})
        placement = placed_asset(binary, reference, out, reference_meshes, backend)
        summary["executors"][-1]["placement"] = placement
    write_json(out/"summary.json", summary)


if __name__ == "__main__":
    main()
