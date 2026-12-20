"""Check the public expression parser and a complete native CLI build + revision."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))
from mold._legacy.mesh_field import surface_program
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_program import Parameter, ProgramDocument


class FieldTests(unittest.TestCase):
    def test_parser_preserves_named_native_scalars_and_limits_syntax(self):
        def build(z):
            return surface_program("u", "v", z, parameters=[Parameter("rise", .2, .1, .5)],
                                   u_segments=6, v_segments=4).program()
        out = build("rise*(u-v)**2 + cos(pi*u)")
        expr = out["steps"][0]["action"]["params"]["position"][2]
        self.assertEqual(expr["left"]["left"], {"op": "scalar", "value": {"parameter": "rise"}})
        self.assertEqual(expr["left"]["right"]["op"], "mul")
        for text in ("u.__class__", "exp(u,v)", "__import__('os')", "v**100", "missing",
                     "9"*400, "2" + "**2"*300, "u+"*160 + "u"):
            with self.subTest(text=text), self.assertRaises(ValueError):
                build(text)

    def test_cli_reopen_and_edit(self):
        binary = Path(os.environ.get("MESH_TEST_BINARY", ROOT / "target/release/mesh-cli")).resolve()
        with tempfile.TemporaryDirectory(dir=ROOT / "artifacts/local") as d:
            root = Path(d)
            (root / "first").mkdir()
            (root / "first" / "notes.txt").write_text("keep")
            env = dict(os.environ, PYTHONPATH=str(ROOT / "sdk/python"))
            def cli(mode, out, *args):
                raw = subprocess.check_output([sys.executable, "-m", "mold._legacy.mesh_field", mode,
                    "--binary", binary, "--reference", "--out", root / out, *args], env=env)
                return json.loads(raw)
            initial = cli("build", "first", "--xyz", "u", "v", "rise*(u+v)", "--segments",
                          "6", "4", "--param", "rise", ".2", ".1", ".5", "--verify-reopen", "--sample-error", ".001")
            revised = cli("revise", "second", "--source", initial["native"], "--set", "rise", ".4")
            self.assertTrue(initial["reopen"]["reproducible_export_bytes"])
            self.assertEqual(initial["field_check"]["probes"], 7*48)
            self.assertEqual((root / "first" / "notes.txt").read_text(), "keep")
            self.assertEqual(initial["triangles"], 48)
            self.assertEqual(revised["boundary_loops"], 1)
            self.assertAlmostEqual(initial["bounds"]["max"][2], .4, places=6)
            self.assertAlmostEqual(revised["bounds"]["max"][2], .8, places=6)
            self.assertGreater(revised["revision"], initial["revision"])
            with Client(binary, reference=True) as c:
                mesh = ProgramDocument(c)
                mesh.load(revised["native"])
                mesh.export_obj(root / "reopen.obj")
            self.assertEqual((root / "reopen.obj").read_bytes(), Path(revised["obj"]).read_bytes())


if __name__ == "__main__":
    unittest.main()
