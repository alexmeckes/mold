#!/usr/bin/env python3
"""Reference checks for the fluent intent SDK. MESH_CLI selects an existing binary."""
import os
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))
from mold._legacy.mesh_intent import model
from mold._legacy.mesh_kernel import Client, KernelError
from mold._legacy.mesh_program import ProgramDocument

CLI = Path(os.environ.get("MESH_CLI", ROOT / "target/release/mesh-cli"))
BASE = model.box(120, 80, 40)
CASE = (BASE.shell(3).fillet_vertical(8)
        .top.hole_grid(rows=2, columns=3, margin=12, diameter=6))
RESIZE = dict(width=144, depth=96, height=44, thickness=4, radius=10, diameter=8, margin=16)


def face(client, part, name):
    state = client.identity()
    return client.inspect_face(part.target(name), expected_document_id=state["document_id"],
                               expected_revision=state["revision"])["face"]["rings"]


def bounds(ring):
    axes = zip(*(corner["position"] for corner in ring["corners"]))
    return [(min(axis), max(axis)) for axis in axes]


class Authoring(unittest.TestCase):
    def test_value_guards_and_detached_definitions(self):
        for bad in (True, -1, 0, float("nan"), float("inf"), 2**53 + 1, 10**400):
            with self.assertRaises(ValueError):
                model.box(bad, 80, 40)
        with self.assertRaises(ValueError):
            BASE.top.hole_grid(rows=3, columns=3, margin=10, diameter=5)
        with self.assertRaises(ValueError):
            CASE.top.centered_hole(4)
        CASE.program()["steps"].clear()
        self.assertTrue(CASE.program()["steps"])
        self.assertEqual(set(BASE.program()["parameters"]), {"width", "depth", "height"})
        self.assertEqual(set(CASE.program()["parameters"]), set(RESIZE))


@unittest.skipUnless(CLI.is_file(), "set MESH_CLI to an existing release CLI")
class IntentReference(unittest.TestCase):
    def test_housing_replay_and_rollback(self):
        local = ROOT / "artifacts/local"
        local.mkdir(exist_ok=True, parents=True)
        with tempfile.TemporaryDirectory(dir=local) as scratch:
            path = Path(scratch) / "case.native.json"
            with Client(CLI, reference=True) as client:
                self.assertTrue(CASE.validate(client)["goals"]["passed"])
                self.assertEqual(client.identity()["revision"], 0)
                with CASE.prepare(client) as preview:
                    self.assertEqual(preview.inspect()["goals"]["results"][0]["measured"],
                                     [224, 336, 115, 1, 1])
                    self.assertEqual(preview.commit()["current_revision"], 1)
                self.assertEqual(bounds(face(client, CASE, "top")[1]),
                                 [(-51, -45), (-31, -25), (40, 40)])
                ProgramDocument(client).save(path)
            with Client(CLI, reference=True) as client:
                ProgramDocument(client).load(path)
                before = client.resolve_target(CASE.target("hole_1_1"))
                with CASE.prepare(client, **RESIZE) as preview:
                    self.assertTrue(preview.inspect()["goals"]["passed"])
                self.assertEqual(client.identity()["revision"], before["revision"])
                CASE.edit(client, **RESIZE)
                after = client.resolve_target(CASE.target("hole_1_1"))
                self.assertEqual(after["candidate_count"], 12)
                self.assertEqual(after["revision"], before["revision"] + 1)
                roof, inside = (face(client, CASE, name) for name in ("top", "underside"))
                self.assertEqual(bounds(roof[0]), [(-72, 72), (-48, 48), (44, 44)])
                self.assertEqual(bounds(inside[0]), [(-68, 68), (-44, 44), (40, 40)])
                self.assertEqual(bounds(face(client, CASE, "rim")[0])[2], (0, 0))
                for i, ring in enumerate(roof[1:]):
                    y, x = divmod(i, 3)
                    self.assertEqual(ring["hole_name"], f"hole_{y + 1}_{x + 1}")
                    expected = [(56 * x - 60, 56 * x - 52), (64 * y - 36, 64 * y - 28)]
                    self.assertEqual(bounds(ring), expected + [(44, 44)])
                    self.assertEqual(bounds(inside[i + 1]), expected + [(40, 40)])
                snapshot = client.inspect()
                # Margin 58 would separate the bores again after swapping rows.
                for change in (dict(margin=58), dict(margin=48), dict(thickness=45),
                               dict(diameter=42), dict(radius=50)):
                    with self.assertRaises(KernelError):
                        CASE.edit(client, **change)
                    self.assertEqual(client.inspect(), snapshot)
                self.assertEqual(CASE.edit(client, width=152)["current_revision"],
                                 after["revision"] + 1)

    def test_solid_and_centered_opening(self):
        for part in (BASE, BASE.shell(3), BASE.fillet_vertical(8).top.centered_hole(10),
                     BASE.shell(3).top.centered_hole(10)):
            with self.subTest(part=part), Client(CLI, reference=True) as client:
                part.apply(client)
                part.edit(client, width=150, depth=100)
                top = face(client, part, "top")
                self.assertEqual(bounds(top[0]), [(-75, 75), (-50, 50), (40, 40)])
                if part.grid:
                    self.assertEqual(bounds(top[1]), [(-5, 5), (-5, 5), (40, 40)])
                    self.assertEqual(bounds(face(client, part, "underside")[1])[:2],
                                     [(-5, 5), (-5, 5)])


if __name__ == "__main__":
    unittest.main()
