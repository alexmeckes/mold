#!/usr/bin/env python3
"""Focused native program SDK checks using an existing CLI; never builds Rust."""
import json
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk" / "python"))
from mold._legacy.mesh_kernel import Client, KernelError
from mold._legacy.mesh_program import Parameter, Program, ProgramDocument, output_target
from mold._legacy.mesh_profile import Parameter as ProfileParameter, ProfileDocument, Sketch


class ProgramTests(unittest.TestCase):
    def test_parameters_targets_and_legacy_identity(self):
        self.assertIs(ProfileParameter, Parameter)
        height = Parameter("height", .12, .08, .2)
        p = Program().add("box", "box", size=[height, height.ref(scale=2, offset=.01), .1])
        native = p.program()
        self.assertEqual(native["parameters"]["height"]["value"], .12)
        self.assertEqual(native["steps"][0]["action"]["size"][1],
                         {"parameter": "height", "scale": 2, "offset": .01})
        with self.assertRaises(ValueError):
            Program().add("box", "box", size=[height, Parameter("height", .13, .08, .2), .1]).program()
        with self.assertRaises(ValueError):
            output_target("box", "faces", "face")

    def test_reuse_named_boolean_operand_and_revise_saved_part(self):
        binary = ROOT / "target/release/mesh-cli"
        if not binary.is_file():
            self.skipTest("existing release CLI required")
        span = Parameter("span", .5, .25, .75)
        slot = Program(parameters=[span]).add("tool", "box", size=[{"parameter": "span"}, .25, 2])
        part = (Program().body("slot", slot).add("blank", "box", size=[4, 2, 1])
                .boolean_body("left", "difference", "slot", offset=(-1, 0, 0))
                .boolean_body("right", "difference", "slot", offset=(1, 0, 0)))
        with tempfile.TemporaryDirectory(dir=ROOT / "artifacts/local") as scratch:
            native = Path(scratch) / "plate.mesh"
            with Client(binary, reference=True) as client:
                doc = ProgramDocument(client)
                doc.build(part)
                self.assertAlmostEqual(doc.inspect()["mesh"]["signed_volume"], 8 - 2*.5*.25)
                doc.save(native)
            with Client(binary, reference=True) as client:
                doc = ProgramDocument(client)
                doc.load(native)
                doc.set_parameters(span=.75)
                mesh = doc.inspect()["mesh"]
                self.assertEqual((mesh["components"], mesh["euler_characteristic"]), (1, -2))
                self.assertAlmostEqual(mesh["signed_volume"], 8 - 2*.75*.25)

    def test_native_revolve_parameter_edit(self):
        binary = ROOT / "target" / "release" / "mesh-cli"
        if not binary.is_file():
            self.skipTest("existing release CLI required; no Rust builds performed")
        program = (Program()
            .add("section", "profile", outer={"kind": "rectangle", "size": [.02, .08], "center": [.04, 0]}, holes=[])
            .edit("turn", output_target("section", "faces", "face", count=1), "revolve",
                  axis_origin=[0, 0, 0], axis_direction=[0, 1, 0],
                  angle_degrees=Parameter("angle", 270, 180, 300), segments=12))
        with Client(binary, reference=True) as client:
            client.describe_operation("revolve")
            doc = ProgramDocument(client)
            self.assertEqual(doc.build(program)["receipt"]["backend"], "explicit-reference")
            doc.set_parameters(angle=240)
            self.assertEqual(doc.inspect()["program"]["parameters"]["angle"]["value"], 240)

    def test_native_sweep_reopen_edit_export_and_profile_compatibility(self):
        binary = ROOT / "target" / "release" / "mesh-cli"
        if not binary.is_file():
            self.skipTest("existing release CLI required; no Rust builds performed")
        local = ROOT / "artifacts" / "local"
        local.mkdir(exist_ok=True)
        out = Path(tempfile.mkdtemp(prefix="program-sdk-test-", dir=local))
        height = Parameter("height", .12, .08, .2)
        program = (Program()
            .add("section", "profile", outer={"kind": "rectangle", "size": [.04, .02], "center": [0, 0]}, holes=[])
            .edit("tube", output_target("section", "faces", "face", count=1), "sweep",
                  path=[[0, 0, 0], [0, 0, height]], initial_up=[0, 1, 0], twist_degrees=0)
            .edit("finish", output_target("tube", "end_cap", "face", count=1), "set_material", material=3))
        with Client(binary, reference=True) as client:
            client.describe_operation("sweep")
            client.describe_command("apply")
            doc = ProgramDocument(client)
            build = doc.build(program)
            doc.save(out / "source.native.json")
        with Client(binary, reference=True) as client:
            doc = ProgramDocument(client)
            doc.load(out / "source.native.json")
            before = doc.inspect()["revision"]
            with self.assertRaises(KernelError):
                doc.set_parameters(height=.4)
            self.assertEqual(doc.inspect()["revision"], before)
            edit = doc.set_parameters(height=.16)
            self.assertEqual(doc.inspect()["program"]["parameters"]["height"]["value"], .16)
            target = output_target("tube", "end_cap", "face", count=1)
            client.resolve_target(target)
            doc.save(out / "edited.native.json")
            doc.export_obj(out / "tube.obj")
            doc.export_glb(out / "tube.glb")
        vertices = [[float(n) for n in line.split()[1:]] for line in
                    (out / "tube.obj").read_text().splitlines() if line.startswith("v ")]
        extents = [max(v[i] for v in vertices) - min(v[i] for v in vertices) for i in range(3)]
        for actual, expected in zip(extents, [.04, .02, .16]):
            self.assertAlmostEqual(actual, expected, places=7)
        self.assertEqual((out / "tube.glb").read_bytes()[:4], b"glTF")
        # Legacy imports, sketch program and document build remain valid.
        with Client(binary, reference=True) as client:
            doc = ProfileDocument(client)
            doc.build(Sketch([(0, 0), (.04, 0), (.04, .02), (0, .02)]),
                      Parameter("thickness", .01, .005, .02))
            doc.set_parameters(thickness=.015)
            self.assertEqual(doc.inspect()["program"]["parameters"]["thickness"]["value"], .015)
        (out / "summary.json").write_text(json.dumps({"build_backend": build["receipt"]["backend"],
            "edit_backend": edit["receipt"]["backend"], "obj_extents": extents,
            "fresh_reopen_edit_export": True, "legacy_profile": True}, indent=2) + "\n")
        print("SDK native results:", out)


if __name__ == "__main__":
    unittest.main()
