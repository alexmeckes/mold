"""Replay a battery housing radius edit on the reference and wgpu executors."""
import tempfile
from pathlib import Path

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from mesh_kernel import Client, KernelError
from mesh_program import Parameter, Program, ProgramDocument, output_target

BINARY = ROOT / "target/release/mesh-cli"
SIZE = [4, 2.5, 1.5]
SEGMENTS = 4
INITIAL_RADIUS = 0.25
FINAL_RADIUS = 0.4375
MATERIALS = {
    "0": {"base_color": [0.18, 0.25, 0.31], "metallic": 0.45, "roughness": 0.36},
    "1": {"base_color": [0.04, 0.09, 0.11], "metallic": 0.15, "roughness": 0.6},
    "2": {"base_color": [0.92, 0.38, 0.08], "metallic": 0.35, "roughness": 0.42},
}


def housing_program():
    radius = Parameter("corner_radius", INITIAL_RADIUS, 0.125, 0.75)
    program = Program()
    program.add("housing", "game_surface", origin=[0, 0, 0], material=0,
                surface={"kind": "rounded_box", "size": SIZE, "radius": radius, "segments": SEGMENTS})
    top = output_target("housing", "top", "face", count=1)
    program.edit("panel", top, "profile_pocket", params={
        "anchor": [0, 0, 0.75], "tangent": [1, 0, 0], "name": "access_panel",
        "profile": {"kind": "rounded_rectangle", "size": [2.5, 1.25], "center": [0, 0],
                    "radius": 0.125, "segments": 3},
        "termination": {"kind": "blind", "depth": 0.125},
    })
    for role, count, material in [("walls", 16, 1), ("floor", 1, 2)]:
        program.edit("paint_" + role, output_target("panel", role, "face", count=count),
                     "set_material", material=material)
    return program


def check_housing(client, radius):
    doc = client.inspect()
    mesh = doc["mesh"]
    assert mesh["boundary_edges"] == 0 and mesh["components"] == 1
    assert mesh["euler_characteristic"] == 2 and mesh["signed_volume"] > 0
    assert mesh["bounds"] == {"min": [-v / 2 for v in SIZE], "max": [v / 2 for v in SIZE]}
    by_id = {face["id"]: face for face in mesh["face_details"]}

    def points(role):
        refs = doc["outputs"]["panel." + role]["entities"]
        assert len(refs) == 1 and refs[0]["kind"] == "face"
        face = by_id[refs[0]["id"]]
        return [mesh["vertex_details"][str(v)] for v in face["vertices"]], face

    floor, floor_face = points("floor")
    assert floor_face["material"] == 2 and len(floor) == 16
    assert [min(p[i] for p in floor) for i in range(3)] == [-1.25, -0.625, 0.625]
    assert [max(p[i] for p in floor) for i in range(3)] == [1.25, 0.625, 0.625]
    rim, rim_face = points("rim")
    assert rim_face["hole_names"] == ["access_panel"] and rim_face["hole_starts"] == [4]
    expected_outer = {(sx * (SIZE[0]/2 - radius), sy * (SIZE[1]/2 - radius), SIZE[2]/2)
                      for sx in (-1, 1) for sy in (-1, 1)}
    assert {tuple(p) for p in rim[:4]} == expected_outer
    assert sorted((x, y, z - 0.125) for x, y, z in rim[4:]) == sorted(map(tuple, floor))
    return {k: mesh[k] for k in ("bounds", "faces", "triangles", "boundary_edges",
                                 "components", "euler_characteristic", "signed_volume")}, floor


def review(out, reference):
    with Client(BINARY, reference=reference) as client:
        capabilities = client.call({"command": "capabilities"})["rounded_box"]
        assert capabilities["native_capability"] == "rounded_box_v1"
        program = ProgramDocument(client)
        built = program.build(housing_program())
        initial, initial_floor = check_housing(client, INITIAL_RADIUS)
        program.set_parameters(corner_radius=FINAL_RADIUS)
        final, final_floor = check_housing(client, FINAL_RADIUS)
        assert initial_floor == final_floor and final["signed_volume"] < initial["signed_volume"]
        stable = client.inspect()
        # The radius fits the solid, but its top panel is now too narrow for the pocket.
        try:
            program.set_parameters(corner_radius=0.6875)
        except KernelError as error:
            rejection = error.response
            assert rejection.get("diagnostic", {}).get("step") == "panel", rejection
        else:
            raise AssertionError("accepted a pocket wider than the remaining top panel")
        assert client.inspect() == stable
        assert rejection["diagnostic"]["cause"]["code"] == "invalid_geometry"
        original = client.call({"command": "get_mesh"})["mesh"]
        path = out / "housing.mesh.json"
        program.save(path)
        program.load(path)
        reopened = client.call({"command": "get_mesh"})["mesh"]
        assert_polymesh_f32_exact(original, reopened)
        assert check_housing(client, FINAL_RADIUS) == (final, final_floor)
        client.call({"command": "view", "path": str(out / "housing.html"), "materials": MATERIALS})
        # Reopening restores the editable program, including its downstream target chain.
        program.set_parameters(corner_radius=INITIAL_RADIUS)
        assert check_housing(client, INITIAL_RADIUS) == (initial, initial_floor)
        return {"executor": built["receipt"]["backend"], "initial": initial, "revised": final,
                "pocket_depth": SIZE[2] / 2 - final_floor[0][2],
                "floor_bounds": {"min": [min(p[k] for p in final_floor) for k in range(3)],
                                "max": [max(p[k] for p in final_floor) for k in range(3)]},
                "floor_positions_unchanged": True, "native_roundtrip_exact": True,
                "editable_after_reopen": True,
                "out_of_bounds_pocket_rejection": rejection}, original


if __name__ == "__main__":
    local = ROOT / "artifacts/local"
    local.mkdir(exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix="rounded-box-housing-", dir=local))
    print(out, flush=True)
    reports, meshes = {}, []
    for name in ["reference", "wgpu"]:
        folder = out / name
        folder.mkdir()
        reports[name], mesh = review(folder, reference=name == "reference")
        meshes.append(mesh)
    assert_polymesh_f32_exact(*meshes)
    assert reports["reference"]["revised"] == reports["wgpu"]["revised"]
    write_json(out / "comparison.json", {"driver": "scripts/review_rounded_box.py",
               "cli_sha256": digest(BINARY), "size": SIZE, "segments": SEGMENTS,
               "radii": [INITIAL_RADIUS, FINAL_RADIUS], "identical_meshes": True, "reports": reports})
