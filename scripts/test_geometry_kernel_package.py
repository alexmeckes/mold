#!/usr/bin/env python3
"""Tests for geometry_kernel packaging, lazy imports, binary discovery, and Windows stderr_tail."""
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
import tomllib
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
SDK_DIR = ROOT / "sdk" / "python"
if str(SDK_DIR) not in sys.path:
    sys.path.insert(0, str(SDK_DIR))

import geometry_kernel
from geometry_kernel import checks, drawings, edits, modeling, review, transport
import geometry_kernel.__main__ as gk_main
import mesh
import mesh_kernel
import mesh_native_io
import mesh_receipt
import mesh_rust_checks
import mesh_solid_cli


class GeometryKernelPackageTests(unittest.TestCase):
    def test_imports_do_not_load_numpy_or_pil(self):
        code = (
            "import sys; "
            f"sys.path.insert(0, {str(SDK_DIR)!r}); "
            "import geometry_kernel; "
            "from geometry_kernel import transport, modeling, edits, checks, drawings, review; "
            "assert 'numpy' not in sys.modules, 'numpy eagerly imported'; "
            "assert 'PIL' not in sys.modules, 'PIL eagerly imported'; "
            "assert 'mesh_visual_review' not in sys.modules, 'mesh_visual_review eagerly imported'"
        )
        completed = subprocess.run(
            [sys.executable, "-c", code],
            capture_output=True,
            text=True,
            timeout=30,
        )
        self.assertEqual(completed.returncode, 0, completed.stderr or completed.stdout)

    def test_lazy_review_exports_and_unknown_attribute(self):
        self.assertIs(geometry_kernel.review_preview, review.review_preview)
        self.assertIs(geometry_kernel.review_views, review.review_views)
        import mesh_visual_review

        self.assertIs(geometry_kernel.review_preview, mesh_visual_review.review_preview)
        self.assertIs(geometry_kernel.review_views, mesh_visual_review.review_views)
        with self.assertRaises(AttributeError):
            getattr(geometry_kernel, "nonexistent_symbol_xyz")
        with self.assertRaises(AttributeError):
            getattr(review, "nonexistent_symbol_xyz")

    def test_backward_compatible_identity_and_curated_exports(self):
        self.assertIs(geometry_kernel.Client, mesh_kernel.Client)
        self.assertIs(geometry_kernel.Preview, mesh_kernel.Preview)
        self.assertIs(geometry_kernel.KernelError, mesh_kernel.KernelError)
        self.assertIs(geometry_kernel.RequestTimeout, mesh_kernel.RequestTimeout)
        self.assertEqual(geometry_kernel.MAX_REQUEST_BYTES, mesh_kernel.MAX_REQUEST_BYTES)
        self.assertIs(geometry_kernel.extrude, mesh.extrude)
        self.assertIs(geometry_kernel.revolve, mesh.revolve)
        self.assertIs(geometry_kernel.loft, mesh.loft)
        self.assertIs(gk_main.main, mesh_solid_cli.main)

        for submodule in (transport, modeling, edits, checks, drawings):
            for name in submodule.__all__:
                self.assertTrue(hasattr(submodule, name), f"{submodule.__name__}.{name}")
                self.assertTrue(hasattr(geometry_kernel, name), f"geometry_kernel.{name}")
                self.assertIs(getattr(geometry_kernel, name), getattr(submodule, name))

        py_typed = SDK_DIR / "geometry_kernel" / "py.typed"
        self.assertTrue(py_typed.is_file())
        self.assertEqual(py_typed.stat().st_size, 0)

    def test_pyproject_toml_matches_sdk_modules_and_metadata(self):
        pyproject_path = SDK_DIR / "pyproject.toml"
        with pyproject_path.open("rb") as stream:
            data = tomllib.load(stream)

        self.assertEqual(data["build-system"]["build-backend"], "setuptools.build_meta")
        project = data["project"]
        self.assertEqual(project["name"], "geometry-kernel")
        self.assertEqual(project["version"], "0.1.0")
        self.assertEqual(project["dependencies"], [])
        self.assertEqual(project["optional-dependencies"]["visual"], ["numpy>=1.24", "Pillow>=10.0"])
        self.assertEqual(project["optional-dependencies"]["dev"], ["pytest>=8.0"])
        self.assertEqual(project["scripts"]["geometry-sdk"], "geometry_kernel.__main__:main")

        setuptools_cfg = data["tool"]["setuptools"]
        self.assertEqual(setuptools_cfg["packages"], ["geometry_kernel"])
        self.assertEqual(setuptools_cfg["package-data"], {"geometry_kernel": ["py.typed"]})

        py_modules = setuptools_cfg["py-modules"]
        self.assertEqual(len(py_modules), len(set(py_modules)), "duplicate py-modules entries")
        actual_stems = sorted(path.stem for path in SDK_DIR.glob("*.py"))
        self.assertEqual(sorted(py_modules), actual_stems)
        self.assertEqual(len(actual_stems), 69)


