"""Zero-dependency stdio JSON-RPC 2.0 client for the Mold (``mold mcp``) MCP server."""
from __future__ import annotations

import base64
from collections.abc import Mapping, Sequence
import json
import os
from pathlib import Path
import queue
import subprocess
import tempfile
import threading
import time
from typing import Any

MAX_MCP_REQUEST_BYTES = 1024 * 1024
DEFAULT_PROTOCOL_VERSION = "2025-03-26"

__all__ = ["McpClient", "McpError"]


def _format_mcp_error(tool_name: str, data: Any, code: Any = None) -> str:
    """Build a concise, actionable diagnostic message for an MCP tool or RPC failure."""
    if isinstance(data, dict):
        primary = data.get("error") or data.get("message")
        diag = data.get("diagnostic")
        diag_code = diag.get("code") if isinstance(diag, dict) else None
        hint = data.get("recovery_hint")
        session_mode = data.get("session_mode")
        revision = data.get("revision")

        parts: list[str] = []
        if primary:
            parts.append(f"MCP tool '{tool_name}' failed: {primary}")
        else:
            parts.append(f"MCP tool '{tool_name}' failed")

        meta: list[str] = []
        if diag_code is not None:
            meta.append(f"code={diag_code}")
        elif code is not None:
            meta.append(f"code={code}")
        if session_mode is not None:
            meta.append(f"mode={session_mode}")
        if revision is not None:
            meta.append(f"revision={revision}")
        if meta:
            parts.append(f"[{', '.join(meta)}]")
        if isinstance(hint, str) and hint.strip():
            parts.append(f"Recovery hint: {hint.strip()}")
        return " ".join(parts)

    if code is not None:
        return f"MCP '{tool_name}' failed (code={code}): {data}"
    if data is not None:
        return f"MCP tool '{tool_name}' failed: {data}"
    return f"MCP tool '{tool_name}' failed"


class McpError(RuntimeError):
    """Error raised when an MCP JSON-RPC request or tool call fails."""

    def __init__(self, tool_name: str, data: Any = None, *, code: Any = None) -> None:
        self.tool_name = tool_name
        self.data = data
        self.diagnostic = data.get("diagnostic") if isinstance(data, dict) else None
        self.recovery_hint = data.get("recovery_hint") if isinstance(data, dict) else None
        if code is None and isinstance(self.diagnostic, dict):
            code = self.diagnostic.get("code")
        elif code is None and isinstance(data, dict):
            code = data.get("code")
        self.code = code
        super().__init__(_format_mcp_error(tool_name, data, code=code))


def _parse_tool_result(result: dict[str, Any]) -> tuple[Any, list[bytes], bool]:
    """Decode MCP tools/call result content blocks into (data, images, is_error)."""
    content = result.get("content")
    if not isinstance(content, list):
        content = []

    images: list[bytes] = []
    texts: list[str] = []
    for block in content:
        if not isinstance(block, dict):
            continue
        block_type = block.get("type")
        if block_type == "image":
            raw_b64 = block.get("data")
            if isinstance(raw_b64, str):
                images.append(base64.b64decode(raw_b64))
        elif block_type == "text":
            text = block.get("text")
            if isinstance(text, str):
                texts.append(text)

    data: Any = None
    if len(texts) == 1:
        raw_text = texts[0]
        try:
            data = json.loads(raw_text)
        except (ValueError, TypeError):
            data = raw_text
    elif len(texts) > 1:
        parsed_items: list[Any] = []
        for item in texts:
            try:
                parsed_items.append(json.loads(item))
            except (ValueError, TypeError):
                parsed_items.append(item)
        data = parsed_items

    is_error = bool(result.get("isError", False))
    return data, images, is_error


