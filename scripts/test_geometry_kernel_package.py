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
import mold
import mold.__main__ as mold_main
from mold._legacy import (
    mesh_kernel,
    mesh_native_io,
    mesh_receipt,
    mesh_rust_checks,
    mesh_solid_cli,
)


class GeometryKernelPackageTests(unittest.TestCase):
    def test_imports_do_not_load_numpy_or_pil(self):
        code = (
            "import sys; "
            f"sys.path.insert(0, {str(SDK_DIR)!r}); "
            "import mold; "
            "import geometry_kernel; "
            "from geometry_kernel import transport, modeling, edits, checks, drawings, review; "
            "assert 'numpy' not in sys.modules, 'numpy eagerly imported'; "
            "assert 'PIL' not in sys.modules, 'PIL eagerly imported'; "
            "assert 'mesh_kernel' not in sys.modules, 'legacy mesh_kernel leaked into top-level sys.modules'; "
            "assert 'mold._legacy.mesh_visual_review' not in sys.modules, 'mesh_visual_review eagerly imported'; "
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
        self.assertIs(mold.review_preview, review.review_preview)
        self.assertIs(mold.review_views, review.review_views)
        from mold._legacy import mesh_visual_review

        self.assertIs(geometry_kernel.review_preview, mesh_visual_review.review_preview)
        self.assertIs(geometry_kernel.review_views, mesh_visual_review.review_views)
        with self.assertRaises(AttributeError):
            getattr(geometry_kernel, "nonexistent_symbol_xyz")
        with self.assertRaises(AttributeError):
            getattr(review, "nonexistent_symbol_xyz")

    def test_backward_compatible_identity_and_curated_exports(self):
        self.assertIs(geometry_kernel.Client, mesh_kernel.Client)
        self.assertIs(geometry_kernel.McpClient, transport.McpClient)
        self.assertIs(geometry_kernel.McpError, transport.McpError)
        from geometry_kernel import mcp_client
        self.assertIs(geometry_kernel.McpClient, mcp_client.McpClient)
        self.assertIs(geometry_kernel.McpError, mcp_client.McpError)
        self.assertIs(geometry_kernel.Preview, mesh_kernel.Preview)
        self.assertIs(geometry_kernel.KernelError, mesh_kernel.KernelError)
        self.assertIs(geometry_kernel.RequestTimeout, mesh_kernel.RequestTimeout)
        self.assertEqual(geometry_kernel.MAX_REQUEST_BYTES, mesh_kernel.MAX_REQUEST_BYTES)
        self.assertIs(geometry_kernel.extrude, mesh.extrude)
        self.assertIs(geometry_kernel.revolve, mesh.revolve)
        self.assertIs(geometry_kernel.loft, mesh.loft)
        self.assertIs(gk_main.main, mesh_solid_cli.main)
        self.assertIs(mold_main.main, mesh_solid_cli.main)

        for submodule in (transport, modeling, edits, checks, drawings):
            for name in submodule.__all__:
                self.assertTrue(hasattr(submodule, name), f"{submodule.__name__}.{name}")
                self.assertTrue(hasattr(geometry_kernel, name), f"geometry_kernel.{name}")
                self.assertTrue(hasattr(mold, name), f"mold.{name}")
                self.assertIs(getattr(geometry_kernel, name), getattr(submodule, name))
                self.assertIs(getattr(mold, name), getattr(submodule, name))

        for pkg in ("mold", "geometry_kernel"):
            py_typed = SDK_DIR / pkg / "py.typed"
            self.assertTrue(py_typed.is_file(), f"missing {py_typed}")
            self.assertEqual(py_typed.stat().st_size, 0)

    def test_pyproject_toml_matches_sdk_modules_and_metadata(self):
        pyproject_path = SDK_DIR / "pyproject.toml"
        with pyproject_path.open("rb") as stream:
            data = tomllib.load(stream)

        self.assertEqual(data["build-system"]["build-backend"], "setuptools.build_meta")
        project = data["project"]
        self.assertEqual(project["name"], "mold")
        self.assertEqual(project["version"], "0.1.0")
        self.assertEqual(project["dependencies"], [])
        self.assertEqual(project["optional-dependencies"]["visual"], ["numpy>=1.24", "Pillow>=10.0"])
        self.assertEqual(project["optional-dependencies"]["dev"], ["pytest>=8.0"])
        self.assertEqual(project["scripts"]["mold-sdk"], "mold.__main__:main")
        self.assertEqual(project["scripts"]["geometry-sdk"], "geometry_kernel.__main__:main")

        setuptools_cfg = data["tool"]["setuptools"]
        self.assertEqual(setuptools_cfg["packages"], ["mold", "mold._legacy", "geometry_kernel"])
        self.assertEqual(
            setuptools_cfg["package-data"],
            {"mold": ["py.typed"], "geometry_kernel": ["py.typed"]},
        )

        # Zero flat mesh_*.py modules left in top-level sdk/python (only mesh.py shim).
        py_modules = setuptools_cfg["py-modules"]
        self.assertEqual(py_modules, ["mesh"])
        actual_top_level_stems = sorted(path.stem for path in SDK_DIR.glob("*.py"))
        self.assertEqual(actual_top_level_stems, ["mesh"])

        legacy_stems = sorted(
            path.stem for path in (SDK_DIR / "mold" / "_legacy").glob("mesh_*.py")
        )
        self.assertEqual(len(legacy_stems), 68)

        self.assertIs(mold.McpClient, geometry_kernel.McpClient)
        self.assertIs(mold.Client, geometry_kernel.Client)
        self.assertIs(mold.extrude, geometry_kernel.extrude)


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
            env_mold = self._touch(root / "env_mold", exe_name)
            env_geom = self._touch(root / "env_geom", exe_name)
            env_cli = self._touch(root / "env_cli", exe_name)
            env_test = self._touch(root / "env_test", exe_name)
            on_path = self._touch(root / "on_path", exe_name)
            fake_repo_bin = self._touch(root / "repo" / "target" / "release", exe_name)
            fake_transport_file = root / "repo" / "sdk" / "python" / "geometry_kernel" / "transport.py"

            base_env = {
                "MOLD_BINARY": str(env_mold),
                "MESH_GEOMETRY_BINARY": str(env_geom),
                "MESH_CLI": str(env_cli),
                "MESH_TEST_BINARY": str(env_test),
            }

            with patch.dict(os.environ, base_env, clear=False), \
                    patch.object(transport, "__file__", str(fake_transport_file)), \
                    patch("geometry_kernel.transport.shutil.which", return_value=str(on_path)):
                # 1. Explicit binary arg wins over all env vars, PATH, and repo target/release.
                self.assertEqual(transport.find_binary(explicit), str(explicit.resolve()))
                # 2. MOLD_BINARY wins over MESH_GEOMETRY_BINARY, MESH_CLI, MESH_TEST_BINARY, PATH, repo.
                self.assertEqual(transport.find_binary(), str(env_mold.resolve()))

            with patch.dict(os.environ, {**base_env, "MOLD_BINARY": ""}, clear=False), \
                    patch.object(transport, "__file__", str(fake_transport_file)), \
                    patch("geometry_kernel.transport.shutil.which", return_value=str(on_path)):
                # 3. MESH_GEOMETRY_BINARY wins over MESH_CLI, MESH_TEST_BINARY, PATH, repo.
                self.assertEqual(transport.find_binary(), str(env_geom.resolve()))

            with patch.dict(
                os.environ,
                {**base_env, "MOLD_BINARY": "", "MESH_GEOMETRY_BINARY": ""},
                clear=False,
            ), patch.object(transport, "__file__", str(fake_transport_file)), \
                    patch("geometry_kernel.transport.shutil.which", return_value=str(on_path)):
                # 4. MESH_CLI wins over MESH_TEST_BINARY, PATH, repo.
                self.assertEqual(transport.find_binary(), str(env_cli.resolve()))

            with patch.dict(
                os.environ,
                {"MOLD_BINARY": "", "MESH_GEOMETRY_BINARY": "", "MESH_CLI": "", "MESH_TEST_BINARY": str(env_test)},
                clear=False,
            ), patch.object(transport, "__file__", str(fake_transport_file)), \
                    patch("geometry_kernel.transport.shutil.which", return_value=str(on_path)):
                # 5. MESH_TEST_BINARY wins over PATH and repo.
                self.assertEqual(transport.find_binary(), str(env_test.resolve()))

            empty_env = {"MOLD_BINARY": "", "MESH_GEOMETRY_BINARY": "", "MESH_CLI": "", "MESH_TEST_BINARY": ""}
            with patch.dict(os.environ, empty_env, clear=False), \
                    patch.object(transport, "__file__", str(fake_transport_file)), \
                    patch("geometry_kernel.transport.shutil.which", return_value=str(on_path)):
                # 6. PATH wins over repo target/release.
                self.assertEqual(transport.find_binary(), str(on_path.resolve()))

            with patch.dict(os.environ, empty_env, clear=False), \
                    patch.object(transport, "__file__", str(fake_transport_file)), \
                    patch("geometry_kernel.transport.shutil.which", return_value=None):
                # 7. Repo target/release fallback.
                self.assertEqual(transport.find_binary(), str(fake_repo_bin.resolve()))

            # Missing binary raises FileNotFoundError listing mold and all 4 env vars.
            missing_transport_file = root / "empty" / "sdk" / "python" / "geometry_kernel" / "transport.py"
            with patch.dict(os.environ, empty_env, clear=False), \
                    patch.object(transport, "__file__", str(missing_transport_file)), \
                    patch("geometry_kernel.transport.shutil.which", return_value=None):
                with self.assertRaises(FileNotFoundError) as missing_ctx:
                    transport.find_binary()
                msg = str(missing_ctx.exception)
                for token in ("mold", "MOLD_BINARY", "MESH_GEOMETRY_BINARY", "MESH_CLI", "MESH_TEST_BINARY"):
                    self.assertIn(token, msg)
                doc = transport.find_binary.__doc__ or ""
                for token in ("MOLD_BINARY", "MESH_GEOMETRY_BINARY", "MESH_CLI", "MESH_TEST_BINARY"):
                    self.assertIn(token, doc)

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
                {"MOLD_BINARY": "", "MESH_GEOMETRY_BINARY": "", "MESH_CLI": str(env_cli), "MESH_TEST_BINARY": ""},
                clear=False,
            ):
                self.assertEqual(mesh_rust_checks._binary(), str(env_cli.resolve()))
                self.assertEqual(mesh_solid_cli._default_binary(), str(env_cli.resolve()))

            empty_env = {"MOLD_BINARY": "", "MESH_GEOMETRY_BINARY": "", "MESH_CLI": "", "MESH_TEST_BINARY": ""}
            with patch.dict(os.environ, empty_env, clear=False), \
                    patch.object(mesh_rust_checks, "__file__", str(installed_file)), \
                    patch.object(mesh_solid_cli, "__file__", str(root / "site-packages" / "mesh_solid_cli.py")), \
                    patch("mold._legacy.mesh_rust_checks.shutil.which", return_value=str(on_path)), \
                    patch("mold._legacy.mesh_solid_cli.shutil.which", return_value=str(on_path)):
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


