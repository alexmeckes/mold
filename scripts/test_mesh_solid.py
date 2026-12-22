#!/usr/bin/env python3
"""Focused solid SDK checks against an existing release CLI, explicit CPU reference."""
import hashlib
import json
import math
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk" / "python"))
from mold._legacy.mesh_kernel import Client, KernelError
from mold._legacy.mesh_program import output_target
from mold._legacy.mesh_solid import (Parameter, Plane, Polygon, Rectangle, RegularPolygon,
                        RoundedRectangle, Section, Sketch, Slot, SolidDocument, SolidProgram)


class SolidEncodingTests(unittest.TestCase):
    def test_native_shapes_affine_refs_and_no_coordinate_rounding(self):
        radius = Parameter("radius", .1, .05, .15)
        p = (SolidProgram().sketch("section", Sketch(
            RoundedRectangle((2, 1), radius), {"slot": Slot(.5, .2),
                                              "nut": RegularPolygon(radius, center=(.5, 0))}))
            .extrude("body", "section", radius.ref(scale=2, offset=.01),
                     plane=Plane.xy((radius.ref(scale=-1, offset=.123456789123), 0, 0))))
        native = p.program()
        self.assertEqual(native["parameters"], {"radius": {"value": .1, "min": .05, "max": .15}})
        definition, append, placement, extrusion = [step["action"] for step in native["steps"]]
        self.assertEqual(definition["kind"], "define_profile")
        self.assertEqual(definition["outer"]["kind"], "rounded_rectangle")
        self.assertEqual([hole["shape"]["kind"] for hole in definition["holes"]],
                         ["slot", "regular_polygon"])
        self.assertEqual(append, {"kind": "append_profile_resource", "profile": "section"})
        self.assertEqual(placement["operation"]["offset"][0],
                         {"parameter": "radius", "scale": -1, "offset": .123456789123})
        self.assertEqual(extrusion["operation"]["height"],
                         {"parameter": "radius", "scale": 2, "offset": .01})
        self.assertEqual(extrusion["target"], output_target("body__profile", "faces", "face", count=1))

    def test_fixed_orthonormal_basis_and_handedness(self):
        for bad in (((1, 0, 0), (1, 0, 0)), ((2, 0, 0), (0, 1, 0)),
                    ((float("nan"), 0, 0), (0, 1, 0)),
                    ((Parameter("axis", 1, .5, 1.5), 0, 0), (0, 1, 0))):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                Plane(axis_u=bad[0], axis_v=bad[1])
        self.assertEqual(Plane.xz()._placement()["matrix"], [[1, 0, 0], [0, 0, -1], [0, 1, 0]])
        self.assertEqual(Plane.yz()._placement()["matrix"], [[0, 0, 1], [1, 0, 0], [0, 1, 0]])


class NativeSolidTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.binary = ROOT / "target" / "release" / "mesh-cli"
        if not cls.binary.is_file():
            raise unittest.SkipTest("existing release CLI required; no Rust builds performed")
        local = ROOT / "artifacts" / "local"
        local.mkdir(exist_ok=True)
        cls.out = Path(tempfile.mkdtemp(prefix="solid-sdk-test-", dir=local))
        cls.report = {"binary_sha256": hashlib.sha256(cls.binary.read_bytes()).hexdigest(),
                      "executor": "explicit-reference", "cases": {}}

    @classmethod
    def tearDownClass(cls):
        (cls.out / "summary.json").write_text(json.dumps(cls.report, indent=2) + "\n")
        print("Solid SDK native results:", cls.out)

    def client(self):
        return Client(self.binary, reference=True)

    def closed(self, mesh, volume):
        self.assertEqual(mesh["boundary_edges"], 0)
        self.assertEqual(mesh["components"], 1)
        # Compare six relative decimal places to analytic sampled geometry;
        # ordinary native positions/recipes remain f32 and are not adjusted.
        self.assertAlmostEqual(mesh["signed_volume"] / volume, 1, places=6)

    def bounds(self, mesh, lo, hi):
        for actual, expected in zip(mesh["bounds"]["min"] + mesh["bounds"]["max"], list(lo) + list(hi)):
            self.assertAlmostEqual(actual, expected, places=6)

    def role_face(self, client, mesh, step, role):
        resolved = client.resolve_target(output_target(step, role, "face", count=1))
        face_id = resolved["candidates"][0]["entity"]["id"]
        return next(face for face in mesh["face_details"] if face["id"] == face_id)

    def test_extrusion_default_cardinal_and_arbitrary_world_frames(self):
        cases = {
            "xy": (Plane(), (-1, -.5, 0), (1, .5, .25), (0, 0, 1)),
            "xz": (Plane.xz((0, 0, 1)), (-1, -.25, .5), (1, 0, 1.5), (0, -1, 0)),
            "yz": (Plane.yz((1, 0, 0)), (1, -1, -.5), (1.25, 1, .5), (1, 0, 0)),
            "oblique": (Plane((0, 0, 0), (.6, .8, 0), (0, 0, 1)),
                        (-.6, -.95, -.5), (.8, .8, .5), (.8, -.6, 0)),
        }
        for name, (plane, lo, hi, normal) in cases.items():
            with self.subTest(name=name), self.client() as client:
                client.describe_operation("extrude_profile")
                client.describe_operation("transform")
                doc = SolidDocument(client)
                result = doc.build(SolidProgram().sketch("section", Sketch(Rectangle((2, 1))))
                                   .extrude("body", "section", .25, plane=plane))
                self.assertEqual(result["receipt"]["backend"], "explicit-reference")
                mesh = doc.inspect()["mesh"]
                self.closed(mesh, .5)
                self.bounds(mesh, lo, hi)
                for actual, expected in zip(self.role_face(client, mesh, "body", "top")["normal"], normal):
                    self.assertAlmostEqual(actual, expected, places=6)
                self.report["cases"][name] = {"bounds": mesh["bounds"], "signed_volume": mesh["signed_volume"]}

    def test_sampled_native_shape_defaults(self):
        radius = .1
        shapes = {
            "rounded": (RoundedRectangle((2, 1), radius),
                        2 - 4*radius**2 + 8*radius**2*math.sin(math.pi/8), 20),
            "slot": (Slot(2, 1), 1 + 8*.25*math.sin(math.pi/8), 18),
            "polygon": (RegularPolygon(1), 3*math.sin(math.pi/3), 6),
        }
        for name, (shape, area, corners) in shapes.items():
            with self.subTest(name=name), self.client() as client:
                doc = SolidDocument(client)
                doc.build(SolidProgram().sketch("section", Sketch(shape)).extrude("body", "section", .25))
                mesh = doc.inspect()["mesh"]
                self.closed(mesh, area*.25)
                self.assertEqual(mesh["faces"], corners + 2)
                self.report["cases"][name] = {"signed_volume": mesh["signed_volume"], "faces": mesh["faces"]}

    def test_revolve_radial_z_default_and_partial_start_end(self):
        for name, angle, segments in (("full_turn", 360, 32), ("quarter_turn", 90, 8)):
            with self.subTest(name=name), self.client() as client:
                client.describe_operation("revolve")
                doc = SolidDocument(client)
                p = SolidProgram().sketch("section", Sketch(Polygon([(1, 0), (2, 0), (2, 3), (1, 3)])))
                if name == "full_turn":
                    p.revolve("body", "section")
                else:
                    p.revolve("body", "section", angle_degrees=angle, segments=segments)
                doc.build(p)
                mesh = doc.inspect()["mesh"]
                volume = segments/2 * math.sin(math.radians(angle)/segments) * (4-1) * 3
                self.closed(mesh, volume)
                if name == "full_turn":
                    self.bounds(mesh, (-2, -2, 0), (2, 2, 3))
                else:
                    self.bounds(mesh, (0, 0, 0), (2, 2, 3))
                    for role, expected in (("start_cap", (0, -1, 0)), ("end_cap", (-1, 0, 0))):
                        normal = self.role_face(client, mesh, "body", role)["normal"]
                        for actual, target in zip(normal, expected):
                            self.assertAlmostEqual(actual, target, places=6)
                self.report["cases"][name] = {"signed_volume": mesh["signed_volume"], "bounds": mesh["bounds"]}

    def test_holed_loft_reopen_parameter_edit_and_atomic_native_rejection(self):
        height = Parameter("height", .75, .5, 1)
        p = (SolidProgram().sketch("base", Sketch(Rectangle((3, 2)), {"bore": Rectangle((.5, .5))}))
             .sketch("tip", Sketch(Rectangle((2, 1)), {"bore": Rectangle((.5, .5))}))
             .loft("body", [Section("base"), Section("tip", Plane.xy((0, 0, height)))], material=3))
        source = self.out / "loft.native.json"
        with self.client() as client:
            client.describe_operation("loft_resources")
            client.describe_command("apply")
            client.call({"command": "schema"})
            doc = SolidDocument(client)
            build = doc.build(p)
            before = doc.inspect()
            self.closed(before["mesh"], .75*(6-2.5+1/3-.25))
            self.assertTrue(all(face["material"] == 3 for face in before["mesh"]["face_details"]))
            doc.save(source)
        # A separate process reopens only the native file, then changes retained parameters.
        with self.client() as client:
            doc = SolidDocument(client)
            doc.load(source)
            self.assertEqual(doc.inspect()["mesh"], before["mesh"])
            edit = doc.set_parameters(height=1)
            after = doc.inspect()
            self.closed(after["mesh"], 6-2.5+1/3-.25)
            self.bounds(after["mesh"], (-1.5, -1, 0), (1.5, 1, 1))
            client.resolve_target(output_target("body", "hole_walls.bore", "face", count=4))
            top = self.role_face(client, after["mesh"], "body", "end_cap")
            self.assertEqual(top["hole_names"], ["bore"])
            with self.assertRaises(KernelError):
                doc.set_parameters(height=2)
            rejected = doc.inspect()
            self.assertEqual(rejected["revision"], after["revision"])
            self.assertEqual(rejected["program"], after["program"])
            self.assertEqual(rejected["mesh"], after["mesh"])
            doc.save(self.out / "loft-edited.native.json")
            doc.export_obj(self.out / "loft.obj")
            self.report["cases"]["loft_reopened_edit"] = {
                "build_backend": build["receipt"]["backend"], "edit_backend": edit["receipt"]["backend"],
                "height_before": .75, "height_after": 1, "mesh": after["mesh"]["bounds"],
                "signed_volume": after["mesh"]["signed_volume"], "atomic_rejection": True}

    def test_unsupported_native_inputs_reject_without_publishing(self):
        mismatched = (SolidProgram().sketch("a", Sketch(Rectangle((2, 1))))
                      .sketch("b", Sketch(RegularPolygon(1)))
                      .loft("body", [Section("a"), Section("b", Plane.xy((0, 0, 1)))]))
        holed_turn = (SolidProgram().sketch("a", Sketch(Rectangle((1, 2), center=(2, 0)),
                                                         {"hole": Rectangle((.2, .2), center=(2, 0))}))
                      .revolve("body", "a"))
        crossing = (SolidProgram().sketch("a", Sketch(Rectangle((2, 1))))
                    .revolve("body", "a"))
        for name, program in (("mismatched_loops", mismatched), ("holed_revolve", holed_turn),
                              ("axis_crossing", crossing)):
            with self.subTest(name=name), self.client() as client:
                doc = SolidDocument(client)
                before = doc.inspect()
                with self.assertRaises(KernelError):
                    doc.build(program)
                after = doc.inspect()
                self.assertEqual(after["revision"], before["revision"])
                self.assertEqual(after["mesh"], before["mesh"])
                self.report["cases"][name] = {"rejected_without_publication": True}


if __name__ == "__main__":
    unittest.main()
