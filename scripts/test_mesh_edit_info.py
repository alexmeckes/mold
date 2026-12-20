"""Discovery from full ordinary snapshots and an optional CPU checkpoint."""
from copy import deepcopy
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))
from mold._legacy.mesh_edit_info import edit_info, select_step
from mold._legacy.mesh_editable import editable_box, editable_loft, editable_prism
from mold._legacy.mesh_grid_solid import height_grid_solid
from mold._legacy.mesh_indexed import indexed_surface
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_program import Parameter, Program, ProgramDocument
from mold._legacy.mesh_surface_plan import SurfacePlan

BINARY = os.environ.get("MESH_CLI") or os.environ.get("MESH_TEST_BINARY")


def snapshot(program):
    return dict(document_id="part", revision=2**64 - 1, program=program.program())


class EditInfoTests(unittest.TestCase):
    def test_compact_controls_include_count_axis_and_exact_position(self):
        source = snapshot(editable_prism([(-.5, -.3), (.42, -.3), (.42, .23), (-.5, .23)], .2))
        before = deepcopy(source)
        view = edit_info(source, detail="compact", limit=256)
        self.assertEqual(view["revision"], 2**64-1)
        self.assertEqual(view["truncated"], {})
        self.assertNotIn("levels", view)
        for index, y in [(1, -.3), (2, .23)]:
            self.assertEqual(view["controls"][f"x{index}"],
                             dict(value=.42, count=2, axes={"x": 2}, at=dict(x=.42, y=y)))
        limited = edit_info(source, detail="compact", limit=1)
        self.assertEqual(limited["truncated"], {"step_bindings": 8})
        self.assertEqual(limited["controls"]["x2"], {"value": .42})
        self.assertEqual(len(limited["controls"]), 9)
        self.assertEqual(before, source)
        self.assertEqual(edit_info(source, detail="full"), edit_info(source))
        with self.assertRaisesRegex(ValueError, "detail"):
            edit_info(source, detail="unknown")

    def test_compact_literal_mesh_keeps_selection_hints(self):
        source = snapshot(Program().add("body", height_grid_solid(
            [0, .5, 1], [0, 1], [[.2, .4, .2], [.25, .3, .25]], bottom=0,
            diagonal="southwest_northeast")))
        full = edit_info(source, limit=2)
        view = edit_info(source, detail="compact", limit=2)
        self.assertEqual(view["controls"], {})
        for key in ("levels", "vertex_groups", "face_groups", "selectors", "truncated"):
            self.assertEqual(view[key], full[key])
        self.assertIn("levels.z", view["truncated"])

    def test_equal_parameters_have_different_source_locations(self):
        source = snapshot(editable_loft([(0, 0, 0, 1), (2, 0, 0, 1)], sides=8))
        original = deepcopy(source)
        info = edit_info(source)
        self.assertEqual(source, original)
        self.assertEqual(json.loads(json.dumps(info, allow_nan=False)), info)
        self.assertEqual((info["document_id"], info["revision"], info["step"]),
                         ("part", 2**64 - 1, "body"))
        self.assertEqual(info["parameters"], dict(radius0=1, radius1=1, z0=0, z1=2))
        for i, z in enumerate([0, 2]):
            # sin(0) is exactly zero. cos(pi/2) is small but nonzero.
            self.assertEqual(info["step_bindings"][f"radius{i}"],
                             dict(axes=dict(x=8, y=7), count=8, at=dict(z=z),
                                  groups={f"row_{i}": 8}))
        self.assertEqual(info["bounds"], dict(min=[-1, -1, 0], max=[1, 1, 2]))
        self.assertEqual(info["levels"]["z"], [[0, 8], [2, 8]])
        self.assertNotIn("positions", json.dumps(info))

    def test_scope_inference_and_explicit_step(self):
        other = editable_box(1, 2, 3)
        sheet = indexed_surface([(0, 0, 0), (1, 0, 0), (0, 1, 0)], [[0, 1, 2]])
        program = Program().body("operand", other).add("mesh", sheet)
        info = edit_info(snapshot(program))
        self.assertEqual(info["step"], "mesh")
        self.assertEqual(info["parameters"], dict(width=1, depth=2, height=3))
        self.assertEqual(info["step_bindings"], {})
        self.assertEqual(info["vertex_groups"], {})
        self.assertEqual(info["selectors"], [dict(where={"z": 0}, count=3)])
        source = snapshot(program.add("second", sheet))
        with self.assertRaisesRegex(ValueError, "mesh.*second"):
            edit_info(source)
        self.assertEqual(edit_info(source, step="second")["step"], "second")
        for step in ("operand", "body", "missing", "", True):
            with self.subTest(step=step), self.assertRaisesRegex(ValueError, "indexed_surface"):
                edit_info(source, step=step)
        with self.assertRaisesRegex(ValueError, "No top-level"):
            select_step(Program().body("operand", other).program())
        with self.assertRaisesRegex(ValueError, "one top-level"):
            select_step(program.add("mesh", "box").program(), "mesh")

    def test_ungrouped_coordinates_and_zero_scales(self):
        width = Parameter("w", 2, 1, 3)
        constant = Parameter("unused", 1, 0, 3).ref(0, .1)
        sheet = indexed_surface([(0, 0, constant), (width, 0, .1), (width.ref(.5), 1, .1)],
                                [[0, 1, 2]])
        info = edit_info(snapshot(Program().add("panel", sheet)))
        self.assertEqual(info["parameters"], {"w": 2, "unused": 1})
        self.assertEqual(info["step_bindings"], {"w": dict(axes={"x": 2}, count=2,
                                                           at={"z": .1}, sample=[2, 0, .1])})

    def test_exact_coordinates_and_selectors(self):
        height = Parameter("h", .1, .01, 1)
        bound = Parameter("bound", 10, 2, 20)
        grid = height_grid_solid([0, 1, 2], [0, 1], [[1, 1, 1], [1, height.ref(3, 1), 1]],
                                 bottom=0, coordinate_bound=bound, diagonal="southwest_northeast")
        source = snapshot(Program().add("terrain", grid))
        info = edit_info(source)
        self.assertEqual(info["step_bindings"]["h"]["at"], dict(x=1, y=1, z=.1*3 + 1))
        self.assertEqual(info["step_bindings"]["bound"], dict(guards=["coordinate_bound"]))
        self.assertEqual(info["vertex_groups"], dict(bottom=6, top=6))
        self.assertEqual(info["face_groups"]["bottom"], 2)
        self.assertIn(dict(face_group="bottom", count=6), info["selectors"])
        program = source["program"]
        surface = SurfacePlan(program["steps"][0]["action"]["params"], program["parameters"])
        for selector in info["selectors"]:
            self.assertEqual(len(surface.points(**selector)), selector["count"])
        for axis, levels in info["levels"].items():
            for value, count in levels:
                self.assertEqual(len(surface.points(where={axis: value}, count=count)), count)

    def test_truncation_preserves_names_and_totals(self):
        source = snapshot(editable_prism([(0, 0), (1, 0), (0, 1)], 2))
        info = edit_info(source, limit=1)
        self.assertEqual(len(info["parameters"]), 7)
        self.assertEqual(len(info["step_bindings"]), 1)
        self.assertEqual(info["truncated"], {"step_bindings": 6, "step_bindings.x0.groups": 1,
                                             "levels.x": 1, "levels.y": 1, "levels.z": 1})
        self.assertEqual(info["vertex_groups"], dict(row_0=3, row_1=3))
        self.assertEqual(info["levels"]["x"], [[0, 4]])
        self.assertEqual(edit_info(source, limit=256)["truncated"], {})

    def test_incomplete_snapshot_and_invalid_limits(self):
        source = snapshot(editable_box(1, 2, 3))
        for limit in (True, 0, 1.0, None, 257):
            with self.subTest(limit=limit), self.assertRaisesRegex(ValueError, "limit"):
                edit_info(source, limit=limit)
        for program in (None, {"step_count": 1, "parameters": {}}):
            with self.assertRaisesRegex(ValueError, "full load"):
                edit_info(dict(source, program=program))
        for revision in (True, -1, 2**64, 1.0):
            with self.assertRaisesRegex(ValueError, "revision"):
                edit_info(dict(source, revision=revision))

    @unittest.skipUnless(BINARY, "Set MESH_CLI to test full load and inspect on CPU")
    def test_reopened_selector(self):
        scratch = ROOT / "artifacts/local"
        scratch.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=scratch) as directory:
            path = Path(directory) / "test.native.json"
            with Client(BINARY, reference=True) as client:
                doc = ProgramDocument(client)
                doc.build(editable_box(2, 3, .1))
                expected = edit_info(doc.inspect())
                doc.save(path)
            with Client(BINARY, reference=True) as client:
                doc = ProgramDocument(client)
                loaded = edit_info(doc.load(path))
                self.assertEqual(loaded, expected)
                selector = loaded["selectors"][0]
                self.assertEqual(selector, dict(where=dict(z=.1), count=4))
                doc.surface(loaded["step"]).vertices(**selector).shift(z=.25).apply()
                self.assertEqual(edit_info(doc.inspect())["step_bindings"]["height"]["at"],
                                 dict(z=.1 + .25))


if __name__ == "__main__":
    unittest.main()
