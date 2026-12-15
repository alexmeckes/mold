"""Replay two spherical-cap rises on the recessed floor of the battery housing."""
import json
import math
from pathlib import Path
import struct
import tempfile

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from review_rounded_box import MATERIALS as HOUSING_MATERIALS
from mesh_kernel import Client, KernelError
from mesh_program import Parameter, Program, output_target
from verify_environment_cottage import write_view
from verify_local_parts import composed_snapshot
from verify_planar_offset_modeling import audit

BINARY = ROOT / "target/release/mesh-cli"
SEGMENTS, RINGS = 32, 6
LOW, HIGH = 0.2, 0.4
MOUNT = [0.375, 0.03125, 0.625]
IDENTITY = {"translation": [0, 0, 0], "rotation": [[1, 0, 0], [0, 1, 0], [0, 0, 1]]}
MATERIALS = {**HOUSING_MATERIALS, "3": {"base_color": [0.05, 0.28, 0.36],
             "metallic": 0.55, "roughness": 0.24}}


def cap_program(capped, rise=LOW):
    p = Program()
    p.add("lens", "game_surface", origin=[0, 0, 0], material=3, surface={
        "kind": "spherical_cap", "rim_diameter": 1.0, "rise": Parameter("rise", rise, 0.1, 0.6),
        "segments": SEGMENTS, "rings": RINGS, "capped": capped})
    return p.program()


def assembly_commands():
    housing = json.loads((ROOT / "artifacts/rounded-box-battery/program.json").read_text())
    socket = {"part": "housing", "name": "lens_mount", "target": output_target("panel", "floor", "face", count=1),
              "sample": [*MOUNT[:2], 2], "projection": {"kind": "directional", "direction": [0, 0, -1]},
              "max_distance": 2, "normal_policy": "hit_triangle", "ambiguity": "reject", "forward": [1, 0, 0],
              "normal_offset": {"kind": "literal", "value": 0}, "roll": {"kind": "literal", "value": 0},
              "tolerance": 1e-6}
    return [{"command": "define_part", "name": "housing", "program": housing},
            {"command": "define_part", "name": "sensor", "program": cap_program(False),
             "sockets": {"rim_center": IDENTITY}},
            {"command": "set_surface_sockets", "sockets": [socket]},
            {"command": "set_instances", "instances": [
                {"name": "battery", "part": "housing", "placement": {"kind": "frame", "frame": IDENTITY}},
                {"name": "lens", "part": "sensor", "placement": {"kind": "snap", "source_socket": "rim_center",
                 "target_instance": "battery", "target_socket": "lens_mount"}}]}]


def apply(c, name, commands):
    return c.call({"command": "asset_apply", "request_id": name, "expected_revision": c.revision,
                   "commands": commands})["receipt"]


def edit_sensor(command):
    return [{"command": "edit_part", "part": "sensor", "commands": [command]}]


def inspect_cap(c, capped, rise):
    state = c.call({"command": "asset_inspect"})
    mesh = c.call({"command": "asset_get_mesh", "part": "sensor"})["mesh"]
    outputs = state["parts"]["sensor"]["outputs"]
    def ids(role):
        return [str(e["id"]) for e in outputs["lens." + role]["entities"]]
    assembly = c.call({"command": "asset_assemble"})["assembly"]
    frame = next(i["frame"] for i in assembly["instances"] if i["name"] == "lens")
    assert frame["translation"] == MOUNT and frame["rotation"] == IDENTITY["rotation"]

    def world(vertex):
        xyz = struct.unpack("3f", struct.pack("3f", *mesh["vertices"][vertex]))
        return tuple(x + t for x, t in zip(xyz, frame["translation"]))

    rim_ids = ids("vertices.rim")
    rim = sorted(world(v) for v in rim_ids)
    assert len(set(rim)) == SEGMENTS and all(p[2] == MOUNT[2] for p in rim)
    assert all(abs(math.dist(p[:2], MOUNT[:2]) - 0.5) < 3e-8 for p in rim)
    edges = ids("edges.rim")
    assert len(edges) == SEGMENTS
    assert {str(v) for e in edges for v in mesh["edges"][e]["vertices"]} == set(rim_ids)
    apex_id, = ids("vertices.apex")
    apex = world(apex_id)
    assert apex[:2] == tuple(MOUNT[:2]) and abs(apex[2] - (MOUNT[2] + rise)) < 2e-8
    assert len(ids("dome")) == SEGMENTS * RINGS
    assert len(ids("base") if "lens.base" in outputs else []) == int(capped)
    topology = audit(mesh)
    assert topology["components"] == 1
    assert topology["boundary_edges"] == (0 if capped else SEGMENTS)
    assert topology["boundary_loops"] == (0 if capped else 1)
    assert topology["euler_characteristic"] == (2 if capped else 1)
    return mesh, rim, {"rise": rise, "apex_world_z": apex[2], "rim_vertices": len(rim),
                       "base_faces": int(capped), "boundary_loops": topology["boundary_loops"],
                       "boundary_edges": topology["boundary_edges"], "dome_faces": len(ids("dome"))}


