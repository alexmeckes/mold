"""Small authored expectation gates on actual ordinary native mesh inspection."""
import argparse
import json
import math
from pathlib import Path
import sys

from .mesh_kernel import Client, KernelError
from .mesh_parameter_guard import parse_parameter_value, parse_assignments


class MeasurementError(ValueError):
    """A failed authored gate, retaining unrounded actual/expected diagnostics.

    error is excess beyond the nearest interval bound, or the largest absolute
    coordinate difference for a bounds check. Existing comparisons are unchanged.
    """
    def __init__(self, message, *, check, actual, expected, error=None):
        self.diagnostic = {"code": "measurement_failed", "check": check,
                           "actual": actual, "expected": expected}
        if error is not None:
            self.diagnostic["error"] = error
        detail = json.dumps({key: value for key, value in self.diagnostic.items()
                             if key not in ("code", "check")}, separators=(",", ":"))
        super().__init__(f"Measurement: {message} ({check}: {detail})")


def _require(condition, message):
    if not condition:
        raise ValueError("Measurement: " + message)


def _number(value):
    _require(type(value) in (int, float), "expected finite lossless f64 number")
    try:
        result = float(value)
    except OverflowError:
        result = math.inf
    _require(math.isfinite(result) and result == value, "expected finite lossless f64 number")
    return result


def _convert(value, scale, *, to_native=False):
    original = _number(value)
    result = _number(original / scale if to_native else original * scale)
    _require(original == 0 or result != 0, "physical unit conversion underflow")
    return result


def _object(value, required, optional=()):
    _require(type(value) is dict and set(required) <= set(value) <= set(required) | set(optional),
             "unknown or missing keys")


def _vector(value):
    _require(type(value) is list and len(value) == 3, "expected three coordinates")
    return [_number(x) for x in value]


def _range(value, *, nonnegative=False):
    _object(value, ("min", "max"))
    lo, hi = _number(value["min"]), _number(value["max"])
    _require(lo <= hi and (not nonnegative or lo >= 0), "invalid finite interval")
    return lo, hi


def _specification(spec):
    _object(spec, (), ("components", "euler_characteristic", "boundary_loop_count",
                      "max_triangles", "volume", "bounds", "samples"))
    _require(bool(spec), "at least one expectation required")
    for key in ("components", "euler_characteristic", "boundary_loop_count", "max_triangles"):
        if key in spec:
            value = spec[key]
            _require(type(value) is int and -(2**63) <= value <= 2**63-1
                     and (key == "euler_characteristic" or value >= 0), "invalid " + key)
    if "volume" in spec:
        volume = spec["volume"]
        if type(volume) is dict and set(volume) == {"outward"}:
            _require(volume["outward"] is True, "outward must be true")
        else:
            _range(volume)
    if "bounds" in spec:
        bounds = spec["bounds"]
        _object(bounds, ("min", "max", "tolerance"))
        low, high = _vector(bounds["min"]), _vector(bounds["max"])
        _require(all(a <= b for a, b in zip(low, high)), "invalid bounds")
        _require(_number(bounds["tolerance"]) >= 0, "negative bounds tolerance")
    samples = spec.get("samples", {})
    _require(type(samples) is dict and len(samples) <= 32, "at most 32 named samples")
    for name, sample in samples.items():
        _require(type(name) is str and 1 <= len(name) <= 128, "invalid sample name")
        _require(type(sample) is dict, "invalid sample")
        if sample.get("kind") == "ray":
            _object(sample, ("kind", "origin", "direction", "hit"), ("distance",))
            _vector(sample["origin"])
            direction = _vector(sample["direction"])
            _require(math.isfinite(math.hypot(*direction)) and math.hypot(*direction) > 0,
                     "ray direction must be finite and nonzero")
            _require(type(sample["hit"]) is bool, "hit must be boolean")
            _require(sample["hit"] or "distance" not in sample, "miss cannot expect a distance")
        else:
            _object(sample, ("kind", "point", "distance"))
            _require(sample["kind"] == "nearest", "unknown sample kind")
            _vector(sample["point"])
        if "distance" in sample:
            _range(sample["distance"], nonnegative=True)
    return samples


def _identity(response):
    _require(type(response) is dict and type(response.get("document_id")) is str
             and bool(response["document_id"]) and type(response.get("revision")) is int
             and 0 <= response["revision"] <= 2**64-1, "missing native document/revision identity")
    return response["document_id"], response["revision"]


