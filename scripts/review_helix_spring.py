"""Measure a four-turn swept spring before and after a pitch edit."""
from collections import defaultdict
import math
from pathlib import Path
import tempfile

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from mesh_kernel import Client
from mesh_program import Parameter, Program, ProgramDocument, output_target

BINARY = ROOT / "target/release/mesh-cli"
RADIUS, WIRE_RADIUS = 0.50, 0.05
TURNS, PER_TURN, SIDES = 4, 12, 12
LOW, HIGH = 0.30, 0.45
MATERIAL = {"base_color": [0.30, 0.43, 0.56], "metallic": 0.78, "roughness": 0.28}


def spring_program(pitch):
    program = Program()
    program.add("coil", "define_helix", radius=RADIUS, pitch=Parameter("pitch", pitch, 0.2, 0.6),
                turns=TURNS, segments_per_turn=PER_TURN, left_handed=False)
    program.add("wire", "define_profile", outer={"kind": "circle", "center": [0, 0],
                "radius": WIRE_RADIUS, "segments": SIDES}, holes=[])
    program.add("spring", "sweep_path_resources", path="coil", profile="wire", up=[0, 0, 1],
                capped=True, material=0)
    walls = output_target("spring", "outer_walls", "face", count=2*TURNS*PER_TURN*SIDES)
    program.edit("finish", walls, "set_face_shading", shading="smooth")
    return program


def check_spring(client, pitch):
    doc = client.inspect()
    # Inspect the active saved program, including its current Scalar values.
    path = client.call({"command": "inspect_program_path", "program": doc["program"],
                        "name": "coil", "distances": []})["report"]
    points = path["points"]
    assert len(points) == TURNS*PER_TURN+1
    assert points[0] == [RADIUS, 0, 0] and points[-1] == [RADIUS, 0, TURNS*pitch]
    for i, (x, y, z) in enumerate(points):
        angle = math.tau*i/PER_TURN
        assert math.dist((x, y), (RADIUS*math.cos(angle), RADIUS*math.sin(angle))) < 3e-14
        assert abs(z - pitch*i/PER_TURN) < 1e-14
    mesh = client.call({"command": "get_mesh"})["mesh"]
    def cap(role):
        ref, = doc["outputs"]["spring." + role]["entities"]
        return set(mesh["faces"][str(ref["id"])]["vertices"])
    # Walk mesh edges from the start cap. Each sweep ring is one edge step
    # farther from that cap, independently of vertex allocation order.
    neighbors = defaultdict(set)
    for edge in mesh["edges"].values():
        a, b = edge["vertices"]
        neighbors[a].add(b)
        neighbors[b].add(a)
    ring, visited = cap("start_cap"), set()
    max_center_error = max_wire_error = 0.
    for i, point in enumerate(points):
        assert len(ring) == SIDES
        vertices = [mesh["vertices"][str(v)] for v in ring]
        center = [sum(coord)/SIDES for coord in zip(*vertices)]
        max_center_error = max(max_center_error, math.dist(center, point))
        max_wire_error = max(max_wire_error, *(abs(math.dist(p, point)-WIRE_RADIUS) for p in vertices))
        if i == len(points)-1:
            assert ring == cap("end_cap")
        visited.update(ring)
        ring = {b for a in ring for b in neighbors[a] if b not in visited}
    assert not ring and len(visited) == len(mesh["vertices"])
    assert max_center_error < 3e-7 and max_wire_error < 3e-7
    stats = doc["mesh"]
    assert stats["components"] == 1 and stats["euler_characteristic"] == 2
    assert stats["boundary_edges"] == 0 and stats["signed_volume"] > 0
    return mesh, points, {"pitch": pitch, "stations": len(points), "first": points[0], "last": points[-1],
                         "centerline_radius": RADIUS, "wire_diameter": 2*WIRE_RADIUS,
                         "maximum_ring_center_error": max_center_error,
                         "maximum_wire_radius_error": max_wire_error, "boundary_edges": stats["boundary_edges"]}


def review(folder, reference):
    with Client(BINARY, reference=reference) as client:
        doc = ProgramDocument(client)
        built = doc.build(spring_program(LOW))
        meshes, reports = {}, {}
        for pitch, label in [(LOW, "compressed"), (HIGH, "extended")]:
            if pitch == HIGH:
                doc.set_parameters(pitch=HIGH)
            mesh, points, reports[label] = check_spring(client, pitch)
            meshes[label] = mesh
            if pitch == LOW:
                footprint = [p[:2] for p in points]
            else:
                assert [p[:2] for p in points] == footprint
            if not reference:
                client.call({"command": "view", "path": str(folder / (label + ".html")),
                             "materials": {"0": MATERIAL}, "compact_normals": True})
        native = folder / "spring.mesh.json"
        doc.save(native)
        doc.load(native)
        restored, _, report = check_spring(client, HIGH)
        assert_polymesh_f32_exact(meshes["extended"], restored)
        assert report == reports["extended"]
        if not reference:
            doc.export_glb(folder / "spring.glb", options={"materials": {"0": dict(MATERIAL,
                            base_color=[*MATERIAL["base_color"], 1], double_sided=False)}})
            write_json(folder / "program.json", client.inspect()["program"])
        doc.set_parameters(pitch=LOW)
        _, points, report = check_spring(client, LOW)
        assert report == reports["compressed"] and [p[:2] for p in points] == footprint
        return meshes, {"executor": built["receipt"]["backend"], "cases": reports,
                        "fixed_xy_all_stations": True, "saved_reopened_and_reedited": True}


if __name__ == "__main__":
    local = ROOT / "artifacts/local"
    local.mkdir(exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix="helix-spring-", dir=local))
    print(out, flush=True)
    reports, results = {}, []
    for name in ("reference", "wgpu"):
        folder = out / name
        folder.mkdir()
        meshes, reports[name] = review(folder, name == "reference")
        results.append(meshes)
    for case, mesh in results[0].items():
        assert_polymesh_f32_exact(mesh, results[1][case])
    write_json(out / "comparison.json", {"driver": "scripts/review_helix_spring.py",
               "cli_sha256": digest(BINARY), "identical_spring_meshes": True, "reports": reports})
