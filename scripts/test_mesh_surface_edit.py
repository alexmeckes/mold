"""Ordinary indexed edits through a real mesh-cli, including native history."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT / "sdk/python"
sys.path.insert(0, str(SDK))
from mesh import Parameter, Program, ProgramDocument, revise_surface, ring_solid
from mold._legacy.mesh_kernel import Client, KernelError

BINARY = Path(os.environ.get("MESH_CLI", ROOT / "target/release/mesh-cli")).resolve()


def box():
    top = Parameter("height", 1, .5, 2)
    rows = [[(0, 0, z), (1, 0, z), (1, 1, z), (0, 1, z)] for z in (0, top)]
    return Program().add("body", ring_solid(rows, side_triangles=False, material=7))


def rim(s):
    return s.remember("rim", face_group="end_cap", count=4).move("rim", count=4, delta={"z": .25})


class SurfaceEdits(unittest.TestCase):
    def setUp(self):
        local = ROOT / "artifacts/local"
        local.mkdir(exist_ok=True, parents=True)
        temp = tempfile.TemporaryDirectory(dir=local)
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.source, self.out = self.root / "original.json", self.root / "revised.json"
        self.client = Client(BINARY, reference=True)
        self.addCleanup(self.client.close)
        self.doc = ProgramDocument(self.client)
        self.doc.build(box())
        self.doc.save(self.source)
        self.initial = self.doc.inspect()

    def test_native_preview_then_persistent_group(self):
        candidate = rim(self.doc.surface())
        with candidate.prepare() as preview:
            region = preview.inspect(candidate.target("row_1", count=4))["region"]
            self.assertEqual(region["bounds"]["max"][2], 1.25)
        self.assertEqual(self.doc.inspect(), self.initial)
        edit = rim(self.doc.surface())
        role = edit.target("rim", count=4)
        with edit.prepare() as preview:
            preview.commit()
        self.assertEqual(self.client.resolve_target(role)["candidate_count"], 4)
        self.doc.save(self.out)
        self.doc.load(self.out)
        self.doc.set_parameters(height=1.5)
        self.assertEqual(self.client.resolve_target(role)["candidate_count"], 4)
        s = self.doc.surface()
        self.assertEqual(s.summary()["vertex_groups"]["rim"], 4)
        self.assertEqual({p[2] for p in s.points("rim", count=4)}, {1.75})
        self.assertEqual(s.levels("z", limit=1),
                         dict(distinct=2, truncated=True, levels=[dict(where={"z": 0.}, count=4)]))
        s.move("rim", count=4, to={"z": 2}).apply()
        after = self.doc.inspect()
        self.assertAlmostEqual(after["mesh"]["signed_volume"], 2)
        params = after["program"]["steps"][0]["action"]["params"]
        self.assertEqual(params["material"], 7)
        self.assertEqual(params["faces"], self.initial["program"]["steps"][0]["action"]["params"]["faces"])
        self.assertEqual(params["positions"][-1][2]["parameter"], "height")
        self.assertEqual(params["positions"][-1][2]["offset"], .5)

    def test_same_revision_reload_and_reentrant_callback(self):
        pending = rim(self.doc.surface())
        self.doc.load(self.source)
        with self.assertRaisesRegex(RuntimeError, "Stale"):
            pending.apply()
        pending = rim(self.doc.surface())
        with self.assertRaisesRegex(ValueError, "callback"):
            pending.update("rim", count=4, fn=lambda p: pending.apply())
        self.assertEqual(self.doc.inspect(), self.initial)

    def test_named_vertices_survive_two_file_revisions(self):
        def raise_lid(s):
            self.assertEqual(s.controls(), {"height": 1})
            return s.vertices(face_group="end_cap", count=4, remember="lid").shift(z=.25)

        opts = dict(binary=BINARY, reference=True)
        revise_surface(self.source, self.out, edit=raise_lid, **opts)
        final = self.root / "scaled.json"
        revise_surface(self.out, final, **opts,
                       edit=lambda s: s.vertices("lid", count=4).scale(x=.5, y=.5, origin=(.5, .5, 0)))
        loaded = self.doc.load(final)
        self.assertEqual(loaded["revision"], self.initial["revision"] + 2)
        self.assertEqual(loaded["document_id"], self.initial["document_id"])
        self.assertEqual(self.doc.surface().vertices("lid", count=4).points(), (
            (.25,.25,1.25), (.75,.25,1.25), (.75,.75,1.25), (.25,.75,1.25)))

    def test_failed_geometry_and_goals_leave_original(self):
        with self.assertRaises(KernelError):
            self.doc.surface().move("row_1", count=4, to={"z": 0}).apply()
        with self.assertRaises(KernelError):
            rim(self.doc.surface()).apply(goals=[dict(kind="topology", vertices=9)])
        self.assertEqual(self.doc.inspect(), self.initial)

    def test_native_file_and_parameter_paths(self):
        original = self.source.read_bytes()
        opts = dict(binary=BINARY, reference=True)
        report = revise_surface(self.source, self.out, edit=rim, **opts)
        self.assertEqual(self.source.read_bytes(), original)
        self.assertEqual(report["surface"]["added_vertex_groups"], {"rim": 4})
        self.assertEqual(report["output_revision"], self.initial["revision"] + 1)
        self.assertEqual(report["after_program_sha256"], report["verification"]["retained_program_sha256"])
        second = self.root / "second.json"
        revise_surface(self.out, second, parameters=dict(height=1.5), **opts)
        loaded = self.doc.load(second)
        self.assertEqual(loaded["document_id"], self.initial["document_id"])
        self.assertEqual(loaded["revision"], self.initial["revision"] + 2)
        self.assertAlmostEqual(loaded["mesh"]["signed_volume"], 1.75)
        self.assertTrue(loaded["can_undo"])
        with self.assertRaises(FileExistsError):
            revise_surface(self.out, self.source, edit=rim, **opts)
        self.assertEqual(self.source.read_bytes(), original)

    def test_failed_file_revision_publishes_nothing(self):
        opts = dict(binary=BINARY, reference=True)
        for changes in (dict(parameters={"height": 2**53 + 1}), dict(parameters={"height": 1}),
                        dict(edit=rim, parameters={"height": 1.25}), dict(edit=rim, step="wrong"),
                        dict(edit=lambda s: s.move("row_1", count=3, delta={"x": .1}))):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                revise_surface(self.source, self.out, **opts, **changes)
            self.assertFalse(self.out.exists())
        target = dict(kind="simple_prism", outline=[[0,0],[1,0],[1,1],[0,1]],
                      height=1., tolerance=1e-6, volume_tolerance=1e-5, max_triangles=12)
        saved = self.root / "target.json"
        self.client.call(dict(command="save_with_dimension_target", path=str(saved),
                              expected_revision=self.initial["revision"], target=target))
        with self.assertRaisesRegex(ValueError, "dimension"):
            revise_surface(saved, self.out, edit=rim, **opts)
        self.assertFalse(self.out.exists())

    def test_cli_discovery_and_edit(self):
        def cli(command, *args):
            return json.loads(subprocess.check_output(
                [sys.executable, "-B", "-m", "mesh", command, "--source", self.source,
                 "--binary", BINARY, "--reference", *args], env=dict(os.environ, PYTHONPATH=str(SDK))))
        info = cli("inspect", "--surface", "body")["surface"]
        top = next(item for item in info["axes"]["z"]["levels"] if item["where"]["z"] == 1)
        edits = self.root / "edits.json"
        edits.write_text(json.dumps([dict(op="remember", name="lip", **top),
                                     dict(op="move", group="lip", count=4, to={"z": 1.25})]))
        report = cli("edit-surface", "--destination", self.out, "--edits", edits)
        self.assertEqual(report["surface"]["changed_coordinate_count"], 4)
        self.doc.load(self.out)
        self.assertEqual(self.doc.surface().points("lip", count=4)[0][2], 1.25)


if __name__ == "__main__":
    unittest.main()
