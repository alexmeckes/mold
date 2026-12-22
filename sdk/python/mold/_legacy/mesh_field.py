"""Author editable native sampled surfaces with short, bounded math expressions.

Python parses the expression syntax. The kernel evaluates the stored program
on build, parameter change and replay. See fields.md for the public interface.
"""
import argparse
import ast
import json
import keyword
import math
from pathlib import Path

from .mesh_kernel import Client
from .mesh_program import Parameter, Program, ProgramDocument
from .mesh_output import output_stage, publish_pair, save_full_history, verify_reopen

_BINARY = {ast.Add: "add", ast.Sub: "sub", ast.Mult: "mul", ast.Div: "div"}
_FUNCTIONS = {"sin", "cos", "exp"}
_RESERVED = _FUNCTIONS | {"u", "v", "pi"}


def _scalar(value):
    return {"op": "scalar", "value": value}


def _position(expressions, parameters):
    remaining = 256

    def parse(node, depth):
        nonlocal remaining
        if remaining == 0 or depth > 32:
            raise ValueError("Surface expressions exceed 256 total nodes or depth 32")
        remaining -= 1
        if isinstance(node, ast.Constant) and type(node.value) in (int, float):
            try:
                value = float(node.value)
            except OverflowError:
                value = math.inf
            if not math.isfinite(value) or (type(node.value) is int and value != node.value):
                raise ValueError("Surface literal must be exactly expressible as a finite f64")
            return _scalar(value)
        if isinstance(node, ast.Name):
            if node.id in ("u", "v"):
                return {"op": node.id}
            if node.id == "pi":
                return _scalar(math.pi)
            if node.id in parameters:
                return _scalar(parameters[node.id])
            raise ValueError(f"Undeclared surface name: {node.id}")
        if isinstance(node, ast.UnaryOp) and isinstance(node.op, ast.USub):
            # Rust supports binary subtraction. The introduced zero also counts.
            return {"op": "sub", "left": parse(ast.Constant(0), depth + 1),
                    "right": parse(node.operand, depth + 1)}
        if isinstance(node, ast.BinOp):
            op = _BINARY.get(type(node.op))
            right = node.right
            if (isinstance(node.op, ast.Pow) and isinstance(right, ast.Constant)
                    and type(right.value) is int and right.value == 2):
                op, right = "mul", node.left
            if op:
                return {"op": op, "left": parse(node.left, depth + 1),
                        "right": parse(right, depth + 1)}
        if (isinstance(node, ast.Call) and isinstance(node.func, ast.Name)
                and node.func.id in _FUNCTIONS and len(node.args) == 1 and not node.keywords):
            return {"op": node.func.id, "arg": parse(node.args[0], depth + 1)}
        raise ValueError("Use u, v, named parameters, pi, + - * /, **2, sin, cos or exp")

    position = []
    for text in expressions:
        if not isinstance(text, str) or not 1 <= len(text) <= 2048:
            raise ValueError("Each coordinate expression must contain 1..2048 characters")
        try:
            root = ast.parse(text.strip(), mode="eval").body
        except (SyntaxError, ValueError, RecursionError) as error:
            raise ValueError("Invalid coordinate expression") from error
        position.append(parse(root, 1))
    return position


def surface_program(x, y, z, *, u_segments, v_segments, u_range=(0, 1), v_range=(0, 1),
                    wrap_u=False, wrap_v=False, flip=False, parameters=(),
                    coordinate_bound=1e6, max_rounding_error=1e-5, material=0):
    """Build a native Program; named Parameter declarations remain editable."""
    controls = {}
    for p in parameters:
        if (not isinstance(p, Parameter) or not isinstance(p.name, str)
                or not p.name.isascii() or not p.name.isidentifier()
                or keyword.iskeyword(p.name) or p.name in _RESERVED or p.name in controls):
            raise ValueError("Use unique Python identifiers for surface parameter names")
        controls[p.name] = p
    if any(type(flag) is not bool for flag in (wrap_u, wrap_v, flip)):
        raise ValueError("wrap_u, wrap_v and flip must be bools")
    params = {"u": {"range": list(u_range), "segments": u_segments, "periodic": wrap_u},
              "v": {"range": list(v_range), "segments": v_segments, "periodic": wrap_v},
              "position": _position((x, y, z), controls),
              "orientation": "v_cross_u" if flip else "u_cross_v",
              "coordinate_bound": coordinate_bound, "max_rounding_error": max_rounding_error,
              "material": material}
    return Program(parameters=controls.values()).add("surface", "sampled_surface", params=params)


