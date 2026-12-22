"""Discovery, revisions and publication failures with an existing native CPU executor."""
from copy import deepcopy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import Mock, call, patch

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT / "sdk/python"
sys.path.insert(0, str(SDK))
import mesh
from mold._legacy.mesh_delivery import _hash
from mold._legacy.mesh_kernel import KernelError
from mold._legacy.mesh_output import _checkpoint_capabilities, publish_files

CLI = Path(os.environ.get("MESH_CLI") or os.environ.get("MESH_TEST_BINARY")
           or ROOT / "target/release/mesh-cli").resolve()
OPTS = dict(binary=CLI, reference=True)


class Scratch(unittest.TestCase):
    def setUp(self):
        local = ROOT / "artifacts/local"
        local.mkdir(exist_ok=True, parents=True)
        tmp = tempfile.TemporaryDirectory(dir=local)
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)


class Publication(Scratch):
    def test_only_legacy_detail_rejection_uses_the_full_catalog(self):
        legacy = KernelError({"diagnostic": {"code": "invalid_json",
                              "condition": "unknown field `detail`, there are no fields"}})
        client = Mock()
        facts = {"backend": "explicit-reference", "adapter": None}
        client.call.side_effect = [legacy, facts]
        self.assertEqual(_checkpoint_capabilities(client), facts)
        self.assertEqual(client.call.call_args_list, [
            call({"command": "capabilities", "detail": "compact"}),
            call({"command": "capabilities"})])
        for diagnostic in (None, {"code": "invalid_json", "condition": "bad command"},
                           {"code": "backend_failed", "condition": "unknown field `detail`"}):
            client.reset_mock()
            client.call.side_effect = KernelError({"diagnostic": diagnostic})
            with self.assertRaises(KernelError):
                _checkpoint_capabilities(client)
            client.call.assert_called_once()

    def test_rollback_keeps_files_replaced_by_another_writer(self):
        stage = self.root / "staged"
        stage.mkdir()
        first, last = stage / "first", stage / "last"
        for path in (first, last):
            path.write_text("staged")

        def staged():
            yield first
            (self.root / first.name).unlink()
            (self.root / first.name).write_text("other")
            (self.root / last.name).write_text("existing")
            yield last

        with self.assertRaises(FileExistsError):
            publish_files(self.root, staged())
        self.assertEqual((self.root / first.name).read_text(), "other")
        self.assertEqual((self.root / last.name).read_text(), "existing")

    def test_reject_empty_unknown_and_colliding_keys_before_execution(self):
        (self.root / "base.native.json").touch()
        (self.root / "base.mesh.json").touch()
        (self.root / "ignore.json").touch()
        with patch("subprocess.Popen", side_effect=AssertionError("unexpected process")):
            for changes in ({}, {"missing": {}}, {"../base": {}}, {"base": {"width": 2}}):
                with self.subTest(changes=changes), self.assertRaises(ValueError):
                    mesh.edit_files(self.root, self.root / "out", changes, **OPTS)
            with self.assertRaisesRegex(ValueError, "distinct"):
                mesh.describe_edits(self.root, **OPTS)
        self.assertFalse((self.root / "out").exists())


