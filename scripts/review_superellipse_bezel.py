"""Edit a superellipse bezel on the saved battery sensor assembly."""
import json
import math
from pathlib import Path
import tempfile

from review_spherical_cap import BINARY, IDENTITY, MATERIALS, MOUNT, ROOT, apply
from review_attribute_quality import assert_polymesh_f32_exact, digest, write_json
from mesh_kernel import Client
from mesh_profile import Circle, Parameter, Sketch, Superellipse
from mesh_program import output_target
from verify_connected_bevels import canonical_mesh
from verify_environment_cottage import write_view
from verify_local_parts import composed_snapshot
from verify_planar_offset_modeling import audit

WIDTH, HEIGHT, THICKNESS = 1.625, 1.15625, 0.09375
SEGMENTS = 32
FINISHES = {**MATERIALS, "4": {"base_color": [0.24, 0.34, 0.42], "metallic": 0.8, "roughness": 0.31}}


def bezel_program(exponent):
    profile = Superellipse(width=WIDTH, height=HEIGHT, exponent=Parameter("exponent", exponent, 2, 8),
                           segments=SEGMENTS)
    program = Sketch(outer=profile, holes={"aperture": Circle(radius=0.55, segments=SEGMENTS)}).program(THICKNESS)
    for role, count in [("top", 1), ("outer_walls", SEGMENTS), ("hole_walls.aperture", SEGMENTS)]:
        program["steps"].append({"name": "finish_" + role.split(".")[0], "action": {"kind": "edit",
            "target": output_target("solid", role, "face", count=count),
            "operation": {"kind": "set_material", "material": 4}}})
    return program


def mounted_bezel(exponent):
    commands = json.loads((ROOT / "artifacts/spherical-cap-sensor/assembly-commands.json").read_text())
    instances = next(c["instances"] for c in commands if c["command"] == "set_instances")
    instances.append({"name": "bezel", "part": "bezel", "placement": {"kind": "snap",
        "source_socket": "foot", "target_instance": "battery", "target_socket": "lens_mount"}})
    commands.insert(0, {"command": "define_part", "name": "bezel", "program": bezel_program(exponent),
                        "sockets": {"foot": IDENTITY}})
    return commands


def face_by_role(mesh, part, role):
    face_ref, = part["outputs"][role]["entities"]
    return mesh["faces"][str(face_ref["id"])]


def inspect_bezel(c, exponent, support, lens_rim):
    info = c.call({"command": "asset_inspect"})["parts"]["bezel"]
    mesh = c.call({"command": "asset_get_mesh", "part": "bezel"})["mesh"]
    assembly = c.call({"command": "asset_assemble"})["assembly"]
    frames = {i["name"]: i["frame"] for i in assembly["instances"]}
    assert frames["bezel"] == frames["lens"] == dict(IDENTITY, translation=MOUNT)
    assert frames["battery"] == IDENTITY
    assert info["program"]["parameters"]["exponent"]["value"] == exponent
    aperture = []
    for role, z in [("solid.top", THICKNESS), ("solid.bottom", 0.)]:
        face = face_by_role(mesh, info, role)
        assert face["hole_names"] == ["aperture"] and face["hole_starts"] == [SEGMENTS]
        points = [mesh["vertices"][str(v)] for v in face["vertices"]]
        assert all(p[2] == z for p in points)
        boundary, opening = points[:SEGMENTS], points[SEGMENTS:]
        assert len(opening) == SEGMENTS and all(abs(math.hypot(x, y) - 0.55) < 1e-7 for x, y, _ in opening)
        aperture.extend(tuple(a+b for a, b in zip(p, MOUNT)) for p in opening)
        assert [(min(p[k] for p in boundary), max(p[k] for p in boundary)) for k in (0, 1)] == [
            (-WIDTH/2, WIDTH/2), (-HEIGHT/2, HEIGHT/2)]
        for x, y, _ in boundary:
            assert abs(abs(2*x/WIDTH)**exponent + abs(2*y/HEIGHT)**exponent - 1) < 5e-7
            # The recessed floor is convex and CCW. Every foot vertex must be inside.
            wx, wy = x + MOUNT[0], y + MOUNT[1]
            assert all((b[0]-a[0])*(wy-a[1]) - (b[1]-a[1])*(wx-a[0]) > 0
                       for a, b in zip(support, support[1:] + support[:1]))
    diagonal, = [(x, y) for x, y, _ in boundary if x > 0 and y > 0 and abs(x/WIDTH - y/HEIGHT) < 1e-7]
    expected = 2**(-1/exponent)
    assert abs(diagonal[0] - WIDTH/2*expected) < 1e-7 and abs(diagonal[1] - HEIGHT/2*expected) < 1e-7
    topology = audit(mesh)
    assert topology["components"] == 1 and topology["boundary_edges"] == 0 and topology["euler_characteristic"] == 0
    # On the reversed bottom cap the opening is CCW. Check the entire lens
    # footprint against each inward half-plane of the sampled aperture.
    clearances = []
    for a, b in zip(opening, opening[1:] + opening[:1]):
        dx, dy = b[0]-a[0], b[1]-a[1]
        clearances.append(min((dx*(y-a[1]) - dy*(x-a[0])) / math.hypot(dx, dy) for x, y, _ in lens_rim))
    clearance = min(clearances)
    assert abs(clearance - 0.05*math.cos(math.pi/SEGMENTS)) < 1e-7
    return mesh, sorted(aperture), list(diagonal), clearance


