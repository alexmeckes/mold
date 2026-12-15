"""Filesystem regression checks for explicit delivery sealing (stdlib only)."""

import hashlib
import os
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import seal_delivery


ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts" / "seal_delivery.py"
LOCAL = ROOT / "artifacts" / "local"


class SealDeliveryTests(unittest.TestCase):
    def setUp(self):
        LOCAL.mkdir(parents=True, exist_ok=True)
        self.temporary = tempfile.TemporaryDirectory(prefix="seal-tests-", dir=LOCAL)
        self.addCleanup(self.temporary.cleanup)
        self.directory = Path(self.temporary.name)

    def write(self, name, data=b"delivery payload\x00\xff\n"):
        path = self.directory / name
        path.write_bytes(data)
        return path

    def run_cli(self, *args, success=True):
        result = subprocess.run(
            [sys.executable, str(SCRIPT), "--directory", str(self.directory), *args],
            cwd=ROOT, capture_output=True, text=True, timeout=15,
        )
        if success:
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        else:
            self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
        return result

    def assert_readonly(self, path):
        self.assertEqual(stat.S_IMODE(path.stat().st_mode) & 0o222, 0)

    def manifest_text(self, *names):
        return "".join(
            f"{hashlib.sha256((self.directory / name).read_bytes()).hexdigest()}  {name}\n"
            for name in sorted(names)
        )

    def test_blender_and_native_handoffs_preserve_exact_bytes(self):
        for editable in ("model.blend", "checkpoint.native.json"):
            with self.subTest(editable=editable):
                source = self.write(editable)
                export = self.write("model.obj", b"v 1.23456789012345 0 0\n")
                originals = {p.name: p.read_bytes() for p in (source, export)}
                self.run_cli("--manifest", "delivery.sha256", export.name, source.name)
                manifest = self.directory / "delivery.sha256"
                self.assertEqual(manifest.read_text(), self.manifest_text(*originals))
                for path in (source, export, manifest):
                    self.assert_readonly(path)
                for name, contents in originals.items():
                    self.assertEqual((self.directory / name).read_bytes(), contents)
                self.run_cli("--verify", "--manifest", manifest.name, source.name, export.name)
                for path in (source, export, manifest):
                    path.unlink()

    def test_default_directory_and_filename_with_spaces(self):
        self.write("model with spaces.obj")
        result = subprocess.run(
            [sys.executable, str(SCRIPT), "model with spaces.obj"],
            cwd=self.directory, capture_output=True, text=True, timeout=15,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.directory / "SHA256SUMS").read_text(),
                         self.manifest_text("model with spaces.obj"))

    def test_refuses_existing_manifest_without_modification(self):
        payload = self.write("model.obj")
        manifest = self.write("SHA256SUMS", b"retained evidence\n")
        before = payload.stat().st_mode
        self.run_cli(payload.name, success=False)
        self.assertEqual(manifest.read_bytes(), b"retained evidence\n")
        self.assertEqual(payload.stat().st_mode, before)

    def test_sealed_retry_refuses_overwrite_but_verifies(self):
        self.write("model.obj")
        self.run_cli("model.obj")
        manifest = (self.directory / "SHA256SUMS").read_bytes()
        self.run_cli("model.obj", success=False)
        self.assertEqual((self.directory / "SHA256SUMS").read_bytes(), manifest)
        self.run_cli("--verify", "model.obj")

    def test_invalid_names_and_duplicates_fail_before_chmod(self):
        payload = self.write("model.obj")
        for names in (("model.obj", "model.obj"), ("SHA256SUMS",), ("",),
                      (".",), ("..",), ("./model.obj",), ("../escape.obj",),
                      (str(payload),), ("sub/model.obj",), ("sub\\model.obj",),
                      ("line\nbreak.obj",), ("line\rbreak.obj",)):
            with self.subTest(names=names):
                self.run_cli(*names, success=False)
                self.assertFalse((self.directory / "SHA256SUMS").exists())
                self.assertNotEqual(payload.stat().st_mode & 0o200, 0)

    def test_invalid_manifest_names_fail_before_chmod(self):
        payload = self.write("model.obj")
        for name in ("", ".", "..", "../outside", "sub/SHA256SUMS", "sub\\SHA256SUMS",
                     "line\nbreak", "line\rbreak", "model.obj"):
            with self.subTest(name=name):
                self.run_cli("--manifest", name, payload.name, success=False)
                self.assertNotEqual(payload.stat().st_mode & 0o200, 0)

    def test_case_aliases_of_payload_are_rejected_before_chmod(self):
        payload = self.write("CaseAlias.obj")
        alias = self.directory / "casealias.obj"
        if not alias.exists() or not payload.samefile(alias):
            self.skipTest("requires a case-insensitive filesystem")
        original_mode = payload.stat().st_mode
        self.run_cli(payload.name, alias.name, success=False)
        self.assertEqual(payload.stat().st_mode, original_mode)
        self.assertFalse((self.directory / "SHA256SUMS").exists())

    def test_case_alias_of_manifest_and_payload_is_rejected_before_chmod(self):
        payload = self.write("Delivery.sha256")
        alias = self.directory / "delivery.sha256"
        if not alias.exists() or not payload.samefile(alias):
            self.skipTest("requires a case-insensitive filesystem")
        original_mode = payload.stat().st_mode
        original_bytes = payload.read_bytes()
        self.run_cli("--manifest", alias.name, payload.name, success=False)
        self.assertEqual(payload.stat().st_mode, original_mode)
        self.assertEqual(payload.read_bytes(), original_bytes)

    def test_missing_file_and_directory_leave_other_files_writable(self):
        payload = self.write("model.obj")
        (self.directory / "folder").mkdir()
        for other in ("missing.obj", "folder"):
            self.run_cli(payload.name, other, success=False)
            self.assertNotEqual(payload.stat().st_mode & 0o200, 0)
            self.assertFalse((self.directory / "SHA256SUMS").exists())

    def test_symlink_and_hardlink_do_not_change_author_source(self):
        author = self.write("author.obj", b"authored source\n")
        before = author.stat().st_mode
        self.directory = self.directory / "delivery"
        self.directory.mkdir()
        linked = self.directory / "linked.obj"
        for link in (lambda: linked.symlink_to(author), lambda: os.link(author, linked)):
            with self.subTest(link=link):
                link()
                self.run_cli(linked.name, success=False)
                self.assertEqual(author.read_bytes(), b"authored source\n")
                self.assertEqual(author.stat().st_mode, before)
                self.assertFalse((self.directory / "SHA256SUMS").exists())
                linked.unlink()

    def test_symlink_manifest_is_never_followed(self):
        payload = self.write("model.obj")
        author = self.write("author-manifest", b"original\n")
        (self.directory / "SHA256SUMS").symlink_to(author)
        self.run_cli(payload.name, success=False)
        self.assertEqual(author.read_bytes(), b"original\n")
        self.assertNotEqual(author.stat().st_mode & 0o200, 0)
        self.assertNotEqual(payload.stat().st_mode & 0o200, 0)

    def test_tamper_and_writable_payload_or_manifest_fail_verification(self):
        payload = self.write("model.obj")
        self.run_cli(payload.name)
        manifest = self.directory / "SHA256SUMS"
        for path in (payload, manifest):
            path.chmod(path.stat().st_mode | stat.S_IWUSR)
            self.run_cli("--verify", payload.name, success=False)
            path.chmod(path.stat().st_mode & ~0o222)
        payload.chmod(payload.stat().st_mode | stat.S_IWUSR)
        payload.write_bytes(b"tampered\n")
        payload.chmod(payload.stat().st_mode & ~0o222)
        self.run_cli("--verify", payload.name, success=False)

    def test_verification_requires_exact_membership_and_valid_manifest(self):
        self.write("model.obj")
        self.write("checkpoint.json")
        self.run_cli("model.obj", "checkpoint.json")
        manifest = self.directory / "SHA256SUMS"
        original = manifest.read_text()
        self.run_cli("--verify", "model.obj", success=False)
        malformed = ("", "bad digest  model.obj\n", original + original,
                     original.replace("model.obj", "../model.obj"),
                     original.replace("model.obj", "./model.obj"),
                     original.replace("model.obj", "sub\\model.obj"))
        for contents in malformed:
            with self.subTest(contents=contents):
                manifest.chmod(0o644)
                manifest.write_text(contents)
                manifest.chmod(0o444)
                self.run_cli("--verify", "model.obj", "checkpoint.json", success=False)

    def test_verify_rejects_linked_payload_and_manifest(self):
        payload = self.write("model.obj")
        self.run_cli(payload.name)
        manifest = self.directory / "SHA256SUMS"
        for path in (payload, manifest):
            with self.subTest(path=path.name):
                alias = self.directory / "alias"
                os.link(path, alias)
                self.run_cli("--verify", payload.name, success=False)
                alias.unlink()
                path.rename(alias)
                path.symlink_to(alias)
                self.run_cli("--verify", payload.name, success=False)
                path.unlink()
                alias.rename(path)

    def test_partial_chmod_failures_restore_modes_and_allow_retry(self):
        names = ("model.obj", "checkpoint.json")
        for failing_call in (1, 2, 3):
            with self.subTest(failing_call=failing_call):
                for name in names:
                    self.write(name)
                original_modes = {name: (self.directory / name).stat().st_mode for name in names}
                real_chmod = os.fchmod
                calls = 0

                def interrupted_chmod(fd, mode):
                    nonlocal calls
                    calls += 1
                    if calls == failing_call:
                        raise OSError("injected chmod failure")
                    real_chmod(fd, mode)

                with patch.object(seal_delivery.os, "fchmod", side_effect=interrupted_chmod):
                    with self.assertRaisesRegex(OSError, "injected chmod failure"):
                        seal_delivery.seal(self.directory, names, "SHA256SUMS")
                self.assertFalse((self.directory / "SHA256SUMS").exists())
                for name in names:
                    self.assertEqual((self.directory / name).stat().st_mode, original_modes[name])
                    self.assertEqual((self.directory / name).read_bytes(), b"delivery payload\x00\xff\n")
                self.run_cli(*names)
                self.run_cli("--verify", *names)
                (self.directory / "SHA256SUMS").unlink()
                for name in names:
                    (self.directory / name).unlink()

    def test_manifest_write_or_sync_failure_removes_partial_seal(self):
        payload = self.write("model.obj")
        original_mode = payload.stat().st_mode
        for operation in ("write", "fsync"):
            with self.subTest(operation=operation):
                with patch.object(seal_delivery.os, operation, side_effect=OSError("injected I/O failure")):
                    with self.assertRaisesRegex(OSError, "injected I/O failure"):
                        seal_delivery.seal(self.directory, [payload.name], "SHA256SUMS")
                self.assertFalse((self.directory / "SHA256SUMS").exists())
                self.assertEqual(payload.stat().st_mode, original_mode)
        self.run_cli(payload.name)
        self.run_cli("--verify", payload.name)

    def test_short_manifest_writes_are_completed(self):
        self.write("model.obj")
        real_write = os.write
        with patch.object(seal_delivery.os, "write", side_effect=lambda fd, data: real_write(fd, data[:7])):
            seal_delivery.seal(self.directory, ["model.obj"], "SHA256SUMS")
        self.run_cli("--verify", "model.obj")

    def test_chmod_that_changes_mode_then_raises_is_rolled_back(self):
        payload = self.write("model.obj")
        original_mode = payload.stat().st_mode
        real_chmod = os.fchmod
        first_call = True

        def interrupted_chmod(fd, mode):
            nonlocal first_call
            real_chmod(fd, mode)
            if first_call:
                first_call = False
                raise OSError("interrupted after chmod")

        with patch.object(seal_delivery.os, "fchmod", side_effect=interrupted_chmod):
            with self.assertRaisesRegex(OSError, "interrupted after chmod"):
                seal_delivery.seal(self.directory, [payload.name], "SHA256SUMS")
        self.assertEqual(payload.stat().st_mode, original_mode)
        self.assertFalse((self.directory / "SHA256SUMS").exists())
        self.run_cli(payload.name)

    def test_rollback_failure_is_reported_and_retry_remains_possible(self):
        payload = self.write("model.obj")
        real_chmod = os.fchmod
        calls = 0

        def fail_after_first_chmod(fd, mode):
            nonlocal calls
            calls += 1
            if calls > 1:
                raise OSError("injected persistent chmod failure")
            real_chmod(fd, mode)

        with patch.object(seal_delivery.os, "fchmod", side_effect=fail_after_first_chmod):
            with self.assertRaisesRegex(RuntimeError, "rollback incomplete"):
                seal_delivery.seal(self.directory, [payload.name], "SHA256SUMS")
        self.assertFalse((self.directory / "SHA256SUMS").exists())
        self.run_cli(payload.name)
        self.run_cli("--verify", payload.name)


if __name__ == "__main__":
    unittest.main()