class BinaryDiscoveryTests(unittest.TestCase):
    def _touch(self, directory, name):
        path = Path(directory) / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"")
        return path

    def test_find_binary_resolution_order_and_mcp_command(self):
        exe_name = "mesh-cli.exe" if os.name == "nt" else "mesh-cli"
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            explicit = self._touch(root / "explicit", exe_name)
            env_geom = self._touch(root / "env_geom", exe_name)
            env_cli = self._touch(root / "env_cli", exe_name)
            env_test = self._touch(root / "env_test", exe_name)
            on_path = self._touch(root / "on_path", exe_name)
            fake_repo_bin = self._touch(root / "repo" / "target" / "release", exe_name)
            fake_transport_file = root / "repo" / "sdk" / "python" / "geometry_kernel" / "transport.py"

            base_env = {
                "MESH_GEOMETRY_BINARY": str(env_geom),
                "MESH_CLI": str(env_cli),
                "MESH_TEST_BINARY": str(env_test),
            }

            with patch.dict(os.environ, base_env, clear=False), \
                    patch.object(transport, "__file__", str(fake_transport_file)), \
                    patch("geometry_kernel.transport.shutil.which", return_value=str(on_path)):
                # 1. Explicit binary arg wins over all env vars, PATH, and repo target/release.
                self.assertEqual(transport.find_binary(explicit), str(explicit.resolve()))
                # 2. MESH_GEOMETRY_BINARY wins over MESH_CLI, MESH_TEST_BINARY, PATH, repo.
                self.assertEqual(transport.find_binary(), str(env_geom.resolve()))

            with patch.dict(os.environ, {**base_env, "MESH_GEOMETRY_BINARY": ""}, clear=False), \
                    patch.object(transport, "__file__", str(fake_transport_file)), \
                    patch("geometry_kernel.transport.shutil.which", return_value=str(on_path)):
                # 3. MESH_CLI wins over MESH_TEST_BINARY, PATH, repo.
                self.assertEqual(transport.find_binary(), str(env_cli.resolve()))

            with patch.dict(
                os.environ,
                {"MESH_GEOMETRY_BINARY": "", "MESH_CLI": "", "MESH_TEST_BINARY": str(env_test)},
                clear=False,
            ), patch.object(transport, "__file__", str(fake_transport_file)), \
                    patch("geometry_kernel.transport.shutil.which", return_value=str(on_path)):
                # 4. MESH_TEST_BINARY wins over PATH and repo.
                self.assertEqual(transport.find_binary(), str(env_test.resolve()))

            empty_env = {"MESH_GEOMETRY_BINARY": "", "MESH_CLI": "", "MESH_TEST_BINARY": ""}
            with patch.dict(os.environ, empty_env, clear=False), \
                    patch.object(transport, "__file__", str(fake_transport_file)), \
                    patch("geometry_kernel.transport.shutil.which", return_value=str(on_path)):
                # 5. PATH wins over repo target/release.
                self.assertEqual(transport.find_binary(), str(on_path.resolve()))

            with patch.dict(os.environ, empty_env, clear=False), \
                    patch.object(transport, "__file__", str(fake_transport_file)), \
                    patch("geometry_kernel.transport.shutil.which", return_value=None):
                # 6. Repo target/release fallback.
                self.assertEqual(transport.find_binary(), str(fake_repo_bin.resolve()))

            # Missing binary raises FileNotFoundError.
            missing_transport_file = root / "empty" / "sdk" / "python" / "geometry_kernel" / "transport.py"
            with patch.dict(os.environ, empty_env, clear=False), \
                    patch.object(transport, "__file__", str(missing_transport_file)), \
                    patch("geometry_kernel.transport.shutil.which", return_value=None):
                with self.assertRaises(FileNotFoundError):
                    transport.find_binary()

            # mcp_stdio_command builds [binary, "mcp"] and optional "--reference".
            self.assertEqual(
                transport.mcp_stdio_command(binary=explicit),
                [str(explicit.resolve()), "mcp"],
            )
            self.assertEqual(
                transport.mcp_stdio_command(binary=explicit, reference=True),
                [str(explicit.resolve()), "mcp", "--reference"],
            )

            # open_client delegates resolved binary and options to Client.
            with patch("geometry_kernel.transport.Client") as mock_client:
                transport.open_client(binary=explicit, reference=True, timeout=15)
                mock_client.assert_called_once_with(
                    str(explicit.resolve()), reference=True, timeout=15
                )

    def test_mesh_rust_checks_and_solid_cli_cross_platform_binary_resolution(self):
        exe_name = "mesh-cli.exe" if os.name == "nt" else "mesh-cli"
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            env_cli = self._touch(root / "from_env", exe_name)
            on_path = self._touch(root / "from_path", exe_name)
            installed_file = root / "site-packages" / "mesh_rust_checks.py"

            with patch.dict(
                os.environ,
                {"MESH_GEOMETRY_BINARY": "", "MESH_CLI": str(env_cli), "MESH_TEST_BINARY": ""},
                clear=False,
            ):
                self.assertEqual(mesh_rust_checks._binary(), str(env_cli.resolve()))
                self.assertEqual(mesh_solid_cli._default_binary(), str(env_cli.resolve()))

            empty_env = {"MESH_GEOMETRY_BINARY": "", "MESH_CLI": "", "MESH_TEST_BINARY": ""}
            with patch.dict(os.environ, empty_env, clear=False), \
                    patch.object(mesh_rust_checks, "__file__", str(installed_file)), \
                    patch.object(mesh_solid_cli, "__file__", str(root / "site-packages" / "mesh_solid_cli.py")), \
                    patch("mesh_rust_checks.shutil.which", return_value=str(on_path)), \
                    patch("mesh_solid_cli.shutil.which", return_value=str(on_path)):
                self.assertEqual(mesh_rust_checks._binary(), str(on_path.resolve()))
                self.assertEqual(mesh_solid_cli._default_binary(), str(on_path.resolve()))