@unittest.skipUnless(CLI.is_file(), "Set MESH_CLI to an existing mesh-cli")
class NativeEdits(Scratch):
    def setUp(self):
        super().setUp()
        self.src = self.root / "parts"
        self.src.mkdir()
        self.out = self.root / "out"
        self.lid = self.src / "lid.mesh.json"
        self.case = self.src / "case.native.json"
        for path, name in ((self.case, "body"), (self.lid, "cover")):
            program = mesh.editable_box(2, 3, 1).program()
            program["steps"][0]["name"] = name
            with mesh.Client(**OPTS) as c:
                doc = mesh.ProgramDocument(c)
                doc.build(program)
                doc.save(path)
        (self.src / "unrelated.json").write_text("{}")
        self.moves = [dict(group="row_1", where={"z": 1}, between={"x": [-1, 1]},
                           count=4, remember="rim", delta={"z": .25})]
        self.changes = dict(case=dict(width=2.5), lid=self.moves)

    def test_reopen_mixed_batch_and_use_remembered_group(self):
        info = mesh.describe_edits(self.src, **OPTS)
        self.assertEqual(set(info), {"case", "lid"})
        self.assertEqual(info["case"]["step_bindings"]["width"]["axes"], {"x": 8})
        self.assertEqual(info["lid"]["step"], "cover")
        reports = mesh.edit_files(self.src, self.out, self.changes, expected=info, **OPTS)
        for key, report in reports.items():
            path = self.out / info[key]["file"]
            self.assertEqual(Path(report["destination"]), path)
            self.assertEqual(_hash(path), report["native_sha256"])
            self.assertEqual(_hash(self.src / path.name), info[key]["source_sha256"])
            self.assertEqual(report["verification"]["document_id"], info[key]["document_id"])
            self.assertEqual(report["verification"]["revision"], info[key]["revision"] + 1)
            self.assertTrue(report["verification"]["reproducible_export_bytes"])
            self.assertEqual(report["after_program_sha256"], report["verification"]["retained_program_sha256"])
        self.assertEqual(mesh.describe_edits(self.out, **OPTS)["case"]["parameters"]["width"], 2.5)
        next_dir = self.root / "next"
        mesh.edit_files(self.out, next_dir, {"lid": lambda s: s.vertices("rim", count=4).set(z=2)}, **OPTS)
        self.assertEqual(list(next_dir.iterdir()), [next_dir / self.lid.name])
        info2 = mesh.describe_edits(next_dir / self.lid.name, **OPTS)["lid"]
        self.assertEqual(info2["revision"], info["lid"]["revision"] + 2)
        self.assertEqual(info2["bounds"]["max"][2], 2.)
        self.assertEqual(info2["vertex_groups"]["rim"], 4)

    def test_conflicting_targets_and_failed_last_edit_leave_nothing(self):
        for invalid in ([dict(where={"z":1}, count=3, to={"z":2})], dict(width=-1),
                        [dict(group="row_1", count=4, to={"z":0})], dict(height=2**53+1)):
            with self.subTest(invalid=invalid), self.assertRaisesRegex(ValueError, "lid"):
                mesh.edit_files(self.src, self.out, dict(case=dict(width=3), lid=invalid), **OPTS)
            self.assertFalse(self.out.exists())
        with self.assertRaises(FileExistsError):
            mesh.edit_files(self.src, self.src, self.changes, **OPTS)

    def test_guards_are_exact_even_with_the_same_source_revision(self):
        snapshot = mesh.describe_edits(self.src, **OPTS)
        for field, value in (("revision", True), ("revision", 2**63+1), ("document_id","another"),
                             ("file", "wrong.json"), ("step","other"), ("source_sha256","changed")):
            stale = deepcopy(snapshot)
            stale["case"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                mesh.edit_files(self.src, self.out, {"case": {"width": 3}}, expected=stale, **OPTS)
            self.assertFalse(self.out.exists())
        self.case.write_bytes(self.lid.read_bytes())
        with self.assertRaisesRegex(ValueError, "inspection"):
            mesh.edit_files(self.src, self.out, self.changes, expected=snapshot, **OPTS)

    def test_private_load_excludes_a_same_revision_branch_swapped_in_then_restored(self):
        # Branches share both identity and revision, but have different geometry.
        with mesh.Client(**OPTS) as c:
            doc = mesh.ProgramDocument(c)
            for width in (3, 5):
                doc.load(self.case)
                doc.set_parameters(width=width)
                doc.save(self.root / str(width))
        (self.root / "3").replace(self.case)
        info = mesh.describe_edits(self.case, **OPTS)
        original = self.case.read_bytes()
        load = mesh.ProgramDocument.load
        observed = []

        def replace_during_load(doc, path, **options):
            self.case.write_bytes((self.root / "5").read_bytes())
            try:
                state = load(doc, path, **options)
                observed.append(doc.inspect()["program"]["parameters"]["width"]["value"])
                return state
            finally:
                self.case.write_bytes(original)
                os.utime(self.case, (1, 1))

        with patch.object(mesh.ProgramDocument, "load", replace_during_load):
            with self.assertRaisesRegex(ValueError, "changed while loading"):
                mesh.edit_files(self.case, self.out, {"case": {"height": 2}}, expected=info, **OPTS)
        self.assertEqual(observed, [3])
        self.assertFalse(self.out.exists())

    def test_writer_is_shared_but_every_file_reopens_in_a_fresh_process(self):
        with patch("subprocess.Popen", wraps=subprocess.Popen) as launched:
            reports = mesh.edit_files(self.src, self.out, self.changes, **OPTS)
        self.assertEqual(launched.call_count, 3)
        self.assertNotEqual(reports["case"]["document_id"], reports["lid"]["document_id"])
        for report in reports.values():
            self.assertEqual(report["verification"]["document_id"], report["document_id"])

    def test_callback_cannot_redirect_relative_paths_or_binary(self):
        previous = Path.cwd()
        (self.root / "cli").symlink_to(CLI)

        def move(surface):
            os.chdir(self.src)
            surface.vertices("row_1", count=4).shift(z=.2)

        try:
            os.chdir(self.root)
            mesh.revise_surface("parts/case.native.json", "single.json", edit=move,
                                binary="./cli", reference=True)
            self.assertTrue((self.root / "single.json").is_file())
            self.assertFalse((self.src / "single.json").exists())
            os.chdir(self.root)
            mesh.edit_files("parts", "out", {"case": move, "lid": {"width": 3}},
                            binary="./cli", reference=True)
            self.assertEqual({p.name for p in self.out.iterdir()}, {self.case.name, self.lid.name})
        finally:
            os.chdir(previous)

    def test_bad_inspection_identity_stops_before_a_callback(self):
        info = mesh.describe_edits(self.case, **OPTS)
        info["case"]["document_id"] = "stale"
        callback = Mock()
        with self.assertRaisesRegex(ValueError, "identity"):
            mesh.edit_files(self.case, self.out, {"case": callback}, expected=info, **OPTS)
        callback.assert_not_called()
        self.assertFalse(self.out.exists())

    def test_source_changed_after_first_part_does_not_publish(self):
        def edit_lid(surface):
            self.case.write_bytes(self.case.read_bytes()+b"\n")
            surface.vertices("row_1", count=4).shift(z=.25)
        with self.assertRaisesRegex(ValueError, "case.*changed"):
            mesh.edit_files(self.src, self.out, {"case": {"width": 3}, "lid": edit_lid}, **OPTS)
        self.assertFalse(self.out.exists())

    def test_late_collision_rolls_back_only_this_submission(self):
        def edit_lid(surface):
            (self.out / self.lid.name).write_text("other writer")
            surface.vertices("row_1", count=4).shift(z=.25)
        with self.assertRaises(FileExistsError):
            mesh.edit_files(self.src, self.out, {"case": {"width": 3}, "lid": edit_lid}, **OPTS)
        self.assertEqual((self.out / self.lid.name).read_text(), "other writer")
        self.assertEqual(list(self.out.iterdir()), [self.out / self.lid.name])

    def test_cli_info_can_guard_a_native_batch(self):
        def cli(name, *more):
            output = subprocess.check_output(
                [sys.executable, "-B", "-m", "mesh", name, "--source", self.src,
                 "--binary", CLI, "--reference", *more], env=dict(os.environ, PYTHONPATH=str(SDK)))
            return json.loads(output)

        info = self.root / "info.json"
        info.write_text(json.dumps(cli("edit-info")))
        changes = self.root / "changes.json"
        changes.write_text(json.dumps(self.changes))
        report = cli("edit-files", "--expect", info, "--changes", changes, "--out", self.out)
        self.assertEqual(set(report), {"lid", "case"})
        self.assertEqual(report["lid"]["surface"]["added_vertex_groups"], {"rim": 4})

    def test_compact_cli_returns_the_same_guard_and_selects_existing_controls(self):
        info = mesh.describe_edits(self.src, **OPTS)
        guard_path = self.root / "guards.json"
        data = subprocess.check_output(
            [sys.executable, "-B", "-m", "mesh", "edit-info", "--source", self.src,
             "--binary", CLI, "--reference", "--detail", "compact", "--save-guards", guard_path],
            env=dict(os.environ, PYTHONPATH=str(SDK)))
        compact = json.loads(data)
        self.assertEqual(compact, mesh.describe_edits(self.src, detail="compact", **OPTS))
        self.assertEqual(compact["case"]["controls"]["width"]["count"], 8)
        for key, guard in json.loads(guard_path.read_text()).items():
            for field in ("file", "source_sha256", "step", "document_id", "revision"):
                self.assertEqual(info[key][field], guard[field])
                self.assertEqual(compact[key][field], guard[field])
        result = mesh.edit_files(self.src, self.out, self.changes, expected=compact, **OPTS)
        self.assertEqual(result["case"]["parameters"]["width"], 2.5)

    def test_retained_dimension_target_remains_protected(self):
        saved = self.root / "controlled.json"
        with mesh.Client(**OPTS) as c:
            doc = mesh.ProgramDocument(c)
            state = doc.load(self.case)
            c.call(dict(command="save_with_dimension_target", path=str(saved),
                        expected_revision=state["revision"], target=dict(
                            kind="simple_prism", outline=[[-1,-1.5],[1,-1.5],[1,1.5],[-1,1.5]],
                            height=1., tolerance=1e-6, volume_tolerance=1e-5, max_triangles=12)))
        info = mesh.describe_edits(saved, **OPTS)
        self.assertTrue(info["controlled"]["requires_dimension_edit"])
        with self.assertRaisesRegex(ValueError, "dimension"):
            mesh.edit_files(saved, self.out, {"controlled": {"height":2}}, **OPTS)
        self.assertFalse(self.out.exists())


if __name__ == "__main__":
    unittest.main()
