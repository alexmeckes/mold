"""CPU-only integration tests for aligned ordinary viewer review."""
from contextlib import ExitStack
from importlib.util import find_spec
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_visual_review import review_preview, review_views

BINARY = Path(os.environ.get("MESH_TEST_BINARY", ROOT / "target/release/mesh-cli"))


@unittest.skipUnless(BINARY.is_file(), "Set MESH_TEST_BINARY to an existing mesh-cli")
@unittest.skipUnless(find_spec("numpy") and find_spec("PIL"), "Requires NumPy and Pillow")
class Review(unittest.TestCase):
    def setUp(self):
        local = ROOT / "artifacts/local"
        local.mkdir(exist_ok=True, parents=True)
        stack = ExitStack()
        self.addCleanup(stack.close)
        self.out = Path(stack.enter_context(tempfile.TemporaryDirectory(dir=local)))
        self.client = stack.enter_context(Client(BINARY, reference=True))
        box = dict(kind="primitive", parameters=dict(kind="box", size=[2, 2, 2]))
        self.client.apply([dict(command="operation", operation=box, output_prefix="body")])

    def test_live_preview(self):
        top = dict(source=dict(kind="query", query=dict(kind="normal", direction=[0, 0, 1],
                                                       min_dot=.999)),
                   entity_kind="face", min_count=1, max_count=1)
        edit = dict(command="apply_to_target", target=top,
                    operation=dict(kind="extrude", offset=[0, 0, .5]), output_prefix="raised")
        folder = self.out / "preview"
        with self.client.prepare([edit]) as candidate:
            report = review_preview(self.client, candidate, folder, size=160,
                                    max_silhouette_change=.1)
            self.assertEqual(report, json.loads((folder / "report.json").read_text()))
            self.assertFalse(report["silhouette_accepted"])
            self.assertAlmostEqual(report["views"]["front"]["change"], .2, delta=.01)
            self.assertEqual(report["views"]["top"]["change"], 0)
            self.assertEqual(report["views"]["front"]["removed_pixels"], 0)
            self.assertEqual(self.client.inspect()["revision"], 1)
            candidate.inspect()
        self.assertEqual(self.client.inspect()["revision"], 1)
        # Replay with the exact worst fraction as the inclusive threshold.
        replay = self.out / "replay"
        again = review_views(folder / "before.html", folder / "after.html", replay,
                             size=160, max_silhouette_change=report["worst_silhouette_change"])
        self.assertTrue(again["silhouette_accepted"])
        for png in folder.glob("*-*.png"):
            self.assertEqual(png.read_bytes(), (replay / png.name).read_bytes())

    def test_material_only(self):
        from PIL import Image
        for name, color in (("red", [1, 0, 0]), ("blue", [0, 0, 1])):
            self.client.call(dict(command="view", path=str(self.out / (name+".html")),
                                  materials={"0": dict(base_color=color)},
                                  compact_normals=name == "blue"))
        folder = self.out / "pair"
        pair = (self.out / "red.html", self.out / "blue.html", folder)
        report = review_views(*pair, size=160, max_silhouette_change=0)
        self.assertTrue(report["silhouette_accepted"])
        for side, channel in (("before", 0), ("after", 2)):
            with Image.open(folder / f"front-{side}-material.png") as tile:
                rgb = tile.getpixel((80, 80))
                self.assertGreater(rgb[channel], 150)
                self.assertLess(rgb[2-channel], 50)
            with Image.open(folder / f"front-{side}-topology.png") as tile:
                # A quad's tessellation diagonal should have no ink.
                self.assertEqual(tile.getpixel((80, 80)), tile.getpixel((80, 90)))
                self.assertNotEqual(tile.getpixel((80, 80)), tile.getpixel((9, 80)))
        with self.assertRaises(FileExistsError):
            review_views(*pair, size=160, max_silhouette_change=0)

    def test_invalid_policy(self):
        for value in (True, -1, 1.1, float("nan"), "0.2"):
            with self.assertRaises(ValueError):
                review_views(None, None, self.out / "invalid", max_silhouette_change=value)
        self.assertFalse((self.out / "invalid").exists())


if __name__ == "__main__":
    unittest.main()
