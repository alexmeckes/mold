"""Transport for Rust geometry diagnostics; no Python numerical fallback.

An active Client supplies its pinned executable/session. Standalone callers may
set MESH_GEOMETRY_BINARY (or MESH_TEST_BINARY in tests); repository and packaged
SDK layouts also locate their adjacent release executable.
"""
from contextvars import ContextVar
import json
import os
from pathlib import Path
import shutil
import subprocess

_active_client = ContextVar("mesh_geometry_client", default=None)
MAX_INPUT_BYTES = 64 * 1024 * 1024


def _binary(client=None):
    if client is not None:
        return client.binary
    configured = os.environ.get("MESH_GEOMETRY_BINARY") or os.environ.get("MESH_TEST_BINARY")
    if configured:
        return str(Path(shutil.which(configured) or configured).resolve())
    here = Path(__file__).resolve()
    for path in (here.parent / "mesh-cli", here.parent.parent / "mesh-cli",
                 here.parent.parent.parent / "target" / "release" / "mesh-cli"):
        if path.is_file():
            return str(path)
    raise ValueError("Rust geometry checks require mesh-cli; set MESH_GEOMETRY_BINARY to a current build")


def verify(checker, *, path=None, mesh=None, options=None):
    from mesh_obj_check import ObjCheckError
    from mesh_kernel import KernelError, MAX_REQUEST_BYTES
    request = {"checker": checker, "options": {} if options is None else options}
    if path is not None:
        request["path"] = str(Path(path).resolve())
    if mesh is not None:
        request["mesh"] = mesh
    try:
        payload = json.dumps(request, allow_nan=False, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    except (TypeError, ValueError, OverflowError) as error:
        raise ObjCheckError("Invalid geometry check request: " + str(error)) from error
    if len(payload) > MAX_INPUT_BYTES:
        raise ObjCheckError("verification input exceeds 64 MiB")
    client = _active_client.get()
    try:
        envelope = {"command": "verify_export", "request": request}
        if client is not None and len(payload) + 64 < MAX_REQUEST_BYTES:
            result = client.call(envelope)
        else:
            completed = subprocess.run([_binary(client), "verify-export"], input=payload,
                                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=120)
            if completed.returncode != 0:
                raise ObjCheckError("Rust geometry checker failed; rebuild mesh-cli with verify-export support: " +
                                    completed.stderr.decode("utf-8", errors="replace")[-2048:])
            response = json.loads(completed.stdout)
            if not isinstance(response, dict) or type(response.get("ok")) is not bool:
                raise ObjCheckError("Invalid Rust geometry response envelope")
            if not response["ok"]:
                raise KernelError(response)
            result = response.get("result")
        if not isinstance(result, dict) or "report" not in result or result.get("executor") != "cpu_export_diagnostic":
            raise ObjCheckError("Invalid Rust geometry report; use a matching mesh-cli build")
        return result["report"]
    except KernelError as error:
        raise ObjCheckError(str(error)) from error
