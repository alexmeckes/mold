"""Verify a guarded battery radius edit on explicit reference and actual wgpu.

Uses the retained rounded-box-battery program and unchanged independent physical
oracle from review_rounded_box. Disposable native checkpoints live in a temporary
subdirectory; only the small summary remains in a fresh artifacts/local folder.
"""
import copy
import argparse
from pathlib import Path
import tempfile

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from review_rounded_box import check_housing, INITIAL_RADIUS, FINAL_RADIUS
from mesh_kernel import Client, KernelError
from mesh_program import ProgramDocument, output_target

BINARY = ROOT / "target/release/mesh-cli"
SOURCE = ROOT / "artifacts/rounded-box-battery/program.json"


class PreviewInspection:
    def __init__(self, result):
        self.result = result

    def inspect(self):
        return {"mesh": self.result["preview"], "outputs": self.result["outputs"],
                "program": self.result["program"]}


def boundary_goal(role="floor"):
    return {"kind": "preserve_face_boundary",
            "target": output_target("panel", role, "face", count=1)}


def finish_program(program):
    """Author explicit UV0, varying UV1, nondefault RGBA and smooth floor shading."""
    operations = [
        ("floor_uv0", {"kind": "game", "edit": {"kind": "project_uv", "channel": 0,
            "projection": {"kind": "planar", "origin": [-2, -1, 0.625],
                           "u": [0.25, 0, 0], "v": [0, 0.5, 0]}}}),
        ("floor_uv1", {"kind": "game", "edit": {"kind": "project_uv", "channel": 1,
            "projection": {"kind": "planar", "origin": [-1.5, -0.75, 0.625],
                           "u": [0.5, 0.25, 0], "v": [-0.125, 0.5, 0]}}}),
        ("floor_colors", {"kind": "game", "edit": {"kind": "set_colors",
                                                   "rgba": [0.125, 0.375, 0.625, 0.875]}}),
        ("floor_shading", {"kind": "set_face_shading", "shading": "smooth"}),
    ]
    for name, operation in operations:
        program["steps"].append({"name": name, "action": {"kind": "edit",
            "target": output_target("panel", "floor", "face", count=1), "operation": operation}})


def floor_finish(state):
    reference, = state["outputs"]["panel.floor"]["entities"]
    face, = [face for face in state["mesh"]["face_details"] if face["id"] == reference["id"]]
    key = str(reference["id"])
    attributes = state["mesh"]["game_attributes"]
    return {"positions": [state["mesh"]["vertex_details"][str(v)] for v in face["vertices"]],
            "material": face["material"], "shading": face["shading"], "uv0": face["corner_uvs"],
            "uv1": attributes.get("uv1", {}).get(key), "rgba": attributes.get("colors", {}).get(key)}


def reject_finish_changes(client, goal):
    """Prove valid same-boundary candidates fail only after the finish guard is added."""
    stable = client.inspect()
    finish = floor_finish(stable)
    cases = {}
    for label in ["material", "shading", "uv0", "uv1", "rgba", "remove_uv1", "remove_rgba"]:
        changed = copy.deepcopy(stable["program"])
        steps = {step["name"]: step for step in changed["steps"]}
        if label == "material":
            steps["paint_floor"]["action"]["operation"]["material"] = 3
        elif label == "shading":
            steps["floor_shading"]["action"]["operation"]["shading"] = "flat"
        elif label in ("uv0", "uv1"):
            steps["floor_" + label]["action"]["operation"]["edit"]["projection"]["origin"][0] += 0.125
        elif label == "rgba":
            steps["floor_colors"]["action"]["operation"]["edit"]["rgba"][0] = 0.25
        else:
            name = "floor_uv1" if label == "remove_uv1" else "floor_colors"
            changed["steps"] = [step for step in changed["steps"] if step["name"] != name]
        commands = [{"command": "replace_program", "program": changed}]
        with client.prepare(commands, goals=[boundary_goal()], request_id="inspect-finish-" + label) as preview:
            assert preview.result["goals"]["passed"] is True
            candidate = floor_finish(PreviewInspection(preview.result).inspect())
            assert candidate["positions"] == finish["positions"]
            assert candidate != finish
            if label.startswith("remove_"):
                assert candidate["uv1" if label == "remove_uv1" else "rgba"] is None
        cases[label] = reject(client, commands, goal, "reject-finish-" + label)
    assert client.inspect() == stable
    return cases


