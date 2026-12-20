"""Bounded finite correspondence probes for ordinary native sampled surfaces."""


def check_field(snapshot, *, max_error=None):
    """Inspect seven uniform barycentric probes per actual represented triangle."""
    from .mesh_rust_checks import verify

    return verify("field", options={"snapshot": snapshot, "max_error": max_error})
