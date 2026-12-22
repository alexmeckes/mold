"""JSONL client transport and cross-platform Mold (`mold` / `mesh-cli`) binary discovery."""
import os
from pathlib import Path
import shutil

from mold._legacy.mesh_kernel import (
    Client,
    KernelError,
    MAX_REQUEST_BYTES,
    Preview,
    RequestTimeout,
)

from .mcp_client import McpClient, McpError

__all__ = [
    "Client",
    "McpClient",
    "McpError",
    "Preview",
    "KernelError",
    "MAX_REQUEST_BYTES",
    "RequestTimeout",
    "find_binary",
    "load_binary",
    "mcp_stdio_command",
    "open_client",
    "save_binary",
]

_ENV_VARS = ("MOLD_BINARY", "MESH_GEOMETRY_BINARY", "MESH_CLI", "MESH_TEST_BINARY")


def _binary_names():
    return (
        ("mold.exe", "mold", "mesh-cli.exe", "mesh-cli")
        if os.name == "nt"
        else ("mold", "mesh-cli")
    )


def _resolve_candidate(candidate):
    text = os.fspath(candidate)
    if not text:
        return None
    path = Path(text)
    if path.is_file():
        return str(path.resolve())
    if os.name == "nt" and not path.suffix:
        exe = path.with_suffix(".exe")
        if exe.is_file():
            return str(exe.resolve())
    located = shutil.which(text)
    if located:
        return str(Path(located).resolve())
    return None


def find_binary(binary=None):
    """Locate the ``mold`` (or legacy ``mesh-cli``) executable across platforms.

    Resolution order:
    1. Explicit ``binary`` argument
    2. ``MOLD_BINARY`` environment variable
    3. ``MESH_GEOMETRY_BINARY`` environment variable
    4. ``MESH_CLI`` environment variable
    5. ``MESH_TEST_BINARY`` environment variable
    6. ``PATH`` lookup (``mold`` / ``mesh-cli``, checking ``.exe`` on Windows)
    7. Repository ``target/release`` (and adjacent SDK bundle directories)
    """
    if binary is not None:
        resolved = _resolve_candidate(binary)
        if resolved is not None:
            return resolved
        raise FileNotFoundError(f"mold binary not found: {binary}")

    for env_name in _ENV_VARS:
        configured = os.environ.get(env_name)
        if configured:
            resolved = _resolve_candidate(configured)
            if resolved is not None:
                return resolved
            raise FileNotFoundError(
                f"{env_name} does not point to an existing mold (or mesh-cli) binary: {configured}"
            )

    names = _binary_names()
    for name in names:
        located = shutil.which(name)
        if located:
            return str(Path(located).resolve())

    here = Path(__file__).resolve()
    search_dirs = []
    if len(here.parents) >= 4:
        search_dirs.append(here.parents[3] / "target" / "release")
    if len(here.parents) >= 2:
        search_dirs.append(here.parents[1])
    if len(here.parents) >= 3:
        search_dirs.append(here.parents[2])
    for directory in search_dirs:
        for name in names:
            path = directory / name
            if path.is_file():
                return str(path.resolve())

    raise FileNotFoundError(
        "Could not locate mold (or mesh-cli); pass binary=..., set MOLD_BINARY, "
        "MESH_GEOMETRY_BINARY, MESH_CLI, or MESH_TEST_BINARY, add mold to PATH, "
        "or build target/release/mold"
    )


def mcp_stdio_command(*, binary=None, reference=False):
    """Return the command list to launch the ``mold mcp`` stdio server."""
    argv = [find_binary(binary), "mcp"]
    if reference:
        argv.append("--reference")
    return argv


def open_client(*, binary=None, reference=False, timeout=60):
    """Open a ``mold`` / ``mesh-cli`` JSONL Client using automatic binary discovery."""
    return Client(find_binary(binary), reference=reference, timeout=timeout)


def save_binary(client, path):
    """Save the active ordinary document as a deduplicated binary checkpoint."""
    return client.call({"command": "save_binary", "path": os.fspath(path)})


def load_binary(client, path, *, expected_revision=None, detail="compact"):
    """Load a deduplicated binary checkpoint into the active ordinary session."""
    if detail not in ("compact", "full"):
        raise ValueError("detail must be 'compact' or 'full'")
    if expected_revision is None:
        if client.revision is None:
            client.inspect(detail="compact")
        expected_revision = client.revision
    return client.call(
        {
            "command": "load_binary",
            "path": os.fspath(path),
            "expected_revision": expected_revision,
            "detail": detail,
        }
    )
