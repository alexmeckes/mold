"""Automatic controls for ordinary indexed programs, with optional CPU replay."""
import math
import os
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))
from mold._legacy.mesh_editable import editable_box, editable_loft, editable_prism
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_program import Program, ProgramDocument, output_target

BINARY = os.environ.get("MESH_CLI") or os.environ.get("MESH_TEST_BINARY")
POINTS = [(0, 0), (2, 0), (0, 1)]
ROWS = [(0, 0, 0, 1), (2, .25, 0, .5)]


class EditableTests(unittest.TestCase):
    def source(self, program, names):
        self.assertIsInstance(program, Program)
        recipe = program.program()
        self.assertEqual(set(recipe["parameters"]), set(names))
        step, = recipe["steps"]
        self.assertEqual(step["name"], "body")
        self.assertEqual(step["action"]["kind"], "indexed_surface")
        return step["action"]["params"]

    def test_box(self):
        params = self.source(editable_box(2, 3, 4, material=7, max_rounding_error=0),
                             ("width", "depth", "height"))
        self.assertEqual(params["positions"][0][0], {"parameter": "width", "scale": -.5, "offset": 0})
        self.assertEqual(params["positions"][6][1], {"parameter": "depth", "scale": .5, "offset": 0})
        self.assertEqual(params["material"], 7)
        self.assertEqual(params["max_rounding_error"], 0)
        self.assertEqual(params["vertex_groups"]["row_1"], [4, 5, 6, 7])

    def test_prism_shared_coordinates(self):
        points = list(POINTS)
        p = editable_prism(points, 1)
        points[0] = (5, 6)
        params = self.source(p, ("x0", "y0", "x1", "y1", "x2", "y2", "height"))
        self.assertEqual(p.program()["parameters"]["x0"]["value"], 0)
        self.assertEqual(params["positions"][3], [{"parameter": k} for k in ("x0", "y0", "height")])
        self.assertEqual(params["positions"][3][:2], params["positions"][0][:2])

    def test_loft_affine_without_snapping(self):
        p = editable_loft(ROWS, sides=8)
        params = self.source(p, ("z0", "radius0", "z1", "radius1"))
        self.assertEqual(params["positions"][10][0],
                         {"parameter": "radius1", "scale": math.cos(math.pi / 2), "offset": .25})
        self.assertEqual(params["positions"][10][2], {"parameter": "z1"})
        self.assertEqual(len(params["face_groups"]["side"]), 16)

    def test_budgets_and_input_domain(self):
        points = [(math.cos(i * math.tau / 31), math.sin(i * math.tau / 31)) for i in range(31)]
        self.assertEqual(len(editable_prism(points, 1).program()["parameters"]), 63)
        rows = [(i, 0, 0, 1) for i in range(32)]
        self.assertEqual(len(editable_loft(rows, sides=64).program()["parameters"]), 64)
        for bad in (True, "1", 2**53 + 1, math.nan, math.inf, 10**500):
            with self.assertRaises(ValueError):
                editable_box(bad, 1, 2)
            with self.assertRaises(ValueError):
                editable_prism([*POINTS, (0, bad)], 1)
            with self.assertRaises(ValueError):
                editable_loft([ROWS[0], (1, bad, 0, 1)], sides=8)
        for sides in (3., True, 2, 65):
            with self.assertRaises(ValueError):
                editable_loft(ROWS, sides=sides)
        for invalid in (rows + [(32, 0, 0, 1)], ROWS[::-1], [ROWS[0], (2, 1)],
                        [ROWS[0], (2, 0, 0, 0)], ROWS[:1]):
            with self.assertRaises(ValueError):
                editable_loft(invalid, sides=4)
        for invalid in (points + [(1, 1)], POINTS[:2], [*POINTS, (1, 2, 3)]):
            with self.assertRaises(ValueError):
                editable_prism(invalid, 1)
        with self.assertRaises(ValueError):
            editable_prism(POINTS, -1)
        with self.assertRaises(ValueError):
            editable_box(1, 0, 1)
        with self.assertRaises(ValueError):
            editable_box(1, 1, 1, coordinate_bound=2**53 + 1)


@unittest.skipUnless(BINARY, "Set MESH_CLI to run the native CPU checks")
class NativeEditableTests(unittest.TestCase):
    def test_reopen_edit_and_atomic_rejection(self):
        cases = [
            (editable_box(2, 3, 4), 4, dict(width=4, height=2), [2, 1.5, 2], dict(depth=-1)),
            (editable_prism(POINTS, 1), 3, dict(x1=3, height=2), [3, 1, 2], dict(x1=0)),
            (editable_loft(ROWS, sides=8), 8, dict(z1=3, radius1=2), [2.25, 2, 3], dict(radius0=0)),
        ]
        scratch = ROOT / "artifacts/local"
        scratch.mkdir(parents=True, exist_ok=True)
        for program, count, edit, bounds, invalid in cases:
            with self.subTest(edit=edit), tempfile.TemporaryDirectory(dir=scratch) as directory:
                path = Path(directory) / "model.mesh"
                with Client(BINARY, reference=True) as c:
                    doc = ProgramDocument(c)
                    doc.build(program)
                    doc.save(path)
                with Client(BINARY, reference=True) as c:
                    doc = ProgramDocument(c)
                    doc.load(path)
                    doc.set_parameters(**edit)
                    before = doc.inspect()
                    self.assertEqual(before["mesh"]["bounds"]["max"], bounds)
                    self.assertEqual(before["mesh"]["boundary_edges"], 0)
                    c.resolve_target(output_target("body", "vertices.group_row_1", "vertex", count=count))
                    with self.assertRaises(RuntimeError):
                        doc.set_parameters(**invalid)
                    self.assertEqual(doc.inspect(), before)

    def test_native_rounding_guard(self):
        with Client(BINARY, reference=True) as c:
            doc = ProgramDocument(c)
            doc.build(editable_box(2, 3, 4, max_rounding_error=0))
            before = doc.inspect()
            with self.assertRaises(RuntimeError):
                doc.set_parameters(height=.1)
            self.assertEqual(doc.inspect(), before)


if __name__ == "__main__":
    unittest.main()