class WindowsStderrTailTests(unittest.TestCase):
    def _make_stub_client(self):
        client = object.__new__(mesh_kernel.Client)
        client._stderr = tempfile.TemporaryFile()
        client._stderr_lock = threading.Lock()
        self.addCleanup(client._stderr.close)
        return client

    def test_stderr_tail_reads_tail_and_restores_end_offset(self):
        client = self._make_stub_client()
        client._stderr.write(b"alpha-0123456789")
        client._stderr.flush()

        self.assertEqual(client.stderr_tail(limit=10), "0123456789")
        self.assertEqual(client.stderr_tail(limit=100), "alpha-0123456789")
        self.assertEqual(client.stderr_tail(limit=0), "")

        # Subsequent writes must append at SEEK_END, not overwrite earlier bytes.
        client._stderr.write(b"-omega")
        client._stderr.flush()
        self.assertEqual(client.stderr_tail(limit=64), "alpha-0123456789-omega")

        # Larger payload truncated to limit and replacement-decoded for invalid UTF-8.
        client._stderr.write(b"x" * 10000 + b"\xffEND")
        client._stderr.flush()
        tail = client.stderr_tail(limit=16)
        self.assertEqual(len(tail.encode("utf-8", errors="replace")), len(("x" * 12 + "\ufffdEND").encode("utf-8")))
        self.assertTrue(tail.endswith("\ufffdEND"))

    def test_stderr_tail_thread_safe_without_pread(self):
        client = self._make_stub_client()
        payload = ("line-" * 4000).encode("utf-8")
        client._stderr.write(payload)
        client._stderr.flush()

        errors = []
        results = []

        def reader():
            try:
                for _ in range(25):
                    results.append(client.stderr_tail(limit=128))
            except BaseException as exc:  # pragma: no cover
                errors.append(exc)

        threads = [threading.Thread(target=reader) for _ in range(4)]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()

        self.assertEqual(errors, [])
        expected = payload[-128:].decode("utf-8")
        self.assertTrue(all(item == expected for item in results))
        self.assertEqual(client._stderr.tell(), len(payload))

    def test_stream_regular_accepts_rewritten_file_on_windows_and_rejects_changes(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "checkpoint.json"
            path.write_bytes(b"v1")
            time.sleep(0.02)
            path.write_bytes(b"updated-content")

            digest, content, identity = mesh_receipt._stream_regular(
                path, 1024, context="Test", read=True
            )
            self.assertEqual(content, b"updated-content")
            self.assertEqual(digest, hashlib.sha256(b"updated-content").hexdigest())
            self.assertEqual(mesh_receipt._file_identity(path.lstat()), identity)

            fp_digest, fp_identity = mesh_native_io.fingerprint(path)
            self.assertEqual(fp_digest, digest)
            self.assertEqual(fp_identity, identity)

            # Replacing the file during snapshot must still be rejected.
            with self.assertRaisesRegex(ValueError, "changed while loading"):
                with mesh_native_io.snapshot(path):
                    replacement = Path(tmp) / "replacement.json"
                    replacement.write_bytes(b"updated-content")
                    replacement.replace(path)


if __name__ == "__main__":
    unittest.main()
