"""Bounded reads and private checkpoint copies, without a kernel process."""
import hashlib
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))
from mold._legacy.mesh_native_io import fingerprint, snapshot


class NativeIO(unittest.TestCase):
    def setUp(self):
        local = ROOT / "artifacts/local"
        local.mkdir(parents=True, exist_ok=True)
        work = tempfile.TemporaryDirectory(dir=local)
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        temporary = self.root / "scratch"
        temporary.mkdir()
        redirect = patch.object(tempfile, "tempdir", str(temporary))
        redirect.start()
        self.addCleanup(redirect.stop)
        self.addCleanup(lambda: self.assertEqual(list(temporary.iterdir()), []))
        self.source = self.root / "source.native.json"
        self.source.write_bytes(b"original")

    def test_private_copy_matches_streamed_bytes_and_identity(self):
        data = bytes(range(256)) * 4097
        self.source.write_bytes(data)
        digest = hashlib.sha256(data).hexdigest()
        stamp = fingerprint(self.source)
        self.assertEqual(stamp[0], digest)
        with snapshot(self.source, expected_sha256=digest) as (private, captured):
            self.assertEqual(captured, stamp)
            self.assertTrue(private.is_absolute())
            self.assertFalse(private.samefile(self.source))
            self.assertEqual(private.read_bytes(), data)
        self.assertFalse(private.exists())
        self.assertEqual(fingerprint(self.source), stamp)

    def test_load_error_and_stale_expectation_leave_no_copy(self):
        with self.assertRaisesRegex(ValueError, "changed since inspection"):
            with snapshot(self.source, expected_sha256="0" * 64):
                self.fail("Stale checkpoint passed to load")
        with self.assertRaisesRegex(RuntimeError, "load failed"):
            with snapshot(self.source):
                raise RuntimeError("load failed")

    def test_identical_replacement_and_changed_content_both_reject(self):
        for data in (b"original", b"modified"):
            with self.subTest(data=data), self.assertRaisesRegex(ValueError, "changed while loading"):
                with snapshot(self.source) as (private, _):
                    replacement = self.root / "replacement"
                    replacement.write_bytes(data)
                    replacement.replace(self.source)
                    self.assertEqual(private.read_bytes(), b"original")

    def test_swapping_and_restoring_bytes_cannot_change_loaded_input(self):
        with self.assertRaisesRegex(ValueError, "changed while loading"):
            with snapshot(self.source) as (private, _):
                self.source.write_bytes(b"modified")
                self.assertEqual(private.read_bytes(), b"original")
                self.source.write_bytes(b"original")
                # Expose the mutation even on filesystems with coarse timestamps.
                os.utime(self.source, (1, 1))

    def test_symlink_fifo_and_directory_reject(self):
        link = self.root / "link"
        link.symlink_to(self.source)
        paths = [link, self.root]
        if hasattr(os, "mkfifo"):
            pipe = self.root / "pipe"
            os.mkfifo(pipe)
            paths.append(pipe)
        for path in paths:
            with self.subTest(path=path):
                self.assert_rejected(path, "regular file")

    def test_oversized_sparse_checkpoint_rejects(self):
        with self.source.open("wb") as stream:
            stream.truncate(64 * 1024 * 1024 + 1)
        self.assert_rejected(self.source, "byte limit")

    def assert_rejected(self, path, reason):
        with self.assertRaisesRegex(ValueError, reason):
            fingerprint(path)
        with self.assertRaisesRegex(ValueError, reason):
            with snapshot(path):
                self.fail("Invalid checkpoint passed to load")


if __name__ == "__main__":
    unittest.main()