def edit_exponent(c, name, exponent):
    apply(c, name, [{"command": "edit_part", "part": "bezel", "commands": [
        {"command": "set_parameters", "values": {"exponent": exponent}}]}])


def review(folder, reference):
    with Client(BINARY, reference=reference) as c:
        c.call({"command": "asset_begin", "expected_revision": 0})
        backend = apply(c, "mount", mounted_bezel(2))["backend"]
        parts = {name: c.call({"command": "asset_get_mesh", "part": name}) for name in ("housing", "sensor")}
        housing = parts["housing"]["mesh"]
        state = c.call({"command": "asset_inspect"})["parts"]
        floor = face_by_role(housing, state["housing"], "panel.floor")
        support = [housing["vertices"][str(v)] for v in floor["vertices"]]
        assert all(p[2] == MOUNT[2] for p in support)
        sensor = parts["sensor"]["mesh"]
        lens_rim = [sensor["vertices"][str(v["id"])]
                    for v in state["sensor"]["outputs"]["lens.vertices.rim"]["entities"]]
        assert len(lens_rim) == SEGMENTS and all(p[2] == 0 for p in lens_rim)
        meshes, diagonals = {}, {}
        for exponent in (2, 4):
            if exponent == 4:
                edit_exponent(c, "fill-corners", 4)
            mesh, opening, diagonal, clearance = inspect_bezel(c, exponent, support, lens_rim)
            meshes[exponent], diagonals[exponent] = mesh, diagonal
            if exponent == 2:
                original_opening = opening
            else:
                assert original_opening == opening and all(a < b for a, b in zip(diagonals[2], diagonal))
            if not reference:
                parts["bezel"] = c.call({"command": "asset_get_mesh", "part": "bezel"})
                assembly = c.call({"command": "asset_assemble"})["assembly"]
                snapshot = composed_snapshot(parts, assembly, backend, c.revision)
                path = folder / f"exponent-{exponent}.html"
                write_view(path, snapshot, FINISHES)
                path.write_text(path.read_text().replace("Cottage environment", "Battery sensor bezel"))
        if not reference:
            c.call({"command": "asset_export_glb", "path": str(folder / "bezel.glb"), "options": {
                "materials": {k: dict(v, base_color=[*v["base_color"], 1], double_sided=False)
                              for k, v in FINISHES.items()}}})
        native = folder / "assembly.mesh.json"
        c.call({"command": "asset_save", "path": str(native)})
        c.call({"command": "asset_load", "expected_revision": c.revision, "path": str(native)})
        for exponent in (4, 2):
            if exponent == 2:
                edit_exponent(c, "restore-ellipse", 2)
            mesh, opening, diagonal, clearance = inspect_bezel(c, exponent, support, lens_rim)
            if exponent == 4:
                assert_polymesh_f32_exact(meshes[exponent], mesh)
            else:
                # A new edit allocates fresh IDs. Compare connectivity, positions
                # and attributes at the represented vertices across revisions.
                assert canonical_mesh(meshes[exponent]) == canonical_mesh(mesh)
            assert original_opening == opening and diagonal == diagonals[exponent]
        for name in ("housing", "sensor"):
            assert_polymesh_f32_exact(parts[name]["mesh"], c.call({"command": "asset_get_mesh", "part": name})["mesh"])
        return meshes, {"executor": backend, "width": WIDTH, "height": HEIGHT, "thickness": THICKNESS,
                        "opening_diameter": 1.10, "fixed_opening_vertices": len(original_opening),
                        "minimum_lens_rim_to_aperture_edge_clearance": clearance,
                        "local_diagonal_xy": diagonals, "save_reopen_reedit": True}


if __name__ == "__main__":
    local = ROOT / "artifacts/local"
    local.mkdir(exist_ok=True)
    folder = Path(tempfile.mkdtemp(prefix="superellipse-bezel-", dir=local))
    print(folder, flush=True)
    reports, results = {}, []
    for name in ("reference", "wgpu"):
        out = folder / name
        out.mkdir()
        meshes, reports[name] = review(out, reference=name == "reference")
        results.append(meshes)
    for exponent, mesh in results[0].items():
        assert_polymesh_f32_exact(mesh, results[1][exponent])
    write_json(folder / "comparison.json", {"driver": "scripts/review_superellipse_bezel.py",
               "cli_sha256": digest(BINARY), "identical_bezel_meshes": True, "reports": reports})
    write_json(folder / "assembly-commands.json", mounted_bezel(4))