def review(folder, reference):
    with Client(BINARY, reference=reference) as c:
        c.call({"command": "asset_begin", "expected_revision": 0})
        setup = assembly_commands()
        receipt = apply(c, "mount", setup)
        body = c.call({"command": "asset_get_mesh", "part": "housing"})["mesh"]
        meshes, reports = {}, {}
        first_rim = None
        for capped, label in [(False, "open"), (True, "closed")]:
            if capped:
                apply(c, "close", edit_sensor({"command": "replace_program", "program": cap_program(True)}))
            for rise, name in [(LOW, "low"), (HIGH, "high")]:
                if rise == HIGH:
                    apply(c, label + "-raise", edit_sensor({"command": "set_parameters", "values": {"rise": rise}}))
                key = label + "_" + name
                mesh, rim, report = inspect_cap(c, capped, rise)
                if first_rim is None:
                    first_rim = rim
                assert rim == first_rim
                meshes[key], reports[key] = mesh, report
                if not capped and not reference:
                    assembly = c.call({"command": "asset_assemble"})["assembly"]
                    parts = {p: c.call({"command": "asset_get_mesh", "part": p}) for p in ("housing", "sensor")}
                    view = composed_snapshot(parts, assembly, receipt["backend"], c.revision)
                    path = folder / (name + ".html")
                    write_view(path, view, MATERIALS)
                    path.write_text(path.read_text().replace("Cottage environment", "Battery sensor"))
                    if rise == HIGH:
                        c.call({"command": "asset_export_glb", "path": str(folder / "sensor.glb"),
                                "options": {"materials": {k: dict(v, base_color=[*v["base_color"], 1],
                                                                 double_sided=False)
                                                          for k, v in MATERIALS.items()}}})
            shift = reports[label + "_high"]["apex_world_z"] - reports[label + "_low"]["apex_world_z"]
            assert abs(shift - (HIGH - LOW)) < 2e-8
        assert_polymesh_f32_exact(body, c.call({"command": "asset_get_mesh", "part": "housing"})["mesh"])
        stable_revision = c.revision
        try:
            apply(c, "too-tall", edit_sensor({"command": "set_parameters",
                  "values": {"rise": math.nextafter(0.5, 1.0)}}))
        except KernelError as error:
            assert c.revision == stable_revision and "rim_diameter" in str(error.response), error
        else:
            raise AssertionError("accepted an authored rise above a hemisphere")
        path = folder / "assembly.mesh.json"
        c.call({"command": "asset_save", "path": str(path)})
        c.call({"command": "asset_load", "expected_revision": c.revision, "path": str(path)})
        restored, restored_rim, restored_report = inspect_cap(c, True, HIGH)
        assert_polymesh_f32_exact(meshes["closed_high"], restored)
        assert restored_rim == first_rim and restored_report == reports["closed_high"]
        apply(c, "after-reopen", edit_sensor({"command": "set_parameters", "values": {"rise": LOW}}))
        assert inspect_cap(c, True, LOW)[1:] == (first_rim, reports["closed_low"])
        return {"executor": receipt["backend"], "mount_translation": MOUNT,
                "rim_fixed_all_cases": True, "editable_after_reopen": True, "cases": reports}, meshes


if __name__ == "__main__":
    local = ROOT / "artifacts/local"
    local.mkdir(exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix="battery-sensor-", dir=local))
    print(out, flush=True)
    reports, results = {}, []
    for name in ("reference", "wgpu"):
        folder = out / name
        folder.mkdir()
        reports[name], meshes = review(folder, name == "reference")
        results.append(meshes)
    for key in results[0]:
        assert_polymesh_f32_exact(results[0][key], results[1][key])
    write_json(out / "comparison.json", {"driver": "scripts/review_spherical_cap.py",
               "cli_sha256": digest(BINARY), "identical_sensor_meshes": True, "reports": reports})
    commands = assembly_commands()
    commands[1]["program"] = cap_program(False, HIGH)
    write_json(out / "assembly-commands.json", commands)
