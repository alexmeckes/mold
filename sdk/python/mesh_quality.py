"""Explicit read-only ordinary-mesh quality policies; see mesh-quality.md."""
import copy
import json
import math

__all__ = ["assess_mesh_quality"]

_LIMITS = {
    "minimum_triangle_shape": (0, 1, "triangle_shape", "min", "minimum"),
    "minimum_triangle_angle_degrees": (0, 60, "triangle_minimum_angle_degrees", "min", "minimum"),
    "maximum_triangle_edge_ratio": (1, None, "triangle_edge_ratio", "max", "maximum"),
    "maximum_sampled_distance": (0, None, None, "maximum_sampled_distance", "maximum"),
    "maximum_sampled_normal_deviation_degrees":
        (0, 180, None, "maximum_sampled_normal_deviation_degrees", "maximum"),
}
_OPTIONS = {"max_samples_per_direction": (256, 4096),
            "max_triangle_tests": (2000000, 2000000), "hotspot_limit": (16, 64)}


def _finite(value):
    try:
        return type(value) in (int, float) and math.isfinite(value)
    except OverflowError:
        return False


def _count(value, label, maximum):
    if type(value) is not int or not 0 <= value <= maximum:
        raise ValueError("Invalid quality diagnostic " + label)
    return value


def _distribution(value, label, expected_count=None):
    if not isinstance(value, dict):
        raise ValueError("Missing quality diagnostic " + label)
    count = _count(value.get("count"), label + " count", 32768)
    if expected_count is not None and count != expected_count:
        raise ValueError("Inconsistent quality diagnostic " + label + " count")
    for field in ("min", "max", "mean", "rms", "p05", "median", "p95"):
        if not _finite(value.get(field)) or value[field] < 0:
            raise ValueError("Invalid quality diagnostic " + label + " " + field)
    if not value["min"] <= value["p05"] <= value["median"] <= value["p95"] <= value["max"]:
        raise ValueError("Inconsistent quality diagnostic " + label + " distribution")
    return value


def _bounded_json(value):
    # Validate depth/work before serialization or recursive copying. An ancestor
    # cycle is rejected by the same finite depth bound. Restrict to JSON values
    # so keys/tuples/custom serializers cannot silently change the reference.
    pending = [(value, 0)]
    visited = 0
    while pending:
        item, depth = pending.pop()
        visited += 1
        if visited > 524288 or depth > 64:
            raise ValueError("mesh quality request exceeds JSON depth/work bounds")
        if type(item) is dict:
            if len(item) > 524288 or any(type(key) is not str for key in item):
                raise ValueError("mesh quality request requires JSON string keys")
            pending.extend((child, depth+1) for child in item.values())
        elif type(item) is list:
            if len(item) > 524288:
                raise ValueError("mesh quality request exceeds JSON work bound")
            pending.extend((child, depth+1) for child in item)
        elif item is not None and type(item) not in (str, bool) and not _finite(item):
            raise ValueError("mesh quality request requires finite JSON values")
    encoded = json.dumps(value, allow_nan=False, ensure_ascii=False, separators=(",", ":"))
    if len(encoded.encode("utf-8")) + 1 > 1024*1024:
        raise ValueError("mesh quality request exceeds 1 MiB")
    return json.loads(encoded)


