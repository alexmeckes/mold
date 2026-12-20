#!/usr/bin/env python3
"""Symmetric outline syntax plus actual native regeneration/reopen checks."""
import hashlib
import itertools
import json
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk" / "python"))
from mold._legacy.mesh_kernel import Client, KernelError
from mold._legacy.mesh_outline import mirrored_polygon
from mold._legacy.mesh_program import Parameter, ProgramDocument, output_target
from mold._legacy.mesh_solid import Plane, Sketch, SolidProgram


class OutlineTests(unittest.TestCase):
    def test_reflection_keeps_affine_controls_and_authored_literals(self):
        width = Parameter("width", .34, .1, .6)
        shape = mirrored_polygon([(width.ref(2, .123456789123), 0), (width, 1)])
        native = SolidProgram().sketch("outline", Sketch(shape)).program()
        points = native["steps"][0]["action"]["outer"]["points"]
        self.assertEqual(points[0][0], {"parameter": "width", "scale": 2, "offset": .123456789123})
        self.assertEqual(points[-1][0], {"parameter": "width", "scale": -2, "offset": -.123456789123})
        self.assertEqual(points[-2][0], {"parameter": "width", "scale": -1, "offset": 0})
        self.assertIn("width", native["parameters"])

    def test_axis_endpoints_and_v_reflection(self):
        self.assertEqual(mirrored_polygon([(0, 0), (1, 0), (0, 1)]).points,
                         ((0, 0), (1, 0), (0, 1), (-1, 0)))
        self.assertEqual(mirrored_polygon([(0, 1), (1, 1)], axis="v").points,
                         ((0, 1), (1, 1), (1, -1), (0, -1)))
        zero = Parameter("zero_now", 0, -.1, .1)
        self.assertEqual(len(mirrored_polygon([(zero, 0), (1, 1)]).points), 4)
        raw = {"parameter": "width", "scale": .5, "offset": .0123456789123}
        shape = mirrored_polygon([(raw, 0), (1, 1)])
        self.assertEqual(shape.points[-1][0], dict(raw, scale=-.5, offset=-.0123456789123))
        self.assertEqual(raw["scale"], .5)

    def test_bad_inputs_and_native_vertex_budget(self):
        for chain, kwargs in [([], {}), ([(0, 0), (0, 1)], {}),
                              ([(1, 0, 0), (1, 1)], {}),
                              ([(True, 0), (1, 1)], {}),
                              ([(float("nan"), 0), (1, 1)], {}),
                              ([(2**53 + 1, 0), (1, 1)], {}),
                              ([(Parameter("bad", 2, 0, 1), 0), (1, 1)], {}),
                              ([(Parameter("", 1, 0, 2), 0), (1, 1)], {}),
                              ([({"parameter": "", "scale": 1}, 0), (1, 1)], {}),
                              ([(Parameter("p", 1, 0, 2).ref(scale=2**53+1), 0), (1, 1)], {}),
                              ([itertools.repeat(1), (1, 1)], {}),
                              ([(1, 0), (1, 1)], {"axis": "x"}),
                              ([(1, i) for i in range(33)], {})]:
            with self.subTest(chain=chain, kwargs=kwargs), self.assertRaises(ValueError):
                mirrored_polygon(chain, **kwargs)

    def test_native_doorway_edit_reopen_and_atomic_rejection(self):
        binary = ROOT / "target" / "release" / "mesh-cli"
        self.assertTrue(binary.is_file(), "build the release CLI first")
        local = ROOT / "artifacts" / "local"
        local.mkdir(exist_ok=True)
        out = Path(tempfile.mkdtemp(prefix="outline-sdk-", dir=local))
        outer = Parameter("outer_half_width", .9, .7, 1.5)
        inner = Parameter("opening_half_width", .65, .3, 1.6)
        # Right half: outer lintel, outside down to floor, inside up to lintel.
        outline = mirrored_polygon([(.75, 2.4), (outer, 2.25), (outer, 0),
                                    (inner, 0), (inner, 1.95), (.55, 2.05)])
        program = (SolidProgram().sketch("outline", Sketch(outline))
                   .extrude("frame", "outline", .3, plane=Plane.xz((0, .15, 0))))
        with Client(binary, reference=True) as client:
            client.describe_operation("extrude_profile")
            doc = ProgramDocument(client)
            doc.build(program)
            initial = doc.inspect()
            mesh = initial["mesh"]
            self.assertEqual((mesh["components"], mesh["boundary_edges"]), (1, 0))
            self.assertAlmostEqual(mesh["signed_volume"], .49275, places=6)
            doc.export_obj(out / "initial.obj")
            client.resolve_target(output_target("frame", "top", "face", count=1))
            doc.set_parameters(outer_half_width=1.0)
            edited = doc.inspect()
            self.assertAlmostEqual(edited["mesh"]["bounds"]["min"][0], -1, places=6)
            self.assertAlmostEqual(edited["mesh"]["bounds"]["max"][0], 1, places=6)
            # Width crossing self-intersects; unchanged native guards reject it.
            with self.assertRaises(KernelError):
                doc.set_parameters(opening_half_width=1.4)
            self.assertEqual(doc.inspect(), edited)
            doc.save(out / "native.mesh.json")
            doc.export_obj(out / "before.obj")
        with Client(binary, reference=True) as client:
            doc = ProgramDocument(client)
            doc.load(out / "native.mesh.json")
            self.assertEqual(doc.inspect()["mesh"], edited["mesh"])
            doc.export_obj(out / "reopened.obj")
            self.assertEqual((out / "before.obj").read_bytes(), (out / "reopened.obj").read_bytes())
            doc.set_parameters(outer_half_width=.9)
            restored = doc.inspect()["mesh"]
            for key in ("bounds", "components", "boundary_edges", "signed_volume", "triangles"):
                self.assertEqual(restored[key], initial["mesh"][key])
            doc.export_obj(out / "restored.obj")
            geometry = lambda path: [line for line in path.read_text().splitlines()
                                     if line.startswith(("v ", "vt ", "vn ", "f "))]
            self.assertEqual(geometry(out / "initial.obj"), geometry(out / "restored.obj"))
            doc.set_parameters(outer_half_width=1.)
            doc.export_obj(out / "after.obj")
            self.assertEqual(geometry(out / "before.obj"), geometry(out / "after.obj"))
        (out / "summary.json").write_text(json.dumps({
            "executor": "explicit CPU reference", "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
            "initial_volume": mesh["signed_volume"], "native_reopen": True,
            "editable_after_reopen": True, "byte_identical_export": True,
            "self_intersection_rejected_atomically": True}, indent=2) + "\n")
        print("Outline SDK reference evidence:", out)


if __name__ == "__main__":
    unittest.main()
