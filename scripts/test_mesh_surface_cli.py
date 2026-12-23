#!/usr/bin/env python3
"""Surface CLI routing and strict file validation, without starting the engine."""
import contextlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import Mock, call, patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))
from mold._legacy.mesh_solid_cli import _default_binary, main
from mold._legacy.mesh_moves import compile_moves
from mold._legacy.mesh_surface_plan import SurfacePlan


class SurfaceCliTests(unittest.TestCase):
    def test_offline_help_matches_sdk(self):
        import mesh

        stdout = io.StringIO()
        with patch("subprocess.Popen", side_effect=AssertionError("unexpected engine launch")), \
                contextlib.redirect_stdout(stdout):
            guide = mesh.help_surface()
            self.assertEqual(main(["help-surface"]), 0)
        self.assertEqual(json.loads(stdout.getvalue()), guide)
        self.assertIn("--surface body", guide["inspect"])
        self.assertIn("between=", guide["live"]["top_right"])
        self.assertIn("count=4", guide["files"]["move_group"])
        self.assertIn("parameters=", guide["files"]["resize"])
        self.assertIn("edit-info", guide["batch"]["inspect"])
        self.assertIn("edit-files", guide["batch"]["edit"])
        compile_moves(guide["batch"]["changes"]["lid"])
        for name in ("box", "prism", "loft"):
            self.assertIn("editable_" + name, mesh.__all__)
            self.assertIn("mesh.editable_" + name, guide["programs"][name])
        for section in ("programs", "live", "files"):
            for example in guide[section].values():
                compile(example, section, "exec")

    def setUp(self):
        local = ROOT / "artifacts/local"
        local.mkdir(exist_ok=True)
        directory = tempfile.TemporaryDirectory(dir=local)
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "edits.json"
        self.surface = Mock(spec=["remember", "move"])
        self.report = {"document_id": 2**64 - 1, "input_revision": 8, "output_revision": 9}

        def revise(source, destination, *, edit, **kwargs):
            edit(self.surface)
            return self.report

        self.module = Mock()
        self.module.revise_surface.side_effect = revise

    def invoke(self, text, *options):
        self.path.write_text(text, encoding="utf-8")
        return self.run_cli("edit-surface", "--source", "original.json", "--destination", "next.json",
                            "--edits", str(self.path), *options)

    def run_cli(self, *args):
        stdout, stderr = io.StringIO(), io.StringIO()
        with patch.dict(sys.modules, {
                    "mold._legacy.mesh_surface_edit": self.module,
                    "mold._legacy.mesh_edit_files": self.module,
                    "mesh_surface_edit": self.module,
                    "mesh_edit_files": self.module,
                }), \
                contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
            status = main(args)
        return status, stdout.getvalue(), stderr.getvalue()

    def test_edit_info_and_files_routing(self):
        expected = {"box": {"document_id": 2**64 - 1, "step": "shell"}}
        self.module.describe_edits.return_value = expected
        self.module.edit_files.return_value = {"box": self.report}
        options = ["--source", "originals", "--binary", "kernel", "--step", "shell", "--reference"]
        status, output, error = self.run_cli("edit-info", "--limit", "3", "--detail", "compact", *options)
        self.assertEqual((status, error), (0, ""))
        self.assertEqual(json.loads(output), expected)
        self.module.describe_edits.assert_called_once_with(
            Path("originals"), binary="kernel", reference=True, step="shell", limit=3, detail="compact")
        info = self.path.with_name("info.json")
        info.write_text(output, encoding="utf-8")
        changes = {"box": {"height": 1.25}}
        self.path.write_text(json.dumps(changes), encoding="utf-8")
        status, output, error = self.run_cli("edit-files", "--changes", str(self.path),
                                            "--expect", str(info), "--out", "revised", *options)
        self.assertEqual((status, error), (0, ""))
        self.assertEqual(json.loads(output), {"box": self.report})
        self.module.edit_files.assert_called_once_with(
            Path("originals"), Path("revised"), changes, binary="kernel",
            reference=True, step="shell", expected=expected)

    def test_batch_defaults_and_move_list(self):
        self.module.describe_edits.return_value = self.module.edit_files.return_value = {}
        self.assertEqual(self.run_cli("edit-info", "--source", "box.json")[0], 0)
        changes = {"lid": [{"where": {"z": 1}, "count": 4, "remember": "rim", "to": {"z": 1.25}}]}
        self.path.write_text(json.dumps(changes), encoding="utf-8")
        self.assertEqual(self.run_cli("edit-files", "--source", "originals", "--out", "revised",
                                      "--changes", str(self.path))[0], 0)
        binary = _default_binary()
        self.module.describe_edits.assert_called_once_with(
            Path("box.json"), binary=binary, reference=False, step=None, limit=8, detail="full")
        self.module.edit_files.assert_called_once_with(
            Path("originals"), Path("revised"), changes, binary=binary, reference=False, step=None)

    def test_large_discovery_saves_small_guards_once_without_losing_u64(self):
        guard = dict(file="box.mesh.json", document_id="part", revision=2**64-1,
                     source_sha256="a"*64, step="body")
        self.module.describe_edits.return_value = {"box": dict(guard, levels=["x"*65536])}
        options = ["edit-info", "--source", "parts", "--save-guards", str(self.path)]
        status, output, error = self.run_cli(*options)
        self.assertEqual((status, error), (0, ""))
        self.module.describe_edits.assert_called_once()
        self.assertGreater(len(output), 65536)
        self.assertEqual(json.loads(self.path.read_bytes()), {"box": guard})
        self.module.describe_edits.return_value = {"box": dict(guard, revision=1)}
        self.assertEqual(self.run_cli(*options)[0], 1)
        self.assertEqual(json.loads(self.path.read_bytes()), {"box": guard})
        self.path.unlink()
        self.module.describe_edits.return_value = {"box": dict(guard, step="x"*65536)}
        status, _, error = self.run_cli(*options)
        self.assertEqual(status, 1)
        self.assertIn("64 KiB", error)
        self.assertFalse(self.path.exists())

    def test_batch_inputs_are_bounded_and_strict(self):
        valid = self.path.with_name("valid.json")
        valid.write_text('{"box":{"height":1.25}}', encoding="utf-8")
        invalid = ['{"x":1,"x":2}', '{"x":NaN}', '{"x":1e-999}', '{"x":9007199254740993.0}',
                   " " * 65536 + "{}"]
        for option, cases in (("--changes", invalid), ("--expect", invalid + ["null"])):
            for text in cases:
                with self.subTest(option=option, text=text[:100]):
                    self.path.write_text(text, encoding="utf-8")
                    extra = ["--changes", str(valid)] if option == "--expect" else []
                    status, output, error = self.run_cli(
                        "edit-files", "--source", "originals", "--out", "revised",
                        option, str(self.path), *extra)
                    self.assertEqual((status, output), (1, ""))
                    self.assertFalse(json.loads(error)["ok"])
        self.module.edit_files.assert_not_called()

    def test_shorthand_moves_keep_frozen_selections_and_guards(self):
        params = dict(positions=[[0, 0, 0], [1, 0, 1], [0, 1, 1]], faces=[[0, 1, 2]],
                      coordinate_bound=2, max_rounding_error=1e-6)
        self.surface = SurfacePlan(params, {})
        status, _, error = self.invoke(
            '[{"where":{"z":1},"count":2,"remember":"rim","to":{"z":1.25}},'
            '{"op":"remember","name":"right","between":{"x":[0.5,1]},"count":1},'
            '{"group":"rim","count":1,"between":{"x":[1,1],"z":[0,1]},"delta":{"y":0.5}}]')
        self.assertEqual((status, error), (0, ""))
        result = self.surface.result()
        self.assertEqual(result["vertex_groups"], {"rim": [1, 2], "right": [1]})
        self.assertEqual(result["positions"], [[0, 0, 0], [1, .5, 1.25], [0, 1, 1.25]])
        item = dict(where={"z": 1}, count=2, remember="bad", to={"z": 1})
        edit = compile_moves([item])
        item["to"]["z"] = 1.25
        plan = SurfacePlan(params, {})
        with self.assertRaisesRegex(ValueError, "represented coordinate"):
            edit(plan)
        self.assertEqual(plan.summary()["added_vertex_groups"], {})

    def test_ordered_operations_share_one_revision(self):
        status, output, error = self.invoke(
            '[{"op":"remember","name":"rim","count":4,"face_group":"cap","where":{"z":1}},'
            '{"op":"move","group":"rim","count":4,"delta":{"x":0.125,"z":-0.5}}]',
            "--binary", "kernel", "--reference", "--step", "shell")
        self.assertEqual((status, error), (0, ""))
        self.assertEqual(json.loads(output), self.report)
        self.module.revise_surface.assert_called_once()
        invocation = self.module.revise_surface.call_args
        self.assertEqual(invocation.args, (Path("original.json"), Path("next.json")))
        self.assertEqual(invocation.kwargs["binary"], "kernel")
        self.assertTrue(invocation.kwargs["reference"])
        self.assertEqual(invocation.kwargs["step"], "shell")
        self.assertEqual(self.surface.method_calls, [
            call.remember(name="rim", count=4, face_group="cap", where={"z": 1}),
            call.move(group="rim", count=4, delta={"x": .125, "z": -.5})])

    def test_selector_errors_identify_the_failed_operation_and_preserve_refinements(self):
        params = dict(positions=[[0, 0, 0], [1, 0, 1], [0, 1, 1]], faces=[[0, 1, 2]],
                      coordinate_bound=2, max_rounding_error=1e-6)
        first = dict(op="remember", name="rim", count=2, where={"z": 1})
        for fields, *details in [
                ({}, "face_group", "between"),
                ({"between": {"x": [0, True]}}, "between.x"),
                ({"group": "rim", "to": {"z": False}}, "to.z"),
                ({"group": "rim", "between": {"x": [0, 1]}},
                 "expected 1, found 2", "x {1.0: 1, 0.0: 1}")]:
            with self.subTest(fields=fields):
                self.surface = SurfacePlan(params, {})
                second = {"to": {"z": 1.25}, "count": 1, **fields}
                status, output, error = self.invoke(json.dumps([first, second]))
                self.assertEqual((status, output), (1, ""))
                message = json.loads(error)["error"]
                self.assertIn("edits[1]", message)
                for detail in details:
                    self.assertIn(detail, message)

    def test_defaults_and_absolute_coordinates(self):
        status, _, error = self.invoke('[{"op":"move","count":2,"where":{"x":1},"to":{"x":2}}]')
        self.assertEqual((status, error), (0, ""))
        options = self.module.revise_surface.call_args.kwargs
        self.assertEqual(options["step"], "body")
        self.assertFalse(options["reference"])
        self.surface.move.assert_called_once_with(count=2, where={"x": 1}, to={"x": 2})

    def test_invalid_file_never_starts_revision(self):
        valid = '{"op":"move","count":1,"group":"rim","to":{"x":2}}'
        invalid = ["[]", "{}", " " * 65536 + "[]", "[" + ",".join([valid] * 65) + "]"]
        for item in ['{"op":"__init__"}', '{"op":"remember","count":1}',
                     valid.replace('"count":1', '"count":true'),
                     valid.replace('"to"', '"delta":{"y":1},"to"'),
                     valid.replace('"to"', '"callback":"run","to"'),
                     valid.replace('"x":2', '"x":1,"x":2'),
                     valid.replace('"x":2', '"w":2')]:
            invalid.append(f"[{valid},{item}]")
        for number in ("NaN", "1e-999", "1e999", "9007199254740993", "9007199254740993.0", "true"):
            invalid.append("[" + valid.replace('"x":2', '"x":' + number) + "]")
        for text in invalid:
            with self.subTest(text=text[:100]):
                status, output, error = self.invoke(text)
                self.assertEqual((status, output), (1, ""))
                self.assertFalse(json.loads(error)["ok"])
        self.module.revise_surface.assert_not_called()

    def test_invalid_shorthand_never_starts_revision(self):
        valid = dict(where={"z": 1}, count=4, to={"z": 2})
        for fields in ({"op": None}, {"op": "scale"}, {"remember": ""}, {"remember": None},
                       {"name": "rim"}, {"delta": {"x": 1}}, {"where": None}, {"between": None},
                       {"between": {"x": [True, 1]}}, {"between": {"x": [1]}},
                       {"between": {"x": [2, 1]}}, {"between": {"x": [0, 2**53 + 1]}}):
            with self.subTest(fields=fields):
                status, output, error = self.invoke(json.dumps([valid, dict(valid, **fields)]))
                self.assertEqual((status, output), (1, ""))
                self.assertIn("edits[1]", json.loads(error)["error"])
        self.module.revise_surface.assert_not_called()


if __name__ == "__main__":
    unittest.main()