def reject(client, commands, goal, request_id, expected_code="goal_failed"):
    stable = client.inspect()
    try:
        with client.prepare(commands, goals=[goal], request_id=request_id):
            raise AssertionError("accepted protected boundary change")
    except KernelError as error:
        response = error.response
        assert response.get("diagnostic", {}).get("code") == expected_code, response
    assert client.inspect() == stable
    return {"code": response["diagnostic"]["code"], "published": False}


def review(folder, reference, attributes=False):
    import json
    with Client(BINARY, reference=reference) as client:
        capabilities = client.call({"command": "capabilities"})
        source = json.loads(SOURCE.read_text())
        source["parameters"]["corner_radius"]["value"] = INITIAL_RADIUS
        if attributes:
            finish_program(source)
        built = ProgramDocument(client).build(source)
        initial, initial_floor = check_housing(client, INITIAL_RADIUS)
        before = client.inspect()
        goal = boundary_goal()
        initial_finish = floor_finish(before) if attributes else None
        if attributes:
            goal["kind"] = "preserve_face_attributes"
            assert len(initial_finish["uv0"]) == len(initial_finish["uv1"]) == len(initial_finish["rgba"]) == 16
            assert len(set(map(tuple, initial_finish["uv1"]))) == 16
            assert all(rgba == [0.125, 0.375, 0.625, 0.875] for rgba in initial_finish["rgba"])
        commands = [{"command": "set_parameters", "values": {"corner_radius": FINAL_RADIUS}}]
        with client.prepare(commands, goals=[goal], request_id="battery-radius-protected",
                            detail="full") as preview:
            report = preview.result["goals"]
            assert report["passed"] is True
            expected = [1, 1, 16, 16, 1] + ([1, 1, 1, 1] if attributes else [])
            assert report["results"][0]["measured"] == expected
            candidate, candidate_floor = check_housing(PreviewInspection(preview.result), FINAL_RADIUS)
            assert candidate_floor == initial_floor
            if attributes:
                assert floor_finish(PreviewInspection(preview.result).inspect()) == initial_finish
            old_ids = before["outputs"]["panel.floor"]["entities"]
            candidate_ids = preview.result["outputs"]["panel.floor"]["entities"]
            assert old_ids != candidate_ids
            assert client.inspect() == before
            receipt = preview.commit()
        final, final_floor = check_housing(client, FINAL_RADIUS)
        assert final == candidate and final_floor == initial_floor
        assert final["signed_volume"] < initial["signed_volume"]
        final_state = client.inspect()
        if attributes:
            assert floor_finish(final_state) == initial_finish
        finish_rejections = reject_finish_changes(client, goal) if attributes else None

        changed = copy.deepcopy(final_state["program"])
        panel = next(step for step in changed["steps"] if step["name"] == "panel")
        panel["action"]["operation"]["params"]["termination"]["depth"] = 0.1875
        rejected = {"floor_motion": reject(client, [{"command": "replace_program", "program": changed}],
                                           goal, "reject-floor-motion")}

        changed = copy.deepcopy(final_state["program"])
        panel = next(step for step in changed["steps"] if step["name"] == "panel")
        panel["action"]["operation"]["params"]["profile"]["radius"] = 0.1875
        hidden_commands = [{"command": "replace_program", "program": changed}]
        with client.prepare(hidden_commands, request_id="inspect-hidden-corner-motion") as preview:
            _, hidden_floor = check_housing(PreviewInspection(preview.result), FINAL_RADIUS)
            assert hidden_floor != final_floor
            assert len(hidden_floor) == len(final_floor)
            for axis in range(3):
                assert min(p[axis] for p in hidden_floor) == min(p[axis] for p in final_floor)
                assert max(p[axis] for p in hidden_floor) == max(p[axis] for p in final_floor)
        rejected["same_bounds_hidden_corner_motion"] = reject(client, hidden_commands, goal,
                                                               "reject-hidden-corners")

        changed = copy.deepcopy(final_state["program"])
        panel = next(step for step in changed["steps"] if step["name"] == "panel")
        panel["action"]["operation"]["params"]["name"] = "renamed_access_panel"
        rejected["hole_name_mismatch"] = reject(client, [{"command": "replace_program", "program": changed}],
                                                 boundary_goal("rim"), "reject-hole-name")
        wrong = boundary_goal()
        wrong["target"]["max_count"] = 2
        # Invalid authored cardinality must reject even though the actual output has one face.
        stable = client.inspect()
        try:
            with client.prepare(commands, goals=[wrong], request_id="reject-cardinality"):
                raise AssertionError("accepted non-exact authored face cardinality")
        except KernelError as error:
            rejected["wrong_cardinality"] = {"code": error.response.get("diagnostic", {}).get("code"),
                                              "published": False}
        assert client.inspect() == stable
        if attributes:
            rejected["finish_changes"] = finish_rejections

        original = client.call({"command": "get_mesh"})["mesh"]
        checkpoint = folder / "battery.native.json"
        ProgramDocument(client).save(checkpoint)
        ProgramDocument(client).load(checkpoint, detail="compact")
        assert_polymesh_f32_exact(original, client.call({"command": "get_mesh"})["mesh"])
        assert check_housing(client, FINAL_RADIUS) == (final, final_floor)
        if attributes:
            assert floor_finish(client.inspect()) == initial_finish
        replay = client.apply(commands, goals=[goal], request_id="battery-radius-protected")
        assert replay["receipt"]["replayed"] is True
        assert replay["receipt"]["goals"] == report
        assert replay["current_revision"] == receipt["current_revision"]
        assert check_housing(client, FINAL_RADIUS) == (final, final_floor)
        # The restored native source remains editable through a second protected edit.
        with client.prepare([{"command": "set_parameters", "values": {"corner_radius": INITIAL_RADIUS}}],
                            goals=[goal], request_id="battery-radius-restored") as preview:
            assert preview.result["goals"]["passed"] is True
            preview.commit()
        assert check_housing(client, INITIAL_RADIUS) == (initial, initial_floor)
        return {"executor": built["receipt"]["backend"], "adapter": capabilities.get("adapter"),
                "initial": initial, "revised": final, "boundary_goal": report,
                "goal_kind": goal["kind"], "floor_finish": initial_finish,
                "protected_floor_ids_regenerated": old_ids != candidate_ids,
                "private_candidate_independently_checked": True, "floor_positions_unchanged": True,
                "native_roundtrip_exact": True, "request_replayed_after_reopen": True,
                "editable_after_reopen": True, "rejections": rejected}, original


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--attributes", action="store_true", help="Protect authored floor finish as well as its boundary")
    args = parser.parse_args()
    prefix = "preserve-face-attributes-" if args.attributes else "preserve-face-boundary-"
    out = Path(tempfile.mkdtemp(prefix=prefix, dir=ROOT / "artifacts/local"))
    print(out, flush=True)
    reports, meshes = {}, []
    with tempfile.TemporaryDirectory(prefix="checkpoints-", dir=out) as scratch:
        for name in ["reference", "wgpu"]:
            folder = Path(scratch) / name
            folder.mkdir()
            reports[name], mesh = review(folder, reference=name == "reference", attributes=args.attributes)
            meshes.append(mesh)
    assert_polymesh_f32_exact(*meshes)
    assert reports["reference"]["revised"] == reports["wgpu"]["revised"]
    write_json(out / "summary.json", {"driver": "scripts/review_preserve_face_boundary.py",
               "cli_sha256": digest(BINARY), "source": str(SOURCE.relative_to(ROOT)),
               "source_sha256": digest(SOURCE), "identical_reference_gpu_meshes": True,
               "preserve_face_attributes": args.attributes,
               "reports": reports})
