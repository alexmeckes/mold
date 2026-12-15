"""Build, widen and reopen a quad-sphere helmet with a single visor aperture."""
from collections import Counter
import math
from pathlib import Path
import struct
import tempfile

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from mesh_kernel import Client
from mesh_program import Parameter, Program, ProgramDocument, output_target

BINARY = ROOT / "target/release/mesh-cli"
BASE_X, WIDE_X, Y, Z = 0.875, 1.0625, 1.125, 1.25
THICKNESS = 0.125
MATERIALS = {
    "0": {"base_color": [0.16, 0.30, 0.40], "metallic": 0.42, "roughness": 0.40},
    "1": {"base_color": [0.04, 0.05, 0.06], "metallic": 0.06, "roughness": 0.78},
    "2": {"base_color": [0.95, 0.42, 0.09], "metallic": 0.40, "roughness": 0.38},
}


def face_target(source, count):
    return {"source": source, "entity_kind": "face", "min_count": count, "max_count": count}


def helmet_program():
    width = Parameter("x_radius", BASE_X, 0.75, 1.25)
    p = Program()
    p.add("head", "game_surface", origin=[0, 0, 0], material=0,
          surface={"kind": "quad_sphere", "radii": [width, Y, Z], "divisions": 4})
    middle = face_target({"kind": "query", "query": {"kind": "face_bounds", "mode": "contained",
                          "min": [-2, -2, -Z / 2], "max": [2, 2, Z / 2]}}, 32)
    visor = face_target({"kind": "intersection", "targets": [
        output_target("head", "front", "face", count=16), middle]}, 8)
    p.edit("open_visor", visor, "delete_faces")
    sheet = face_target({"kind": "query", "query": {"kind": "material", "material": 0}}, 88)
    p.edit("shell", sheet, "quad_shell", placement="inward", thickness=THICKNESS, weights=[])
    for role, count, material in [("back", 88, 1), ("rim", 12, 2)]:
        p.edit("paint_" + role, output_target("shell", role, "face", count=count),
               "set_material", material=material)
    return p


def check_helmet(client, x_radius):
    doc = client.inspect()
    mesh = doc["mesh"]
    faces = {face["id"]: face for face in mesh["face_details"]}
    positions = {int(k): struct.unpack("3f", struct.pack("3f", *v))
                 for k, v in mesh["vertex_details"].items()}
    def ids(role):
        return [ref["id"] for ref in doc["outputs"]["shell." + role]["entities"]]

    front, back, rim = ids("front"), ids("back"), ids("rim")
    assert (len(front), len(back), len(rim)) == (88, 88, 12)
    assert len(faces) == 188 and all(len(f["vertices"]) == 4 for f in faces.values())
    assert mesh["components"] == 1 and mesh["boundary_edges"] == 0
    assert mesh["euler_characteristic"] == 2 and mesh["signed_volume"] > 0
    front_vertices, back_vertices = ids("vertices.front"), ids("vertices.back")
    assert len(front_vertices) == len(back_vertices) == 95
    distances = [math.dist(positions[a], positions[b]) for a, b in zip(front_vertices, back_vertices)]
    assert max(abs(t - THICKNESS) for t in distances) <= 2e-6 * THICKNESS
    assert set(front_vertices).isdisjoint(back_vertices)
    # The inward shell retains every outer station on the authored ellipsoid.
    assert max(abs(sum((v / r)**2 for v, r in zip(positions[a], (x_radius, Y, Z))) - 1)
               for a in front_vertices) < 2e-6
    outer = set(front_vertices)
    assert min(positions[a][0] for a in outer) == -x_radius
    assert max(positions[a][0] for a in outer) == x_radius

    # Unproject the physical rim onto the source cube's -Y face. Its 12 graph
    # edges must be exactly the ordered perimeter of the authored four-by-two window.
    def station(vertex):
        x, y, z = positions[vertex]
        assert y < 0
        u, v = (2 * (x/x_radius) / (-y/Y), 2 * (z/Z) / (-y/Y))
        assert abs(u - round(u)) < 1e-5 and abs(v - round(v)) < 1e-5
        return round(u), round(v)

    perimeter = [(u, -1) for u in range(-2, 3)] + [(2, 0)] + [
        (u, 1) for u in range(2, -3, -1)] + [(-2, 0)]
    expected = Counter(tuple(sorted((a, b))) for a, b in zip(perimeter, perimeter[1:] + perimeter[:1]))
    edges = Counter()
    for face_id in rim:
        face = faces[face_id]
        assert face["material"] == 2
        edge = [station(v) for v in face["vertices"] if v in outer]
        assert len(edge) == 2
        edges[tuple(sorted(edge))] += 1
    assert edges == expected
    return {"outer_width": 2*x_radius, "visor_faces_removed": 8, "visor_perimeter_edges": 12,
            "quad_faces": len(faces), "triangles": mesh["triangles"], "components": mesh["components"],
            "boundary_edges": mesh["boundary_edges"], "paired_stations": len(distances),
            "minimum_thickness": min(distances), "maximum_thickness": max(distances),
            "signed_volume": mesh["signed_volume"]}


def review(folder, reference):
    with Client(BINARY, reference=reference) as c:
        session = ProgramDocument(c)
        built = session.build(helmet_program())
        original = check_helmet(c, BASE_X)
        session.set_parameters(x_radius=WIDE_X)
        widened = check_helmet(c, WIDE_X)
        mesh = c.call({"command": "get_mesh"})["mesh"]
        checkpoint = folder / "helmet.mesh.json"
        session.save(checkpoint)
        session.load(checkpoint)
        assert_polymesh_f32_exact(mesh, c.call({"command": "get_mesh"})["mesh"])
        assert check_helmet(c, WIDE_X) == widened
        write_json(folder / "program.json", c.inspect()["program"])
        c.call({"command": "view", "path": str(folder / "helmet.html"), "materials": MATERIALS})
        session.set_parameters(x_radius=BASE_X)
        assert check_helmet(c, BASE_X) == original
        return {"executor": built["receipt"]["backend"], "original": original,
                "widened": widened, "editable_after_reopen": True}, mesh


if __name__ == "__main__":
    local = ROOT / "artifacts/local"
    local.mkdir(exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix="quad-sphere-helmet-", dir=local))
    print(out, flush=True)
    reports, meshes = {}, []
    for name in ("reference", "wgpu"):
        folder = out / name
        folder.mkdir()
        reports[name], mesh = review(folder, reference=name == "reference")
        meshes.append(mesh)
    assert_polymesh_f32_exact(*meshes)
    assert reports["reference"]["widened"] == reports["wgpu"]["widened"]
    write_json(out / "comparison.json", {"workflow": "scripts/review_quad_sphere.py",
               "cli_sha256": digest(BINARY), "requested_vertex_thickness": THICKNESS,
               "identical_meshes": True, "reports": reports})