def measure(client, specification, *, snapshot=None, metres_per_model_unit=1.0):
    """Return compact JSON evidence, or raise ValueError on an invalid/failed gate.

    Points and distances are metres. Directions are unitless. The native gate
    evaluates inspection, ray, and nearest evidence on one revision. An optional
    ordinary snapshot pins identity; its mesh fields are ignored.
    """
    samples = _specification(specification)
    scale = _number(metres_per_model_unit)
    _require(scale > 0, "metres_per_model_unit must be positive")
    identity = _identity(client.inspect() if snapshot is None else snapshot)
    try:
        result = client.call({
            "command": "measure_geometry", "expected_document_id": identity[0],
            "expected_revision": identity[1], "specification": specification,
            "metres_per_model_unit": scale, "sample_order": list(samples),
        })
    except KernelError as error:
        diagnostic = error.response.get("diagnostic")
        if isinstance(diagnostic, dict) and diagnostic.get("code") == "measurement_failed":
            check = diagnostic["check"]
            message = str(error).removeprefix("Measurement: ").rsplit(f" ({check}: ", 1)[0]
            excess = diagnostic.get("error")
            if "error" in diagnostic and excess is None:
                # JSON transports an overflowed diagnostic excess as null.
                excess = math.inf
            raise MeasurementError(message, check=check, actual=diagnostic["actual"],
                                   expected=diagnostic["expected"], error=excess) from None
        if str(error).startswith("Measurement: "):
            raise ValueError(str(error)) from None
        raise
    _require(_identity(result) == identity, "document/revision changed during measurement")
    return result


def _pairs(pairs):
    result = {}
    for key, value in pairs:
        _require(key not in result, "duplicate JSON key " + key)
        result[key] = value
    return result


def read_check_spec(path, *, strict_numbers=False):
    """Read a bounded JSON check file, rejecting duplicate fields."""
    with Path(path).open("rb") as stream:
        data = stream.read(65537)
    _require(len(data) <= 65536, "checks JSON exceeds 64 KiB")
    if strict_numbers:
        return json.loads(data, object_pairs_hook=_pairs, parse_float=parse_parameter_value,
                          parse_constant=parse_parameter_value)
    return json.loads(data, object_pairs_hook=_pairs)


def read_dimension_policy(path, *, checks=None, export_checks=None, targets=None):
    """Compile a single physical target without overriding another requested gate."""
    from .mesh_dimension_policy import dimension_policy_from_spec
    if path is None:
        raise ValueError("--target requires --dimension-policy")
    if checks is not None or export_checks is not None:
        raise ValueError("--dimension-policy supplies both --checks and --export-checks; choose one form")
    return dimension_policy_from_spec(read_check_spec(path, strict_numbers=True),
                                      target_values=parse_assignments(targets, "--target") if targets else None)


def dimension_cli_options(args):
    """Route explicit retention/reuse while preserving legacy check-only CLI behavior."""
    reuse = getattr(args, 'use_saved_target', False)
    if reuse and (args.dimension_policy is not None or args.retain_target):
        raise ValueError('--use-saved-target cannot be mixed with --dimension-policy or --retain-target')
    if args.retain_target and args.dimension_policy is None:
        raise ValueError('--retain-target requires --dimension-policy')
    if reuse or args.retain_target:
        if args.checks is not None or args.export_checks is not None:
            raise ValueError('Dimension target supplies both checks; cannot mix with --checks or --export-checks')
        result = {'target_values': parse_assignments(args.target, '--target') if args.target else None}
        if reuse:
            result['use_saved_target'] = True
        else:
            result['dimension_policy'] = read_check_spec(args.dimension_policy, strict_numbers=True)
        return result
    if args.dimension_policy is not None or args.target:
        return read_dimension_policy(args.dimension_policy, checks=args.checks,
                                     export_checks=args.export_checks, targets=args.target)
    return {'checks': read_checks(args.checks) if args.checks else None,
            'export_checks': read_check_spec(args.export_checks) if args.export_checks else None}


def read_checks(path):
    spec = read_check_spec(path)
    _specification(spec)
    return spec


def _main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True)
    parser.add_argument("--reference", action="store_true", help="Explicit CPU reference; default GPU")
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--checks", type=Path, required=True)
    parser.add_argument("--metres-per-model-unit", type=float, default=1.0)
    options = parser.parse_args()
    try:
        spec = read_checks(options.checks)
        with Client(options.binary, reference=options.reference) as client:
            client.call({"command": "load", "path": str(options.source.absolute()),
                         "expected_revision": client.inspect()["revision"]})
            result = measure(client, spec, metres_per_model_unit=options.metres_per_model_unit)
        print(json.dumps(result, allow_nan=False, separators=(",", ":")))
        return 0
    except Exception as error:
        failure = {"ok": False, "error": str(error)}
        if isinstance(error, MeasurementError):
            failure["diagnostic"] = error.diagnostic
        print(json.dumps(failure), file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(_main())
