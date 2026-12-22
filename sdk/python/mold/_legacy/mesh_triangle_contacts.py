"""Bounded exact triangle-contact audits, implemented in Rust."""
MAX_TRIANGLES = 1_000
MAX_PAIRS = 499_500
MAX_EXACT_CANDIDATES = 100_000


def check_self_intersections(path):
    from .mesh_rust_checks import verify
    return verify("self_intersections", path=path)
