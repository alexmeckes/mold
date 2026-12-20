"""Bounded axis-line material queries on actual triangular world-space OBJ.

Predicates and depths use exact rationals of represented f64 values. Tolerance
applies only to expected interval endpoints. This checks orientation along the
requested lines, not global intersections or nesting of unprobed shells.
Reported depths are nearest f64 values; unrepresentable interval separation
rejects. Expected comparisons retain exact rational intersection depths.
"""

import math

from .mesh_obj_check import MAX_ABS_COORDINATE


MAX_PROBES = 32
MAX_BATCHED_PROBES = 1024
MAX_TRIANGLES = 100_000
MAX_INTERVALS = 4096


def _number(value, label):
    if type(value) not in (int, float):
        raise ValueError(f"{label} must be a finite f64 number")
    try:
        result = float(value)
    except (ValueError, OverflowError):
        raise ValueError(f"{label} must be a finite f64 number") from None
    if not math.isfinite(result) or abs(result) > MAX_ABS_COORDINATE or result != value:
        raise ValueError(f"{label} must be a finite representable f64 within coordinate bounds")
    return result


def validate_material_probes(probes, *, tolerance, require_expected=False):
    """Validate the public query shape before reading a mesh or building a model.

    Returns a normalized copy. Explicit expectations may be empty (wholly void).
    The two `at` coordinates follow XYZ order with the queried axis omitted.
    """
    tolerance = _number(tolerance, "tolerance")
    if tolerance < 0:
        raise ValueError("tolerance must be nonnegative")
    if type(require_expected) is not bool:
        raise ValueError("require_expected must be boolean")
    if not isinstance(probes, dict) or not 1 <= len(probes) <= MAX_PROBES:
        raise ValueError(f"probes must map 1 to {MAX_PROBES} names to probe objects")
    normalized = {}
    interval_count = 0
    for name, probe in probes.items():
        if not isinstance(name, str) or not name or len(name) > 256:
            raise ValueError("probe names must contain 1 to 256 characters")
        if (not isinstance(probe, dict) or set(probe) - {"axis", "at", "expected"}
                or not {"axis", "at"} <= set(probe)):
            raise ValueError(f"probe {name!r} requires axis, at and optional expected only")
        axis = probe["axis"]
        if not isinstance(axis, str) or axis not in ("X", "Y", "Z"):
            raise ValueError(f"probe {name!r} axis must be X, Y or Z")
        at = probe["at"]
        if not isinstance(at, (list, tuple)) or len(at) != 2:
            raise ValueError(f"probe {name!r} at requires two world coordinates")
        item = {"axis": axis, "at": [_number(v, "at coordinate") for v in at]}
        if require_expected and "expected" not in probe:
            raise ValueError(f"probe {name!r} requires explicit expected material intervals")
        if "expected" in probe:
            expected = probe["expected"]
            if not isinstance(expected, (list, tuple)) or len(expected) > MAX_INTERVALS:
                raise ValueError(f"probe {name!r} expected must be a bounded interval list")
            intervals = []
            for interval in expected:
                if not isinstance(interval, (list, tuple)) or len(interval) != 2:
                    raise ValueError("expected intervals require [lower, upper] endpoints")
                lo, hi = (_number(v, "expected endpoint") for v in interval)
                if lo >= hi or (intervals and lo <= intervals[-1][1]):
                    raise ValueError("expected intervals must have positive length and be sorted, disjoint and separated")
                intervals.append([lo, hi])
            interval_count += len(intervals)
            if interval_count > MAX_INTERVALS:
                raise ValueError("expected interval budget exceeded")
            item["expected"] = intervals
        normalized[name] = item
    return normalized


def check_material_intervals(path, probes, *, tolerance):
    """Audit up to 32 probes against the actual triangular OBJ in Rust."""
    from .mesh_rust_checks import verify
    normalized = validate_material_probes(probes, tolerance=tolerance)
    return verify("material_intervals", path=path, options={
        "probes": normalized, "tolerance": float(tolerance), "probe_order": list(normalized),
    })


def check_material_intervals_batched(path, probes, *, tolerance):
    """Audit up to 1024 probes with a shared whole-request work budget."""
    from .mesh_rust_checks import verify
    if not isinstance(probes, dict) or not 1 <= len(probes) <= MAX_BATCHED_PROBES:
        raise ValueError(f"probes must map 1 to {MAX_BATCHED_PROBES} names to probe objects")
    items = list(probes.items())
    normalized = {}
    expected_count = 0
    for start in range(0, len(items), MAX_PROBES):
        batch = validate_material_probes(dict(items[start:start + MAX_PROBES]),
                                         tolerance=tolerance)
        expected_count += sum(len(probe.get("expected", [])) for probe in batch.values())
        if expected_count > MAX_INTERVALS:
            raise ValueError("expected interval budget exceeded")
        normalized.update(batch)
    return verify("material_intervals_batched", path=path, options={
        "probes": normalized, "tolerance": float(tolerance), "probe_order": list(normalized),
    })
