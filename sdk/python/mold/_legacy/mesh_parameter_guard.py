"""Numeric validation and original-value guards for ordinary retained parameters."""
from collections.abc import Mapping
from decimal import Decimal, InvalidOperation
import math


def parameter_value(value):
    """Keep authored numbers; reject values that cannot cross native f64 exactly as integers."""
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ValueError("Parameter values must be finite numbers")
    try:
        represented = float(value)
    except OverflowError:
        raise ValueError("Parameter values must be finite numbers") from None
    if not math.isfinite(represented):
        raise ValueError("Parameter values must be finite numbers")
    if isinstance(value, int) and represented != value:
        raise ValueError("Integer parameter values must be exactly representable as f64")
    return value


def parse_parameter_value(text):
    """Parse CLI numbers without silently rounding an integer-valued literal."""
    value = float(text)
    parameter_value(value)
    try:
        authored = Decimal(text)
    except InvalidOperation:
        raise ValueError("Parameter values must be finite numbers") from None
    if value == 0 and authored != 0:
        raise ValueError("Nonzero parameter literal underflows f64")
    if authored == authored.to_integral_value() and authored != Decimal.from_float(value):
        raise ValueError("Integer parameter values must be exactly representable as f64")
    return value


def check_parameter_expectations(program, expected_parameters):
    """Check old values on one loaded source, including unchanged parameters and signed zero.

    This is a source precondition, independent of optional publication verification.
    The returned values are the actual matched retained values, suitable for evidence.
    """
    if expected_parameters is None:
        return None
    if not isinstance(expected_parameters, Mapping):
        raise ValueError("expected_parameters must map retained names to expected values")
    if not isinstance(program, dict) or not isinstance(program.get("parameters"), dict):
        raise ValueError("Source has no retained parameter definitions")
    matched = {}
    for name, expected in expected_parameters.items():
        if not isinstance(name, str) or name not in program["parameters"]:
            raise ValueError("Unknown expected retained parameter: " + str(name))
        parameter_value(expected)
        actual = program["parameters"][name]["value"]
        if (actual != expected or (actual == 0 and
                math.copysign(1, actual) != math.copysign(1, expected))):
            raise ValueError(f"Retained parameter expectation failed: {name}: expected {expected!r}, actual {actual!r}")
        matched[name] = actual
    return matched


def parse_assignments(assignments, option="--set"):
    result = {}
    for assignment in assignments:
        if len(assignment) == 1:
            name, separator, value = assignment[0].partition("=")
            if not separator:
                raise ValueError(f"Use {option} NAME=VALUE or {option} NAME VALUE")
        elif len(assignment) == 2:
            name, value = assignment
        else:
            raise ValueError(f"Use one NAME=VALUE or NAME VALUE pair per {option}")
        if not name or "=" in name or name in result:
            raise ValueError(f"Each {option} requires a distinct nonempty parameter name")
        result[name] = parse_parameter_value(value)
    return result


def add_dimension_arguments(parser, *, edit=False):
    parser.add_argument("--dimension-policy", help="One independent physical target for native and OBJ checks")
    parser.add_argument("--retain-target", action="store_true",
                        help="Save --dimension-policy with the native checkpoint (requires new native command)")
    if edit:
        parser.add_argument("--use-saved-target", action="store_true",
                            help="Require and reuse the current native checkpoint's independent dimension target")
    parser.add_argument("--target", action="append", nargs="+", metavar="NAME=VALUE",
                        help="Set an independent dimension in that target; repeat for multiple dimensions")