_FAKE_MCP_SERVER = r'''
import base64
import json
import sys
import time

FAKE_PNG = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRfake-png-payload"
ARGV = sys.argv[1:]
INITIALIZED_SEEN = False

for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    req = json.loads(line)
    method = req.get("method")
    req_id = req.get("id")
    params = req.get("params") or {}

    if req_id is None:
        if method == "notifications/initialized":
            INITIALIZED_SEEN = True
        continue

    def send(obj):
        sys.stdout.write(json.dumps(obj) + "\n")
        sys.stdout.flush()

    if method == "initialize":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "protocolVersion": params.get("protocolVersion", "2025-03-26"),
                "capabilities": {"tools": {"listChanged": False}, "resources": {"listChanged": False}},
                "serverInfo": {"name": "fake-mesh-cli", "version": "0.1.0-test"},
                "instructions": "Fake MCP server for unit tests.",
            },
        })
    elif method == "ping":
        send({"jsonrpc": "2.0", "id": req_id, "result": {}})
    elif method == "tools/list":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "tools": [
                    {"name": "echo_args", "description": "Echo tool", "inputSchema": {"type": "object"}},
                    {"name": "render_preview", "description": "Fake preview", "inputSchema": {"type": "object"}},
                    {"name": "fail_tool", "description": "Fail tool", "inputSchema": {"type": "object"}},
                    {"name": "slow_tool", "description": "Slow tool", "inputSchema": {"type": "object"}},
                ]
            },
        })
    elif method == "resources/list":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "resources": [
                    {"uri": "geometry://session/status", "name": "Status", "mimeType": "application/json"},
                ]
            },
        })
    elif method == "resources/read":
        uri = params.get("uri")
        if uri == "geometry://session/status":
            send({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "contents": [
                        {
                            "uri": uri,
                            "mimeType": "application/json",
                            "text": json.dumps({"argv": ARGV, "initialized": INITIALIZED_SEEN}),
                        }
                    ]
                },
            })
        else:
            send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32002, "message": f"Unknown URI: {uri}"}})
    elif method == "tools/call":
        name = params.get("name")
        args = params.get("arguments") or {}
        if name == "echo_args":
            # Emit a server notification first to verify client skips notifications cleanly.
            send({"jsonrpc": "2.0", "method": "notifications/message", "params": {"info": "ping"}})
            send({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "content": [{"type": "text", "text": json.dumps({"echo": args, "argv": ARGV, "initialized": INITIALIZED_SEEN})}],
                    "isError": False,
                },
            })
        elif name == "render_preview":
            send({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "content": [
                        {"type": "image", "data": base64.b64encode(FAKE_PNG).decode("ascii"), "mimeType": "image/png"},
                        {"type": "text", "text": json.dumps(args)},
                    ],
                    "isError": False,
                },
            })
        elif name in (
            "build_primitive",
            "select_geometry",
            "boolean_op",
            "bevel_edges",
            "prepare_edit",
            "commit_edit",
            "discard_edit",
            "export_mesh",
            "inspect_scene",
            "undo_redo",
        ):
            send({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "content": [{"type": "text", "text": json.dumps({"tool": name, "args": args})}],
                    "isError": False,
                },
            })
        elif name == "fail_tool":
            payload = {
                "error": "stale revision mismatch",
                "diagnostic": {"code": "stale_revision", "expected": 0, "actual": 3},
                "recovery_hint": "Call inspect_scene(view='status') or pass expected_revision=3 and retry.",
                "session_mode": "ordinary",
                "revision": 3,
            }
            send({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "content": [{"type": "text", "text": json.dumps(payload)}],
                    "isError": True,
                },
            })
        elif name == "slow_tool":
            time.sleep(float(args.get("delay", 1.0)))
            send({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {"content": [{"type": "text", "text": "{}"}], "isError": False},
            })
        else:
            send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": f"Unknown tool: {name}"}})
    else:
        send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32601, "message": f"Method not found: {method}"}})
'''