class McpClient:
    """Context-manager stdio JSON-RPC 2.0 client for ``mold mcp``.

    Uses only the Python standard library with a daemon reader thread and
    ``queue.Queue`` for cross-platform Windows and POSIX compatibility.
    """

    def __init__(
        self,
        binary: str | os.PathLike[str] | None = None,
        reference: bool = False,
        timeout: float = 60.0,
        *,
        protocol_version: str = DEFAULT_PROTOCOL_VERSION,
        client_info: dict[str, str] | None = None,
    ) -> None:
        self._binary_arg = binary
        self.binary: str | None = None
        self.reference = bool(reference)
        self.timeout = float(timeout)
        self._requested_protocol_version = str(protocol_version)
        self._client_info = dict(client_info) if client_info is not None else {
            "name": "geometry-kernel-python",
            "version": "0.1.0",
        }

        self.protocol_version: str | None = None
        self.server_info: dict[str, Any] | None = None
        self.capabilities: dict[str, Any] | None = None
        self.instructions: str | None = None

        self._lock = threading.Lock()
        self._stderr_lock = threading.Lock()
        self._responses: queue.Queue[Any] = queue.Queue()
        self._notifications: list[dict[str, Any]] = []
        self._process: subprocess.Popen[bytes] | None = None
        self._reader: threading.Thread | None = None
        self._stderr: Any = None
        self._next_id = 1
        self._opened = False
        self._closed = False

    def __enter__(self) -> McpClient:
        return self.open()

    def __exit__(self, exc_type: Any, exc: Any, tb: Any) -> None:
        self.close()

    def __del__(self) -> None:
        try:
            self.close()
        except Exception:
            pass

    @property
    def is_open(self) -> bool:
        return self._opened and not self._closed and self._process is not None

    def open(self) -> McpClient:
        """Spawn ``mesh-cli mcp`` and complete the MCP initialize handshake."""
        if self._closed:
            raise RuntimeError("McpClient is closed")
        if self._opened:
            return self

        from .transport import find_binary

        resolved = find_binary(self._binary_arg)
        self.binary = resolved
        argv = [resolved, "mcp", *(["--reference"] if self.reference else [])]

        self._stderr = tempfile.TemporaryFile()
        try:
            self._process = subprocess.Popen(
                argv,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=self._stderr,
            )
            self._reader = threading.Thread(
                target=self._read_loop,
                name="geometry-kernel-mcp-reader",
                daemon=True,
            )
            self._reader.start()
            self._opened = True

            init_result = self._request_locked(
                "initialize",
                {
                    "protocolVersion": self._requested_protocol_version,
                    "capabilities": {},
                    "clientInfo": self._client_info,
                },
                timeout=self.timeout,
            )
            if isinstance(init_result, dict):
                self.protocol_version = init_result.get("protocolVersion")
                self.server_info = init_result.get("serverInfo")
                self.capabilities = init_result.get("capabilities")
                self.instructions = init_result.get("instructions")

            self._notify_locked("notifications/initialized", {})
        except BaseException:
            self.close()
            raise
        return self

    def close(self) -> None:
        """Terminate the MCP subprocess and release stdio/stderr handles."""
        if self._closed:
            return
        self._closed = True
        self._opened = False

        proc = self._process
        self._process = None
        if proc is not None:
            if proc.stdin is not None:
                try:
                    proc.stdin.close()
                except OSError:
                    pass
            try:
                proc.wait(timeout=1.5)
            except subprocess.TimeoutExpired:
                try:
                    proc.terminate()
                except OSError:
                    pass
                try:
                    proc.wait(timeout=1.5)
                except subprocess.TimeoutExpired:
                    try:
                        proc.kill()
                    except OSError:
                        pass
                    try:
                        proc.wait(timeout=1.0)
                    except subprocess.TimeoutExpired:
                        pass
            if proc.stdout is not None:
                try:
                    proc.stdout.close()
                except OSError:
                    pass

        reader = self._reader
        self._reader = None
        if reader is not None and reader.is_alive() and reader is not threading.current_thread():
            reader.join(timeout=1.0)

        stderr_file = self._stderr
        self._stderr = None
        if stderr_file is not None:
            with self._stderr_lock:
                try:
                    stderr_file.close()
                except OSError:
                    pass

    def _read_loop(self) -> None:
        proc = self._process
        stdout = proc.stdout if proc is not None else None
        try:
            if stdout is None:
                return
            for raw_line in stdout:
                if not raw_line or not raw_line.strip():
                    continue
                try:
                    text = raw_line.decode("utf-8")
                    message = json.loads(
                        text,
                        parse_constant=lambda val: (_ for _ in ()).throw(
                            ValueError(f"Non-standard JSON constant: {val}")
                        ),
                    )
                    self._responses.put(message)
                except Exception as exc:
                    self._responses.put(exc)
        except Exception as exc:
            self._responses.put(exc)
        finally:
            self._responses.put(EOFError("MCP server closed stdout"))

    def stderr_tail(self, limit: int = 8192) -> str:
        """Return the last ``limit`` bytes of subprocess stderr (Windows & POSIX safe)."""
        stderr_file = self._stderr
        if stderr_file is None or limit <= 0:
            return ""
        with self._stderr_lock:
            if stderr_file.closed:
                return ""
            fd = stderr_file.fileno()
            if hasattr(os, "pread"):
                size = os.fstat(fd).st_size
                return os.pread(fd, limit, max(0, size - limit)).decode(
                    "utf-8", errors="replace"
                )
            stderr_file.flush()
            size = os.fstat(fd).st_size
            stderr_file.seek(max(0, size - limit))
            try:
                data = stderr_file.read(limit)
            finally:
                stderr_file.seek(0, os.SEEK_END)
        return data.decode("utf-8", errors="replace")

    def _write_message(self, payload: dict[str, Any]) -> None:
        proc = self._process
        if not self._opened or self._closed or proc is None or proc.stdin is None:
            raise RuntimeError("McpClient is not open; call open() or use a 'with' block")
        encoded = json.dumps(
            payload, allow_nan=False, ensure_ascii=False, separators=(",", ":")
        ).encode("utf-8")
        if len(encoded) + 1 > MAX_MCP_REQUEST_BYTES:
            raise ValueError(
                f"MCP request exceeds {MAX_MCP_REQUEST_BYTES} byte framing limit"
            )
        try:
            proc.stdin.write(encoded + b"\n")
            proc.stdin.flush()
        except BrokenPipeError as exc:
            tail = self.stderr_tail().strip()
            detail = f"; stderr: {tail}" if tail else ""
            raise EOFError(f"MCP server closed stdin unexpectedly{detail}") from exc

    def _notify_locked(self, method: str, params: dict[str, Any] | None = None) -> None:
        message: dict[str, Any] = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            message["params"] = params
        self._write_message(message)

    def _request_locked(
        self,
        method: str,
        params: dict[str, Any] | None = None,
        *,
        timeout: float | None = None,
    ) -> Any:
        req_id = self._next_id
        self._next_id += 1
        message: dict[str, Any] = {
            "jsonrpc": "2.0",
            "id": req_id,
            "method": method,
        }
        if params is not None:
            message["params"] = params
        self._write_message(message)

        effective_timeout = self.timeout if timeout is None else float(timeout)
        deadline = time.monotonic() + effective_timeout
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError(
                    f"MCP request {method!r} (id={req_id}) timed out after {effective_timeout:g}s"
                )
            try:
                item = self._responses.get(timeout=remaining)
            except queue.Empty:
                raise TimeoutError(
                    f"MCP request {method!r} (id={req_id}) timed out after {effective_timeout:g}s"
                ) from None

            if isinstance(item, EOFError):
                tail = self.stderr_tail().strip()
                if tail:
                    raise EOFError(
                        f"MCP server closed stdout on {method!r} (id={req_id}); stderr: {tail}"
                    ) from None
                raise EOFError(
                    f"MCP server closed stdout on {method!r} (id={req_id})"
                ) from None
            if isinstance(item, BaseException):
                raise item
            if not isinstance(item, dict):
                raise ValueError(f"Invalid JSON-RPC message from MCP server: {item!r}")

            # Ignore server-initiated notifications (no 'id' field).
            if "id" not in item:
                self._notifications.append(item)
                continue

            if item.get("id") != req_id:
                raise ValueError(
                    f"Mismatched JSON-RPC response id: expected {req_id!r}, got {item.get('id')!r}"
                )

            if "error" in item and item["error"] is not None:
                err = item["error"]
                if isinstance(err, dict):
                    raise McpError(
                        method,
                        err.get("message", err),
                        code=err.get("code"),
                    )
                raise McpError(method, err)

            return item.get("result")

    def notify(self, method: str, params: dict[str, Any] | None = None) -> None:
        """Send a JSON-RPC 2.0 notification (no response expected)."""
        with self._lock:
            self._notify_locked(method, params)

    def request(
        self,
        method: str,
        params: dict[str, Any] | None = None,
        *,
        timeout: float | None = None,
    ) -> Any:
        """Send a raw JSON-RPC 2.0 request and return its ``result`` payload."""
        with self._lock:
            return self._request_locked(method, params, timeout=timeout)

    def ping(self, *, timeout: float | None = None) -> dict[str, Any]:
        """Ping the MCP server."""
        result = self.request("ping", {}, timeout=timeout)
        return result if isinstance(result, dict) else {}

    def list_tools(self) -> list[dict[str, Any]]:
        """List all tools advertised by the MCP server."""
        result = self.request("tools/list", {})
        if not isinstance(result, dict) or not isinstance(result.get("tools"), list):
            raise ValueError(f"Unexpected tools/list response: {result!r}")
        return result["tools"]

    def list_resources(self) -> list[dict[str, Any]]:
        """List all read-only resources advertised by the MCP server."""
        result = self.request("resources/list", {})
        if not isinstance(result, dict) or not isinstance(result.get("resources"), list):
            raise ValueError(f"Unexpected resources/list response: {result!r}")
        return result["resources"]

    def read_resource(self, uri: str) -> str:
        """Read a resource by URI and return its text contents."""
        result = self.request("resources/read", {"uri": uri})
        if not isinstance(result, dict) or not isinstance(result.get("contents"), list):
            raise ValueError(f"Unexpected resources/read response for {uri!r}: {result!r}")
        contents = result["contents"]
        if not contents:
            return ""
        parts: list[str] = []
        for entry in contents:
            if not isinstance(entry, dict):
                continue
            if isinstance(entry.get("text"), str):
                parts.append(entry["text"])
            elif isinstance(entry.get("blob"), str):
                parts.append(base64.b64decode(entry["blob"]).decode("utf-8", errors="replace"))
        return "\n".join(parts)

    def call_tool(
        self,
        name: str,
        arguments: dict[str, Any] | None = None,
        *,
        check: bool = True,
        timeout: float | None = None,
    ) -> dict[str, Any]:
        """Call an MCP tool and return a parsed response envelope.

        Returns ``{"data": parsed_json_or_text, "images": [bytes, ...],
        "is_error": bool, "raw": result}``. When ``check=True`` and the tool
        returns ``isError: true``, raises :class:`McpError` with diagnostic
        details and recovery hint.
        """
        result = self.request(
            "tools/call",
            {
                "name": name,
                "arguments": {} if arguments is None else dict(arguments),
            },
            timeout=timeout,
        )
        if not isinstance(result, dict):
            raise ValueError(f"Unexpected tools/call response for {name!r}: {result!r}")

        data, images, is_error = _parse_tool_result(result)
        envelope = {
            "data": data,
            "images": images,
            "is_error": is_error,
            "raw": result,
        }
        if check and is_error:
            raise McpError(name, data)
        return envelope

    def build_primitive(
        self,
        kind: str,
        *,
        size: Sequence[float] | None = None,
        radius: float | None = None,
        height: float | None = None,
        cylinder_height: float | None = None,
        bottom_radius: float | None = None,
        top_radius: float | None = None,
        major_radius: float | None = None,
        minor_radius: float | None = None,
        segments: int | None = None,
        rings: int | None = None,
        minor_segments: int | None = None,
        hemisphere_rings: int | None = None,
        profile: Mapping[str, Any] | None = None,
        output_prefix: str | None = None,
        prepare_only: bool | None = None,
        expected_revision: int | None = None,
        request_id: str | None = None,
        detail: str | None = None,
        check: bool = True,
        timeout: float | None = None,
    ) -> dict[str, Any]:
        """Create a starting primitive via ``build_primitive``."""
        arguments: dict[str, Any] = {"kind": kind}
        if size is not None:
            arguments["size"] = list(size)
        for key, value in (
            ("radius", radius),
            ("height", height),
            ("cylinder_height", cylinder_height),
            ("bottom_radius", bottom_radius),
            ("top_radius", top_radius),
            ("major_radius", major_radius),
            ("minor_radius", minor_radius),
            ("segments", segments),
            ("rings", rings),
            ("minor_segments", minor_segments),
            ("hemisphere_rings", hemisphere_rings),
            ("output_prefix", output_prefix),
            ("prepare_only", prepare_only),
            ("expected_revision", expected_revision),
            ("request_id", request_id),
            ("detail", detail),
        ):
            if value is not None:
                arguments[key] = value
        if profile is not None:
            arguments["profile"] = dict(profile)
        return self.call_tool("build_primitive", arguments, check=check, timeout=timeout)

    def select_geometry(
        self,
        name: str,
        normal: Sequence[float],
        *,
        min_dot: float | None = None,
        expected_revision: int | None = None,
        request_id: str | None = None,
        check: bool = True,
        timeout: float | None = None,
    ) -> dict[str, Any]:
        """Select faces matching ``normal`` into named selection ``name``."""
        arguments: dict[str, Any] = {
            "name": name,
            "normal": list(normal),
        }
        if min_dot is not None:
            arguments["min_dot"] = min_dot
        if expected_revision is not None:
            arguments["expected_revision"] = expected_revision
        if request_id is not None:
            arguments["request_id"] = request_id
        return self.call_tool("select_geometry", arguments, check=check, timeout=timeout)

    def boolean_op(
        self,
        operation: str,
        *,
        tool: Mapping[str, Any] | None = None,
        tools: Sequence[Mapping[str, Any]] | None = None,
        output_prefix: str | None = None,
        prepare_only: bool | None = None,
        expected_revision: int | None = None,
        request_id: str | None = None,
        check: bool = True,
        timeout: float | None = None,
    ) -> dict[str, Any]:
        """Run an exact solid Boolean (``union``, ``difference``, or ``intersection``)."""
        arguments: dict[str, Any] = {"operation": operation}
        if tool is not None:
            arguments["tool"] = dict(tool)
        if tools is not None:
            arguments["tools"] = [dict(item) for item in tools]
        for key, value in (
            ("output_prefix", output_prefix),
            ("prepare_only", prepare_only),
            ("expected_revision", expected_revision),
            ("request_id", request_id),
        ):
            if value is not None:
                arguments[key] = value
        return self.call_tool("boolean_op", arguments, check=check, timeout=timeout)

    def bevel_edges(
        self,
        width: float,
        *,
        target: str | None = None,
        segments: int | None = None,
        output_prefix: str | None = None,
        prepare_only: bool | None = None,
        expected_revision: int | None = None,
        request_id: str | None = None,
        check: bool = True,
        timeout: float | None = None,
    ) -> dict[str, Any]:
        """Chamfer (``segments=1``) or round-bevel edges on ``target`` (or ``'all'``)."""
        arguments: dict[str, Any] = {"width": width}
        for key, value in (
            ("target", target),
            ("segments", segments),
            ("output_prefix", output_prefix),
            ("prepare_only", prepare_only),
            ("expected_revision", expected_revision),
            ("request_id", request_id),
        ):
            if value is not None:
                arguments[key] = value
        return self.call_tool("bevel_edges", arguments, check=check, timeout=timeout)

    def render_preview(
        self,
        *,
        source: str | None = None,
        format: str = "png",
        view: str | None = None,
        size: int | None = None,
        wireframe: bool | None = None,
        annotate: bool | None = None,
        labels: bool | None = None,
        label_roles: Sequence[str] | None = None,
        shading: str | None = None,
        aa: bool | None = None,
        ao: bool | None = None,
        perspective: bool | None = None,
        clip_name: str | None = None,
        clip_time: float | None = None,
        morph_weights: Mapping[str, float] | None = None,
        morph_names: Sequence[str] | None = None,
        section_plane: Mapping[str, Any] | None = None,
        token: str | None = None,
        lod_level: int | None = None,
        path: str | os.PathLike[str] | None = None,
        overlays: Sequence[Mapping[str, Any]] | None = None,
        materials: Mapping[str, Any] | None = None,
        focus_role: str | None = None,
        camera_eye: Sequence[float] | None = None,
        camera_target: Sequence[float] | None = None,
        show_bones: bool | None = None,
        show_colliders: bool | None = None,
        show_sockets: bool | None = None,
        check: bool = True,
        timeout: float | None = None,
    ) -> dict[str, Any]:
        """Render a PNG or standalone HTML preview via ``render_preview``."""
        arguments: dict[str, Any] = {"format": format}
        for key, value in (
            ("source", source),
            ("view", view),
            ("size", size),
            ("wireframe", wireframe),
            ("annotate", annotate),
            ("labels", labels),
            ("shading", shading),
            ("aa", aa),
            ("ao", ao),
            ("perspective", perspective),
            ("clip_name", clip_name),
            ("clip_time", clip_time),
            ("token", token),
            ("lod_level", lod_level),
            ("focus_role", focus_role),
            ("show_bones", show_bones),
            ("show_colliders", show_colliders),
            ("show_sockets", show_sockets),
        ):
            if value is not None:
                arguments[key] = value
        if label_roles is not None:
            arguments["label_roles"] = list(label_roles)
        if morph_weights is not None:
            arguments["morph_weights"] = dict(morph_weights)
        if morph_names is not None:
            arguments["morph_names"] = list(morph_names)
        if section_plane is not None:
            arguments["section_plane"] = dict(section_plane)
        if path is not None:
            arguments["path"] = os.fspath(path)
        if overlays is not None:
            arguments["overlays"] = [dict(item) for item in overlays]
        if materials is not None:
            arguments["materials"] = dict(materials)
        if camera_eye is not None:
            arguments["camera_eye"] = list(camera_eye)
        if camera_target is not None:
            arguments["camera_target"] = list(camera_target)
        return self.call_tool("render_preview", arguments, check=check, timeout=timeout)

    def prepare_edit(
        self,
        commands: Sequence[Mapping[str, Any]],
        *,
        goals: Sequence[Mapping[str, Any]] | None = None,
        expected_revision: int | None = None,
        request_id: str | None = None,
        detail: str | None = None,
        check: bool = True,
        timeout: float | None = None,
    ) -> dict[str, Any]:
        """Stage and validate document commands into a private preview token."""
        arguments: dict[str, Any] = {"commands": [dict(cmd) for cmd in commands]}
        if goals is not None:
            arguments["goals"] = [dict(goal) for goal in goals]
        for key, value in (
            ("expected_revision", expected_revision),
            ("request_id", request_id),
            ("detail", detail),
        ):
            if value is not None:
                arguments[key] = value
        return self.call_tool("prepare_edit", arguments, check=check, timeout=timeout)

    def commit_edit(
        self,
        token: str,
        *,
        detail: str | None = None,
        request_id: str | None = None,
        check: bool = True,
        timeout: float | None = None,
    ) -> dict[str, Any]:
        """Atomically publish a previously prepared preview ``token``."""
        arguments: dict[str, Any] = {"token": token}
        if detail is not None:
            arguments["detail"] = detail
        if request_id is not None:
            arguments["request_id"] = request_id
        return self.call_tool("commit_edit", arguments, check=check, timeout=timeout)

    def discard_edit(
        self,
        token: str,
        *,
        check: bool = True,
        timeout: float | None = None,
    ) -> dict[str, Any]:
        """Discard a staged preview ``token`` without mutating published state."""
        return self.call_tool("discard_edit", {"token": token}, check=check, timeout=timeout)

    def export_mesh(
        self,
        action: str,
        path: str | os.PathLike[str],
        *,
        triangulated: bool | None = None,
        ascii: bool | None = None,
        unit: str | None = None,
        units: str | None = None,
        metres_per_model_unit: float | None = None,
        options: Mapping[str, Any] | None = None,
        asset_name: str | None = None,
        include_lods: bool | None = None,
        include_colliders: bool | None = None,
        texture_files: Mapping[str, str] | None = None,
        target: Mapping[str, Any] | None = None,
        placement: Sequence[float] | None = None,
        max_world_error: float | None = None,
        expected_revision: int | None = None,
        detail: str | None = None,
        check: bool = True,
        timeout: float | None = None,
    ) -> dict[str, Any]:
        """Export, import, save, or load meshes and binary packs via ``export_mesh``."""
        arguments: dict[str, Any] = {"action": action, "path": os.fspath(path)}
        for key, value in (
            ("triangulated", triangulated),
            ("ascii", ascii),
            ("unit", unit),
            ("units", units),
            ("metres_per_model_unit", metres_per_model_unit),
            ("asset_name", asset_name),
            ("include_lods", include_lods),
            ("include_colliders", include_colliders),
            ("max_world_error", max_world_error),
            ("expected_revision", expected_revision),
            ("detail", detail),
        ):
            if value is not None:
                arguments[key] = value
        if options is not None:
            arguments["options"] = dict(options)
        if texture_files is not None:
            arguments["texture_files"] = dict(texture_files)
        if target is not None:
            arguments["target"] = dict(target)
        if placement is not None:
            arguments["placement"] = list(placement)
        return self.call_tool("export_mesh", arguments, check=check, timeout=timeout)

    def inspect_scene(
        self,
        view: str = "status",
        *,
        target: Mapping[str, Any] | None = None,
        plane: Mapping[str, Any] | None = None,
        token: str | None = None,
        name: str | None = None,
        distances: Sequence[float] | None = None,
        parameterization: Any = None,
        detail: str | None = None,
        detail_limit: int | None = None,
        max_corners: int | None = None,
        expected_revision: int | None = None,
        expected_document_id: str | None = None,
        part: str | None = None,
        check: bool = True,
        timeout: float | None = None,
    ) -> dict[str, Any]:
        """Inspect scene status, topology, selections, program, or history."""
        arguments: dict[str, Any] = {"view": view}
        for key, value in (
            ("token", token),
            ("name", name),
            ("parameterization", parameterization),
            ("detail", detail),
            ("detail_limit", detail_limit),
            ("max_corners", max_corners),
            ("expected_revision", expected_revision),
            ("expected_document_id", expected_document_id),
            ("part", part),
        ):
            if value is not None:
                arguments[key] = value
        if target is not None:
            arguments["target"] = dict(target)
        if plane is not None:
            arguments["plane"] = dict(plane)
        if distances is not None:
            arguments["distances"] = list(distances)
        return self.call_tool("inspect_scene", arguments, check=check, timeout=timeout)

    def undo_redo(
        self,
        action: str,
        *,
        expected_revision: int | None = None,
        detail: str | None = None,
        check: bool = True,
        timeout: float | None = None,
    ) -> dict[str, Any]:
        """Step ``undo``, ``redo``, or ``reset`` across published revisions."""
        arguments: dict[str, Any] = {"action": action}
        if expected_revision is not None:
            arguments["expected_revision"] = expected_revision
        if detail is not None:
            arguments["detail"] = detail
        return self.call_tool("undo_redo", arguments, check=check, timeout=timeout)

    def save_preview(
        self,
        path: str | os.PathLike[str],
        *,
        view: str = "quad_sheet",
        size: int = 256,
        wireframe: bool = True,
        annotate: bool = True,
        labels: bool = False,
        shading: str = "clay",
        token: str | None = None,
        label_roles: Sequence[str] | None = None,
        materials: Mapping[str, Any] | None = None,
        source: str | None = None,
        aa: bool | None = None,
        ao: bool | None = None,
        perspective: bool | None = None,
        section_plane: Mapping[str, Any] | None = None,
        lod_level: int | None = None,
        clip_name: str | None = None,
        clip_time: float | None = None,
        morph_weights: Mapping[str, float] | None = None,
        focus_role: str | None = None,
        camera_eye: Sequence[float] | None = None,
        camera_target: Sequence[float] | None = None,
        show_bones: bool | None = None,
        show_colliders: bool | None = None,
        show_sockets: bool | None = None,
        timeout: float | None = None,
    ) -> dict[str, Any]:
        """Render a PNG preview via ``render_preview`` and write its bytes to ``path``."""
        response = self.render_preview(
            source=source,
            format="png",
            view=view,
            size=size,
            wireframe=wireframe,
            annotate=annotate,
            labels=labels,
            label_roles=label_roles,
            shading=shading,
            aa=aa,
            ao=ao,
            perspective=perspective,
            clip_name=clip_name,
            clip_time=clip_time,
            morph_weights=morph_weights,
            section_plane=section_plane,
            token=token,
            lod_level=lod_level,
            materials=materials,
            focus_role=focus_role,
            camera_eye=camera_eye,
            camera_target=camera_target,
            show_bones=show_bones,
            show_colliders=show_colliders,
            show_sockets=show_sockets,
            check=True,
            timeout=timeout,
        )
        images = response["images"]
        if not images:
            raise McpError(
                "render_preview",
                {"error": "render_preview did not return an image block", "data": response["data"]},
            )
        target = Path(path)
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(images[0])
        return response