def assess_mesh_quality(client, policy, *, expected_revision, reference=None, options=None):
    """Measure an explicit policy without editing or inferring visual acceptance.

    Return ``status`` (pass/fail), individual ``checks``, and copied inputs and
    native ``inspection`` evidence. Inclusive limits have no defaults. Empty
    triangle domains fail requested triangle limits. Malformed evidence raises
    ValueError; kernel rejections/timeouts propagate without retries.
    """
    if type(expected_revision) is not int or not 0 <= expected_revision <= 2**64-1:
        raise ValueError("expected_revision must be a u64 Python integer")
    if type(policy) is not dict or not policy or policy.keys() - _LIMITS.keys():
        raise ValueError("policy requires one or more supported explicit quality limits")
    for name, value in policy.items():
        lo, hi, *_ = _LIMITS[name]
        if not _finite(value) or value < lo or (hi is not None and value > hi):
            raise ValueError("Invalid quality policy limit " + name)
    if options is not None and (type(options) is not dict or options.keys() - _OPTIONS.keys()):
        raise ValueError("Unsupported mesh quality options")
    resolved = {name: default for name, (default, _) in _OPTIONS.items()}
    for name, value in (options or {}).items():
        if type(value) is not int or not 1 <= value <= _OPTIONS[name][1]:
            raise ValueError("Invalid mesh quality option " + name)
        resolved[name] = value
    needs_reference = any(_LIMITS[name][2] is None for name in policy)
    if needs_reference and reference is None:
        raise ValueError("Sampled limits require an explicit immutable reference mesh")
    if reference is not None and type(reference) is not dict:
        raise ValueError("reference must be an ordinary PolyMesh dictionary")
    policy = copy.deepcopy(policy)
    request = {"command": "inspect_mesh_quality", "expected_revision": expected_revision,
               "options": resolved}
    if reference is not None:
        request["reference"] = reference
    # Match the transport's request budget before sending anything. Reject NaN
    # and unsupported values rather than rewriting the caller's reference.
    request = _bounded_json(request)
    reference = request.get("reference")
    inspection = copy.deepcopy(client.call(copy.deepcopy(request)))
    if (not isinstance(inspection, dict)
            or type(inspection.get("revision")) is not int
            or inspection["revision"] != expected_revision
            or inspection.get("executor") != "cpu_diagnostic"
            or inspection.get("read_only") is not True
            or inspection.get("published") is not False):
        raise ValueError("Invalid mesh quality inspection envelope")
    report = inspection.get("report")
    if (not isinstance(report, dict) or report.get("options") != resolved
            or not isinstance(report.get("options"), dict)
            or any(type(value) is not int for value in report["options"].values())):
        raise ValueError("Invalid mesh quality report/options")
    triangles = _count(report.get("represented_triangles"), "triangle count", 8192)
    checks = {}
    for name, limit in policy.items():
        _, hi, distribution, field, comparison = _LIMITS[name]
        if distribution is not None:
            if triangles == 0:
                if report.get(distribution) is not None:
                    raise ValueError("Nonempty distribution for empty mesh")
                checks[name] = {"status": "fail", "limit": limit,
                                "observed": None, "reason": "empty_triangle_domain"}
                continue
            values = _distribution(report.get(distribution), distribution, triangles)
            observed = values[field]
            # A triangle's minimum angle cannot exceed 60 degrees. Permit only
            # a few f64 ulps for native atan2/degrees roundoff when validating
            # evidence; the caller's actual threshold comparison stays exact.
            metric_maximum = (60 + 4*math.ulp(60)
                              if distribution == "triangle_minimum_angle_degrees" else hi)
            if metric_maximum is not None and values["max"] > metric_maximum:
                raise ValueError("Out-of-range quality diagnostic " + distribution)
            if distribution == "triangle_edge_ratio" and values["min"] < 1:
                raise ValueError("Out-of-range triangle edge ratio")
        else:
            comparison_report = report.get("reference")
            if not isinstance(comparison_report, dict) or comparison_report.get("scope") != "sampled_not_certified":
                raise ValueError("Missing sampled_not_certified reference report")
            observed = comparison_report.get(field)
            if not _finite(observed) or observed < 0 or (hi is not None and observed > hi):
                raise ValueError("Invalid sampled quality metric " + field)
            metric = "distance" if name == "maximum_sampled_distance" else "normal_deviation_degrees"
            maxima = []
            for direction in ("candidate_to_reference", "reference_to_candidate"):
                part = comparison_report.get(direction)
                if not isinstance(part, dict):
                    raise ValueError("Missing sampled quality direction " + direction)
                samples = _count(part.get("samples"), "samples", resolved["max_samples_per_direction"])
                if not samples:
                    raise ValueError("Empty sampled quality direction")
                values = _distribution(part.get(metric), direction + " " + metric, samples)
                maxima.append(values["max"])
            if observed != max(maxima):
                raise ValueError("Inconsistent combined sampled quality metric")
        passed = observed >= limit if comparison == "minimum" else observed <= limit
        checks[name] = {"status": "pass" if passed else "fail", "limit": limit,
                        "observed": observed}
    return {"status": "pass" if all(c["status"] == "pass" for c in checks.values()) else "fail",
            "scope": "represented_mesh_with_sampled_not_certified_reference" if reference is not None else "represented_mesh",
            "policy": policy, "reference": reference, "options": copy.deepcopy(resolved),
            "expected_revision": expected_revision, "checks": checks, "inspection": inspection}
