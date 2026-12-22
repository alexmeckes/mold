#!/usr/bin/env python3
"""Parallel section encoding and explicit-reference native persistence checks."""
import json
import itertools
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk" / "python"))
from mold._legacy.mesh_sections import parallel_loft
from mold._legacy.mesh_solid import Parameter, Rectangle, RegularPolygon, Sketch, SolidDocument
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_program import output_target


class SectionTests(unittest.TestCase):
    def test_affine_origins_stations_and_shapes(self):
        h = Parameter("height", 2, 1, 3)
        x = Parameter("x", .125678912345, 0, 1)
        p = parallel_loft([(0, RegularPolygon(1)),
                           (h.ref(scale=2, offset=.1), RegularPolygon(h, center=(x, 0)))],
                          plane="xz", origin=(x, 4)).program()
        last = p["steps"][-1]["action"]["sections"][-1]
        self.assertEqual(last["origin"], [{"parameter": "x"},
            {"parameter": "height", "scale": -2, "offset": -.1}, 4])
        self.assertEqual(p["parameters"]["x"]["value"], .125678912345)
        self.assertEqual(p["steps"][0]["action"]["outer"]["rotation_degrees"], 0)
        for kwargs in ({"plane": "bad"}, {"origin": (0, 0, 0)}):
            with self.assertRaises(ValueError):
                parallel_loft([], **kwargs)

    def test_bounded_generators_and_coordinate_guards(self):
        consumed = []
        def endless():
            for i in itertools.count():
                consumed.append(i)
                yield (i, Rectangle((1, 1)))
        with self.assertRaises(ValueError):
            parallel_loft(endless())
        self.assertEqual(len(consumed), 33)
        for bad in (True, float("inf"), 9007199254740993,
                    {"parameter": "undeclared"}):
            with self.subTest(value=bad), self.assertRaises(ValueError):
                parallel_loft([(0, Rectangle((1, 1))), (bad, Rectangle((1, 1)))], plane="xz")
            with self.subTest(origin=bad), self.assertRaises(ValueError):
                parallel_loft([(0, Rectangle((1, 1))), (1, Rectangle((1, 1)))], origin=(bad, 0))
        with self.assertRaises(ValueError):
            parallel_loft([(0, Rectangle((1, 1)))], origin=itertools.repeat(0))

    def test_native_frames_holes_export_edit_reopen(self):
        binary = ROOT / "target" / "release" / "mesh-cli"
        if not binary.is_file():
            self.skipTest("existing release CLI required")
        local = ROOT / "artifacts" / "local"
        local.mkdir(exist_ok=True)
        out = Path(tempfile.mkdtemp(prefix="sections-sdk-", dir=local))
        h = Parameter("height", 1, .5, 2)
        r = Parameter("radius", 1, .8, 1.2)
        offset = Parameter("offset", 3, 2, 4)
        records = []
        for plane, bounds in (("xy", ([2, 1, 0], [4, 3, 1])),
                              ("xz", ([2, -1, 1], [4, 0, 3])),
                              ("yz", ([0, 2, 1], [1, 4, 3]))):
            sketch = Sketch(RegularPolygon(r, sides=4),
                            {"bore": Rectangle((.2, .2))})
            # Rectangle gives exact independent bounds; the polygon is separately
            # checked with a real native build for orientation and radius edits.
            profile = Sketch(Rectangle((2, 2)), {"bore": Rectangle((.2, .2))})
            program = parallel_loft([(0, profile), (h, profile)], plane=plane,
                                    origin=(offset, 2))
            source = out / (plane + ".native.json")
            with Client(binary, reference=True) as client:
                client.describe_operation("loft_resources")
                client.describe_command("apply")
                client.call({"command": "schema"})
                doc = SolidDocument(client)
                build = doc.build(program)
                mesh = doc.inspect()["mesh"]
                self.assertEqual(mesh["bounds"], {"min": bounds[0], "max": bounds[1]})
                self.assertAlmostEqual(mesh["signed_volume"], 3.96, places=6)
                self.assertEqual(mesh["boundary_edges"], 0)
                client.resolve_target(output_target("body", "hole_walls.bore", "face", count=4))
                client.resolve_target(output_target("body", "end_cap", "face", count=1))
                doc.export_obj(out / (plane + "-initial.obj"))
                doc.save(source)
            with Client(binary, reference=True) as client:
                doc = SolidDocument(client)
                doc.load(source)
                self.assertEqual(doc.inspect()["mesh"], mesh)
                edit = doc.set_parameters(height=2, offset=4)
                edited = doc.inspect()["mesh"]
                self.assertAlmostEqual(edited["signed_volume"], 7.92, places=5)
                doc.export_obj(out / (plane + "-edited.obj"))
                doc.save(out / (plane + "-edited.native.json"))
                records.append({"plane": plane, "build_backend": build["receipt"]["backend"],
                                "edit_backend": edit["receipt"]["backend"], "bounds": edited["bounds"]})
            with Client(binary, reference=True) as client:
                doc = SolidDocument(client)
                doc.load(out / (plane + "-edited.native.json"))
                self.assertEqual(doc.inspect()["mesh"], edited)
                doc.export_obj(out / (plane + "-reopened.obj"))
        with Client(binary, reference=True) as client:
            doc = SolidDocument(client)
            doc.build(parallel_loft([(0, sketch), (h, sketch)]))
            doc.set_parameters(radius=1.2)
            polygon_mesh = doc.inspect()["mesh"]
            self.assertEqual(polygon_mesh["boundary_edges"], 0)
            for actual, expected in zip(polygon_mesh["bounds"]["min"] + polygon_mesh["bounds"]["max"],
                                        [-1.2, -1.2, 0, 1.2, 1.2, 1]):
                self.assertAlmostEqual(actual, expected, places=6)
            positions = list(polygon_mesh["vertex_details"].values())
            self.assertTrue(any(abs(p[0] - 1.2) < 1e-6 and abs(p[1]) < 1e-6 for p in positions))
        (out / "summary.json").write_text(json.dumps({"executor": "explicit-reference", "cases": records}, indent=2))
        print("Section SDK native results:", out)


if __name__ == "__main__":
    unittest.main()
