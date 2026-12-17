#!/usr/bin/env python3
"""Locate/build Mold (`mold` / `mesh-cli`), run a live MCP self-test, and print client JSON configs.

Uses only the Python standard library and works on Windows, macOS, and Linux.
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import platform
import queue
import shutil
import subprocess
import sys
import threading
import time
from typing import Any

EXPECTED_TOOL_COUNT = 48
EXPECTED_RESOURCE_COUNT = 5
PROTOCOL_VERSION = "2025-03-26"


def repo_root() -> Path:
    return Path(__file__).resolve().parent.parent


def default_binary_path(root: Path) -> Path:
    exe = "mold.exe" if os.name == "nt" else "mold"
    return root / "target" / "release" / exe


def locate_binary(root: Path, explicit: str | None) -> Path | None:
    if explicit:
        candidate = Path(explicit).expanduser()
        if candidate.is_file():
            return candidate.resolve()
        if os.name == "nt" and not candidate.suffix:
            with_exe = candidate.with_suffix(".exe")
            if with_exe.is_file():
                return with_exe.resolve()
        located = shutil.which(explicit)
        if located:
            return Path(located).resolve()
        return None

    for name in (("mold.exe", "mesh-cli.exe") if os.name == "nt" else ("mold", "mesh-cli")):
        release_bin = root / "target" / "release" / name
        if release_bin.is_file():
            return release_bin.resolve()

    for env_var in ("MOLD_BINARY", "MESH_GEOMETRY_BINARY", "MESH_CLI"):
        val = os.environ.get(env_var)
        if val and Path(val).is_file():
            return Path(val).resolve()

    for name in (
        ("mold.exe", "mold", "mesh-cli.exe", "mesh-cli")
        if os.name == "nt"
        else ("mold", "mesh-cli")
    ):
        located = shutil.which(name)
        if located:
            return Path(located).resolve()
    return None


def build_release_binary(root: Path) -> Path:
    print("[build] Running: cargo build --release -p mesh-cli")
    subprocess.run(
        ["cargo", "build", "--release", "-p", "mesh-cli"],
        cwd=str(root),
        check=True,
    )
    binary = default_binary_path(root)
    if not binary.is_file():
        raise FileNotFoundError(f"Expected built binary at {binary}, but it was not found")
    return binary.resolve()


def install_python_sdk(root: Path) -> None:
    sdk_dir = root / "sdk" / "python"
    if not sdk_dir.is_dir():
        raise FileNotFoundError(f"Python SDK directory not found: {sdk_dir}")
    cmd = [sys.executable, "-m", "pip", "install", "-e", str(sdk_dir)]
    print(f"[python] Running: {' '.join(cmd)}")
    subprocess.run(cmd, cwd=str(root), check=True)


def run_mcp_self_test(binary: Path, timeout: float = 20.0) -> dict[str, Any]:
    """Spawn `mesh-cli mcp --reference` and verify initialize -> tools/list -> resources/list."""
    cmd = [str(binary), "mcp", "--reference"]
    proc = subprocess.Popen(
        cmd,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    assert proc.stdin is not None
    assert proc.stdout is not None
    assert proc.stderr is not None

    responses: queue.Queue[Any] = queue.Queue()

    def _reader() -> None:
        try:
            for raw_line in proc.stdout:  # type: ignore[union-attr]
                if not raw_line.strip():
                    continue
                responses.put(json.loads(raw_line.decode("utf-8")))
        except Exception as exc:
            responses.put(exc)
        finally:
            responses.put(EOFError("MCP server closed stdout"))

    reader = threading.Thread(target=_reader, daemon=True)
    reader.start()

    def _send(payload: dict[str, Any]) -> None:
        line = json.dumps(payload, separators=(",", ":")).encode("utf-8") + b"\n"
        proc.stdin.write(line)  # type: ignore[union-attr]
        proc.stdin.flush()  # type: ignore[union-attr]

    def _recv_id(expected_id: int) -> dict[str, Any]:
        deadline = time.monotonic() + timeout
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError(f"Timed out waiting for JSON-RPC response id={expected_id}")
            try:
                msg = responses.get(timeout=remaining)
            except queue.Empty as exc:
                raise TimeoutError(f"Timed out waiting for JSON-RPC response id={expected_id}") from exc
            if isinstance(msg, BaseException):
                raise msg
            if not isinstance(msg, dict):
                raise RuntimeError(f"Unexpected non-object MCP message: {msg!r}")
            if "id" not in msg:
                continue
            if msg.get("id") != expected_id:
                raise RuntimeError(
                    f"Mismatched JSON-RPC response id: expected {expected_id}, got {msg.get('id')!r}"
                )
            if "error" in msg and msg["error"] is not None:
                raise RuntimeError(f"MCP JSON-RPC error: {msg['error']}")
            return msg["result"]

    try:
        init_result = None
        _send(
            {
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": {"name": "install-mcp-selftest", "version": "1.0.0"},
                },
            }
        )
        init_result = _recv_id(1)
        _send({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}})

        _send({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
        tools_result = _recv_id(2)
        tools = tools_result.get("tools", [])

        _send({"jsonrpc": "2.0", "id": 3, "method": "resources/list", "params": {}})
        resources_result = _recv_id(3)
        resources = resources_result.get("resources", [])

        proc.stdin.close()
        exit_code = proc.wait(timeout=timeout)
        stderr_text = proc.stderr.read().decode("utf-8", errors="replace").strip()

        if exit_code != 0:
            raise RuntimeError(
                f"mesh-cli mcp exited with non-zero code {exit_code}"
                + (f": {stderr_text}" if stderr_text else "")
            )
        if len(tools) != EXPECTED_TOOL_COUNT:
            raise RuntimeError(
                f"Expected {EXPECTED_TOOL_COUNT} MCP tools, got {len(tools)}"
            )
        if len(resources) != EXPECTED_RESOURCE_COUNT:
            raise RuntimeError(
                f"Expected {EXPECTED_RESOURCE_COUNT} MCP resources, got {len(resources)}"
            )

        return {
            "protocolVersion": init_result.get("protocolVersion"),
            "serverInfo": init_result.get("serverInfo"),
            "tool_count": len(tools),
            "resource_count": len(resources),
            "tool_names": [t.get("name") for t in tools if isinstance(t, dict)],
        }
    except BaseException:
        try:
            proc.terminate()
            proc.wait(timeout=2.0)
        except Exception:
            try:
                proc.kill()
            except Exception:
                pass
        raise
    finally:
        reader.join(timeout=1.0)


def build_mcp_args(
    *,
    reference: bool,
    live_preview: str | None,
    live_port: int | None = None,
) -> list[str]:
    args = ["mcp"]
    if reference:
        args.append("--reference")
    if live_preview:
        preview_path = Path(live_preview).expanduser()
        if not preview_path.is_absolute():
            preview_path = (Path.cwd() / preview_path).resolve()
        else:
            preview_path = preview_path.resolve()
        args.extend(["--live-preview", str(preview_path)])
    if live_port is not None:
        args.extend(["--live-port", str(live_port)])
    return args


def build_client_configs(
    binary: Path,
    *,
    server_name: str,
    reference: bool,
    live_preview: str | None,
    live_port: int | None = None,
) -> tuple[dict[str, Any], dict[str, Any]]:
    args = build_mcp_args(
        reference=reference,
        live_preview=live_preview,
        live_port=live_port,
    )
    mcp_servers_config = {
        "mcpServers": {
            server_name: {
                "command": str(binary),
                "args": args,
            }
        }
    }
    vscode_config = {
        "servers": {
            server_name: {
                "type": "stdio",
                "command": str(binary),
                "args": args,
            }
        }
    }
    return mcp_servers_config, vscode_config


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Verify Mold MCP server and generate ready-to-paste client configs."
    )
    parser.add_argument(
        "--binary",
        default=None,
        help="Explicit path to mold(.exe) or mesh-cli(.exe). Defaults to target/release/mold(.exe).",
    )
    parser.add_argument(
        "--build",
        action="store_true",
        help="Run 'cargo build --release -p mesh-cli' before running the self-test.",
    )
    parser.add_argument(
        "--with-python",
        action="store_true",
        help="Install the editable Python SDK ('pip install -e sdk/python').",
    )
    parser.add_argument(
        "--live-preview",
        metavar="PATH",
        default=None,
        help="Include '--live-preview PATH' in the generated MCP client configuration.",
    )
    parser.add_argument(
        "--live-port",
        metavar="PORT",
        type=int,
        default=None,
        help="Include '--live-port PORT' (0..65535) for the embedded live HTTP+SSE WebGL viewport.",
    )
    parser.add_argument(
        "--gpu",
        action="store_true",
        help="Omit '--reference' from the generated client config (uses default GPU executor).",
    )
    parser.add_argument(
        "--server-name",
        default="mold",
        help="MCP server key name in the generated JSON config (default: mold).",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    if args.live_port is not None and not (0 <= args.live_port <= 65535):
        print(
            f"ERROR: --live-port must be between 0 and 65535 (got {args.live_port})",
            file=sys.stderr,
        )
        return 2
    root = repo_root()

    if args.build:
        binary = build_release_binary(root)
    else:
        binary = locate_binary(root, args.binary)
        if binary is None:
            expected = default_binary_path(root)
            print(
                f"ERROR: Could not locate mold binary (expected {expected}).\n"
                "Run with --build to compile it: python scripts/install_mcp.py --build",
                file=sys.stderr,
            )
            return 1

    print(f"[ok] Binary: {binary} ({platform.system()} {platform.machine()})")

    if args.with_python:
        install_python_sdk(root)
        print("[ok] Installed Python SDK (sdk/python)")

    report = run_mcp_self_test(binary)
    server_info = report.get("serverInfo") or {}
    print(
        f"[ok] Live MCP self-test passed: {server_info.get('name', 'mold')} "
        f"v{server_info.get('version', '?')} "
        f"(protocol {report['protocolVersion']}, "
        f"{report['tool_count']} tools, {report['resource_count']} resources)"
    )

    mcp_servers_cfg, vscode_cfg = build_client_configs(
        binary,
        server_name=args.server_name,
        reference=not args.gpu,
        live_preview=args.live_preview,
        live_port=args.live_port,
    )

    print("\n--- Antigravity / Claude Desktop / Cursor / Cline (mcpServers) ---")
    print(json.dumps(mcp_servers_cfg, indent=2))

    print("\n--- VS Code (.vscode/mcp.json) ---")
    print(json.dumps(vscode_cfg, indent=2))

    if args.live_port is not None:
        if args.live_port == 0:
            print(
                "\n[tip] Live HTTP+SSE viewport enabled on an ephemeral port.\n"
                "      Check stderr or geometry://session/status (live_url) after startup."
            )
        else:
            print(
                f"\n[tip] Live HTTP+SSE viewport enabled. Open in your browser once modeling starts:\n"
                f"      http://127.0.0.1:{args.live_port}/"
            )
    if args.live_preview:
        preview_resolved = Path(args.live_preview).expanduser().resolve()
        print(
            f"\n[tip] Live preview enabled. Open in your browser once modeling starts:\n"
            f"      {preview_resolved}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
