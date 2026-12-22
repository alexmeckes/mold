"""Bounded inspection of static, self-contained GLB triangle scenes."""

from .mesh_obj_check import ObjCheckError
from .mesh_rust_checks import verify


class GlbCheckError(ValueError):
    """Malformed, unsupported or over-budget GLB (bounded diagnostic text)."""


def check_glb(path):
    """Inspect the active static GLB scene in native Z-up metres."""
    try:
        return verify("glb", path=path)
    except ObjCheckError as error:
        raise GlbCheckError(str(error)) from error
