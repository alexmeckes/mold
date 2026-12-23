"""Check a visual decision against the exact ordinary candidate being committed."""
from importlib.util import find_spec
import os
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))
from mesh import model, probe_parameters, review_preview
from mold._legacy.mesh_kernel import Client

BINARY = Path(os.environ.get("MESH_CLI", ROOT / "target/release/mesh-cli"))


@unittest.skipUnless(find_spec("numpy") and find_spec("PIL"), "Requires NumPy and Pillow")
class HousingFeedback(unittest.TestCase):
    def test_choose_an_edit_and_commit_its_reviewed_token(self):
        local = ROOT / "artifacts/local"
        local.mkdir(exist_ok=True, parents=True)
        part = (model.box(120, 80, 40).shell(3).fillet_vertical(8)
                .top.hole_grid(rows=2, columns=4, margin=12, diameter=6))
        with tempfile.TemporaryDirectory(dir=local) as temp, Client(BINARY, reference=True) as client:
            part.apply(client)
            base = client.identity()
            guard = dict(expected_document_id=base["document_id"], expected_revision=base["revision"])
            choices = {"overlap": {"diameter": 36}, "longer": {"width": 140},
                       "reversed": {"margin": 70}, "wider_bores": {"diameter": 7}}
            result = probe_parameters(client, choices, **guard)
            self.assertEqual([t["accepted"] for t in result["trials"]], [False, True, False, True])
            for bad in (2**53 + 1, True, float("nan")):
                with self.assertRaises(ValueError):
                    probe_parameters(client, {"invalid": {"width": bad}}, **guard)
            with part.prepare(client, **choices["longer"]) as preview:
                review = review_preview(client, preview, Path(temp)/"longer", max_silhouette_change=.01)
                self.assertFalse(review["silhouette_accepted"])
            self.assertEqual(client.identity(refresh=True), base)
            with part.prepare(client, **choices["wider_bores"]) as preview:
                review = review_preview(client, preview, Path(temp)/"bores", max_silhouette_change=.01)
                self.assertTrue(review["silhouette_accepted"])
                preview.commit()
            self.assertEqual(client.identity(refresh=True)["revision"], base["revision"] + 1)
            with self.assertRaisesRegex(ValueError, "stale"):
                probe_parameters(client, choices, **guard)


if __name__ == "__main__":
    unittest.main()
