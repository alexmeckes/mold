"""Mold — curated Python SDK alias for the exact Rust 3D modeling kernel.

Re-exports all public symbols from ``geometry_kernel`` without eagerly importing
optional visual dependencies (``numpy`` / ``Pillow``).
"""
from __future__ import annotations

import geometry_kernel as _gk
from geometry_kernel import (  # noqa: F401
    Client,
    KernelError,
    MAX_REQUEST_BYTES,
    McpClient,
    McpError,
    Preview,
    RequestTimeout,
    checks,
    drawings,
    edits,
    find_binary,
    load_binary,
    mcp_stdio_command,
    modeling,
    open_client,
    review,
    save_binary,
    transport,
)

__all__ = list(_gk.__all__)


def __getattr__(name: str):
    return getattr(_gk, name)


def __dir__() -> list[str]:
    return sorted(set(globals()) | set(dir(_gk)))