def _arguments():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)
    build = modes.add_parser("build", help="create a new editable sampled surface")
    revise = modes.add_parser("revise", help="edit named parameters of a saved native program")
    for sub in (build, revise):
        sub.add_argument("--binary", required=True, type=Path)
        sub.add_argument("--reference", action="store_true", help="use explicit CPU reference")
        sub.add_argument("--out", required=True, type=Path, help="output directory; existing deliverables are protected")
        sub.add_argument("--checks", type=Path, help="physical measurements JSON file")
        sub.add_argument("--verify-reopen", action="store_true", help="reopen native file in a fresh process and compare exported OBJ")
        sub.add_argument("--sample-error", type=float, metavar="METRES",
                         help="reject if a sampled corresponding surface distance exceeds this value")
    build.add_argument("--xyz", required=True, nargs=3, metavar=("X", "Y", "Z"))
    build.add_argument("--segments", required=True, type=int, nargs=2, metavar=("U", "V"))
    build.add_argument("--u-range", nargs=2, type=float, default=(0, 1))
    build.add_argument("--v-range", nargs=2, type=float, default=(0, 1))
    build.add_argument("--wrap-u", action="store_true")
    build.add_argument("--wrap-v", action="store_true")
    build.add_argument("--flip", action="store_true")
    build.add_argument("--param", action="append", nargs=4, default=[],
                       metavar=("NAME", "VALUE", "MIN", "MAX"))
    build.add_argument("--coordinate-bound", type=float, default=1e6)
    build.add_argument("--max-rounding-error", type=float, default=1e-5)
    revise.add_argument("--source", required=True, type=Path)
    revise.add_argument("--set", action="append", required=True, nargs=2, metavar=("NAME", "VALUE"))
    return parser.parse_args()


def _deliver(args, output):
    # Keep failed calls from presenting an unexportable model as a delivery.
    with output_stage(output) as (directory, stage), Client(args.binary.resolve(), reference=args.reference) as client:
        document = ProgramDocument(client)
        if args.mode == "build":
            parameters = [Parameter(name, float(v), float(lo), float(hi))
                          for name, v, lo, hi in args.param]
            program = surface_program(*args.xyz, u_segments=args.segments[0], v_segments=args.segments[1],
                                      u_range=args.u_range, v_range=args.v_range,
                                      wrap_u=args.wrap_u, wrap_v=args.wrap_v, flip=args.flip,
                                      parameters=parameters, coordinate_bound=args.coordinate_bound,
                                      max_rounding_error=args.max_rounding_error)
            document.build(program)
            names = ("native.mesh.json", "model.obj")
        else:
            values = {name: float(v) for name, v in args.set}
            if len(values) != len(args.set):
                raise ValueError("A parameter may be set only once per edit")
            document.load(args.source.resolve())
            document.set_parameters(**values)
            names = ("revised-native.mesh.json", "revised.obj")
        snapshot = document.inspect()
        measured = None
        if args.checks is not None:
            from .mesh_measure import read_checks, measure
            measured = measure(client, read_checks(args.checks), snapshot=snapshot)
        field_check = None
        if args.sample_error is not None:
            from .mesh_field_check import check_field
            field_check = check_field(snapshot, max_error=args.sample_error)
        native, obj = [Path(stage) / name for name in names]
        saved = save_full_history(document, native)
        document.export_obj(obj)
        mesh = snapshot["mesh"]
        summary = {k: mesh[k] for k in ("triangles", "components", "euler_characteristic", "bounds",
                                         "surface_area", "signed_volume")}
        summary.update(checkpoint_encoding=saved.get("encoding", "pretty_json"), boundary_loops=len(mesh["boundary_loops"]), revision=snapshot["revision"],
                       native=str(output / names[0]), obj=str(output / names[1]))
        if measured is not None:
            summary["checks"] = measured
        if field_check is not None:
            summary["field_check"] = field_check
        if args.verify_reopen:
            summary["reopen"] = verify_reopen(client, native, obj, saved=saved)
        report = json.dumps(summary, allow_nan=False)
        publish_pair(directory, native, obj)
        return report


def _main():
    args = _arguments()
    output = args.out.resolve()
    print(_deliver(args, output))


if __name__ == "__main__":
    try:
        _main()
    except (OSError, ValueError, RuntimeError) as error:
        raise SystemExit(str(error))