class McpClientTests(unittest.TestCase):
    def _make_fake_binary(self, directory: Path) -> Path:
        server_py = directory / "fake_mcp_server.py"
        server_py.write_text(_FAKE_MCP_SERVER, encoding="utf-8")
        if os.name == "nt":
            wrapper = directory / "fake-mesh-cli.cmd"
            wrapper.write_text(
                f'@echo off\r\n"{sys.executable}" -u "{server_py}" %*\r\n',
                encoding="utf-8",
            )
            return wrapper
        wrapper = directory / "fake-mesh-cli"
        wrapper.write_text(
            f'#!/bin/sh\nexec "{sys.executable}" -u "{server_py}" "$@"\n',
            encoding="utf-8",
        )
        wrapper.chmod(0o755)
        return wrapper

    def test_mcp_client_has_zero_third_party_imports(self):
        code = (
            "import sys; "
            f"sys.path.insert(0, {str(SDK_DIR)!r}); "
            "from geometry_kernel import McpClient, McpError; "
            "from geometry_kernel.transport import McpClient as TClient, McpError as TError; "
            "from geometry_kernel.mcp_client import McpClient as MClient, McpError as MError; "
            "assert McpClient is TClient is MClient; "
            "assert McpError is TError is MError; "
            "assert 'numpy' not in sys.modules, 'numpy imported'; "
            "assert 'PIL' not in sys.modules, 'PIL imported'; "
            "assert 'mesh_visual_review' not in sys.modules, 'mesh_visual_review imported'"
        )
        completed = subprocess.run(
            [sys.executable, "-c", code],
            capture_output=True,
            text=True,
            timeout=30,
        )
        self.assertEqual(completed.returncode, 0, completed.stderr or completed.stdout)

    def test_mcp_handshake_tools_resources_images_errors_and_timeout(self):
        expected_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRfake-png-payload"
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fake_bin = self._make_fake_binary(root)

            with geometry_kernel.McpClient(binary=fake_bin, reference=True, timeout=10.0) as client:
                self.assertEqual(client.protocol_version, "2025-03-26")
                self.assertEqual(client.server_info, {"name": "fake-mesh-cli", "version": "0.1.0-test"})
                self.assertEqual(client.ping(), {})

                tools = client.list_tools()
                self.assertEqual([t["name"] for t in tools], ["echo_args", "render_preview", "fail_tool", "slow_tool"])

                resources = client.list_resources()
                self.assertEqual([r["uri"] for r in resources], ["geometry://session/status"])

                import json
                status_text = client.read_resource("geometry://session/status")
                status_obj = json.loads(status_text)
                self.assertEqual(status_obj["argv"], ["mcp", "--reference"])
                self.assertTrue(status_obj["initialized"])

                # Normal JSON tool call (also tests skipping unsolicited server notification).
                echoed = client.call_tool("echo_args", {"x": 42, "label": "ok"})
                self.assertFalse(echoed["is_error"])
                self.assertEqual(echoed["images"], [])
                self.assertEqual(echoed["data"]["echo"], {"x": 42, "label": "ok"})
                self.assertTrue(echoed["data"]["initialized"])
                self.assertIn("content", echoed["raw"])

                # Image + text tool call & save_preview helper.
                preview_path = root / "out" / "quad.png"
                preview = client.save_preview(
                    preview_path,
                    view="quad_sheet",
                    size=256,
                    wireframe=True,
                    annotate=True,
                    labels=True,
                    shading="normals",
                    token="tok-1",
                )
                self.assertFalse(preview["is_error"])
                self.assertEqual(len(preview["images"]), 1)
                self.assertEqual(preview["images"][0], expected_png)
                self.assertEqual(preview_path.read_bytes(), expected_png)
                self.assertEqual(preview["data"]["view"], "quad_sheet")
                self.assertEqual(preview["data"]["shading"], "normals")
                self.assertEqual(preview["data"]["token"], "tok-1")
                self.assertTrue(preview["data"]["labels"])

                # Tool error with check=False returns structured envelope without raising.
                unchecked = client.call_tool("fail_tool", {}, check=False)
                self.assertTrue(unchecked["is_error"])
                self.assertEqual(unchecked["data"]["diagnostic"]["code"], "stale_revision")

                # Tool error with check=True raises McpError with diagnostic + recovery hint.
                with self.assertRaises(geometry_kernel.McpError) as ctx:
                    client.call_tool("fail_tool", {})
                err = ctx.exception
                self.assertEqual(err.tool_name, "fail_tool")
                self.assertEqual(err.code, "stale_revision")
                self.assertIn("stale_revision", str(err))
                self.assertIn("expected_revision=3", str(err))
                self.assertIsNotNone(err.recovery_hint)

                # JSON-RPC protocol error (unknown tool).
                with self.assertRaises(geometry_kernel.McpError) as rpc_ctx:
                    client.call_tool("does_not_exist", {})
                self.assertEqual(rpc_ctx.exception.code, -32602)

                # Bounded timeout handling.
                with self.assertRaises(TimeoutError):
                    client.call_tool("slow_tool", {"delay": 1.0}, timeout=0.15)

            # Client should be cleanly closed after context exit.
            self.assertFalse(client.is_open)

    def test_mcp_client_typed_helpers(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fake_bin = self._make_fake_binary(root)

            with mold.McpClient(binary=fake_bin, reference=True, timeout=10.0) as client:
                prim = client.build_primitive(
                    "box",
                    size=(2.0, 1.5, 1.0),
                    output_prefix="body",
                    prepare_only=True,
                )
                self.assertEqual(prim["data"]["tool"], "build_primitive")
                self.assertEqual(
                    prim["data"]["args"],
                    {"kind": "box", "size": [2.0, 1.5, 1.0], "output_prefix": "body", "prepare_only": True},
                )

                sel = client.select_geometry("top", (0.0, 0.0, 1.0), min_dot=0.95)
                self.assertEqual(sel["data"]["tool"], "select_geometry")
                self.assertEqual(
                    sel["data"]["args"],
                    {"name": "top", "normal": [0.0, 0.0, 1.0], "min_dot": 0.95},
                )

                bop = client.boolean_op(
                    "difference",
                    tools=[{"kind": "cylinder", "radius": 0.25, "height": 2.0}],
                    output_prefix="hole",
                )
                self.assertEqual(bop["data"]["tool"], "boolean_op")
                self.assertEqual(bop["data"]["args"]["operation"], "difference")
                self.assertEqual(len(bop["data"]["args"]["tools"]), 1)

                bev = client.bevel_edges(0.05, target="all", segments=2)
                self.assertEqual(bev["data"]["tool"], "bevel_edges")
                self.assertEqual(
                    bev["data"]["args"],
                    {"width": 0.05, "target": "all", "segments": 2},
                )

                prev = client.render_preview(
                    view="three_quarter",
                    size=512,
                    shading="material",
                    focus_role="$head",
                    camera_eye=(1.0, 2.0, 3.0),
                    camera_target=(0.0, 0.0, 1.2),
                    show_bones=True,
                    show_colliders=True,
                    show_sockets=True,
                )
                self.assertEqual(len(prev["images"]), 1)
                self.assertEqual(prev["data"]["focus_role"], "$head")
                self.assertEqual(prev["data"]["camera_eye"], [1.0, 2.0, 3.0])
                self.assertEqual(prev["data"]["camera_target"], [0.0, 0.0, 1.2])
                self.assertTrue(prev["data"]["show_bones"])
                self.assertTrue(prev["data"]["show_colliders"])
                self.assertTrue(prev["data"]["show_sockets"])

                prep = client.prepare_edit(
                    [{"command": "operation", "operation": {"kind": "primitive"}}],
                    expected_revision=1,
                )
                self.assertEqual(prep["data"]["tool"], "prepare_edit")
                self.assertEqual(prep["data"]["args"]["expected_revision"], 1)

                com = client.commit_edit("tok-42", detail="compact")
                self.assertEqual(com["data"], {"tool": "commit_edit", "args": {"token": "tok-42", "detail": "compact"}})

                disc = client.discard_edit("tok-42")
                self.assertEqual(disc["data"], {"tool": "discard_edit", "args": {"token": "tok-42"}})

                exp = client.export_mesh("export_moldpack", root / "out.moldpack", asset_name="hero")
                self.assertEqual(exp["data"]["tool"], "export_mesh")
                self.assertEqual(exp["data"]["args"]["action"], "export_moldpack")
                self.assertEqual(exp["data"]["args"]["asset_name"], "hero")

                insp = client.inspect_scene("status", detail="compact")
                self.assertEqual(insp["data"], {"tool": "inspect_scene", "args": {"view": "status", "detail": "compact"}})

                und = client.undo_redo("undo", expected_revision=2)
                self.assertEqual(und["data"], {"tool": "undo_redo", "args": {"action": "undo", "expected_revision": 2}})


if __name__ == "__main__":
    unittest.main()
