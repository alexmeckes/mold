"""Build sketch solids from JSON, or inspect and revise any ordinary native program."""
import argparse
import json
import math
import os
from pathlib import Path
import shutil
import sys

from .mesh_kernel import Client
from .mesh_source_edit import ProgramSourceDocument
from . import mesh_author
from .mesh_assembly_author import revise_assembly
from .mesh_layout import Assembly
from .mesh_parameter_guard import parse_assignments as _updates, add_dimension_arguments, parse_parameter_value
from .mesh_measure import read_check_spec, dimension_cli_options
from .mesh_surface_cli import add_surface_command, edit_surface, help_surface
from .mesh_dimension_policy import read_saved_dimension_target
from .mesh_solid import (Circle, Parameter, Plane, Polygon, Rectangle, RegularPolygon,
                        RoundedRectangle, Section, Sketch, Slot, SolidDocument, SolidProgram,
                        Superellipse)


def _object(value, label, allowed, required=()):
    if not isinstance(value, dict):
        raise ValueError(label + " must be an object")
    unknown = value.keys() - set(allowed)
    missing = set(required) - value.keys()
    if unknown or missing:
        raise ValueError(f"{label}: unknown fields {sorted(unknown)}, missing fields {sorted(missing)}")
    return value


def _plane(value):
    value = _object(value, "plane", ("kind", "origin", "axis_u", "axis_v"))
    kind = value.get("kind", "xy")
    origin = value.get("origin", (0, 0, 0))
    if kind in ("xy", "xz", "yz"):
        if "axis_u" in value or "axis_v" in value:
            raise ValueError("Explicit plane axes require kind 'frame'")
        return getattr(Plane, kind)(origin)
    if kind == "frame" and "axis_u" in value and "axis_v" in value:
        return Plane(origin, value["axis_u"], value["axis_v"])
    raise ValueError("plane kind must be xy, xz, yz or frame with axis_u and axis_v")


def _shape(value):
    if isinstance(value, list):
        return Polygon(value)
    if not isinstance(value, dict):
        raise ValueError("A shape requires a kind object or polygon point array")
    constructors = {"polygon": Polygon, "rectangle": Rectangle, "circle": Circle,
                    "rounded_rectangle": RoundedRectangle, "slot": Slot,
                    "regular_polygon": RegularPolygon, "superellipse": Superellipse}
    if value.get("kind") not in constructors:
        raise ValueError("Unknown shape kind; use polygon, rectangle, circle, rounded_rectangle, slot, regular_polygon or superellipse")
    return constructors[value["kind"]](**{key: item for key, item in value.items() if key != "kind"})


def program_from_spec(spec):
    """Translate generic JSON to the existing native-backed SolidProgram only."""
    _object(spec, "spec", ("parameters", "sketches", "solid"), ("sketches", "solid"))
    parameters = spec.get("parameters", {})
    if not isinstance(parameters, dict):
        raise ValueError("parameters must map names to native value/min/max declarations")
    declarations = []
    for name, value in parameters.items():
        _object(value, "parameter " + name, ("value", "min", "max"), ("value", "min", "max"))
        declarations.append(Parameter(name, **value))
    program = SolidProgram(parameters=declarations)
    if not isinstance(spec["sketches"], dict) or not spec["sketches"]:
        raise ValueError("sketches must be a nonempty object of named sketches")
    for name, value in spec["sketches"].items():
        _object(value, "sketch " + name, ("outer", "holes"), ("outer",))
        holes = value.get("holes", {})
        if not isinstance(holes, dict):
            raise ValueError("holes must map native hole names to shapes")
        program.sketch(name, Sketch(_shape(value["outer"]), {key: _shape(shape) for key, shape in holes.items()}))
    solid = _object(spec["solid"], "solid", ("kind", "name", "profile", "height", "plane",
                                                "angle_degrees", "segments", "sections", "material"), ("kind",))
    name = solid.get("name", "body")
    kind = solid["kind"]
    if kind == "extrude":
        _object(solid, "extrude", ("kind", "name", "profile", "height", "plane"), ("profile", "height"))
        program.extrude(name, solid["profile"], solid["height"], plane=_plane(solid.get("plane", {})))
    elif kind == "revolve":
        _object(solid, "revolve", ("kind", "name", "profile", "angle_degrees", "segments"), ("profile",))
        program.revolve(name, solid["profile"], angle_degrees=solid.get("angle_degrees", 360),
                        segments=solid.get("segments", 32))
    elif kind == "loft":
        _object(solid, "loft", ("kind", "name", "sections", "material"), ("sections",))
        sections = solid["sections"]
        if not isinstance(sections, list):
            raise ValueError("sections must be an ordered array")
        native = []
        for section in sections:
            _object(section, "section", ("profile", "plane", "seam_offsets"), ("profile",))
            native.append(Section(section["profile"], _plane(section.get("plane", {})),
                                  section.get("seam_offsets", ())))
        program.loft(name, native, material=solid.get("material", 0))
    else:
        raise ValueError("solid kind must be extrude, revolve or loft")
    return program


def _pairs(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("Duplicate JSON field: " + key)
        result[key] = value
    return result


def _read_spec(path):
    def invalid(value):
        raise ValueError("Non-finite JSON number: " + value)
    if path == "-":
        return json.load(sys.stdin, object_pairs_hook=_pairs, parse_constant=invalid)
    with Path(path).open(encoding="utf-8") as stream:
        return json.load(stream, object_pairs_hook=_pairs, parse_constant=invalid)


def _box_face_changes(args):
    def invalid(value):
        raise ValueError("Non-finite JSON number: " + value)
    options = dict(object_pairs_hook=_pairs, parse_constant=invalid,
                   parse_float=parse_parameter_value)
    if args.changes is not None:
        return json.loads(args.changes, **options)
    if args.changes_file == "-":
        return json.load(sys.stdin, **options)
    with Path(args.changes_file).open(encoding="utf-8") as stream:
        return json.load(stream, **options)


def _indexed_region_selection(args):
    if not args.step or not args.step.strip():
        raise ValueError("--step must be nonempty")
    if args.group is not None and not args.group.strip():
        raise ValueError("--group must be nonempty")
    if not 1 <= args.count <= 16384:
        raise ValueError("--count must be in 1..16384")
    where = {}
    for condition in args.where or ():
        axis, separator, value = condition.partition("=")
        if not separator or axis not in ("x", "y", "z") or axis in where:
            raise ValueError("Each --where requires a distinct x=VALUE, y=VALUE or z=VALUE")
        where[axis] = parse_parameter_value(value)
    if args.group is None and not where:
        raise ValueError("Supply --group or at least one --where condition")
    tolerance = parse_parameter_value(args.tolerance)
    if tolerance < 0:
        raise ValueError("--tolerance must be nonnegative")
    return dict(step=args.step, group=args.group, where=where or None,
                count=args.count, tolerance=tolerance)


def _indexed_region_options(args):
    return dict(**_indexed_region_selection(args), axis=args.axis,
                delta=parse_parameter_value(args.delta) if args.delta is not None else None,
                to=parse_parameter_value(args.to) if args.to is not None else None)


def _indexed_transform_matrix(args):
    def invalid(value):
        raise ValueError("Non-finite JSON number: " + value)
    options = dict(object_pairs_hook=_pairs, parse_constant=invalid,
                   parse_float=parse_parameter_value, parse_int=parse_parameter_value)
    if args.matrix is not None:
        matrix = json.loads(args.matrix, **options)
    elif args.matrix_file == "-":
        matrix = json.load(sys.stdin, **options)
    else:
        with Path(args.matrix_file).open(encoding="utf-8") as stream:
            matrix = json.load(stream, **options)
    if (not isinstance(matrix, list) or len(matrix) != 3 or
            any(not isinstance(row, list) or len(row) != 4 for row in matrix) or
            any(type(value) is not float for row in matrix for value in row)):
        raise ValueError("--matrix requires three rows of four finite f64 numbers")
    return matrix


def _default_binary():
    configured = (
        os.environ.get("MOLD_BINARY")
        or os.environ.get("MESH_GEOMETRY_BINARY")
        or os.environ.get("MESH_CLI")
        or os.environ.get("MESH_TEST_BINARY")
    )
    if configured:
        candidate = Path(shutil.which(configured) or configured)
        if os.name == "nt" and not candidate.is_file() and not candidate.suffix:
            exe = candidate.with_suffix(".exe")
            if exe.is_file():
                candidate = exe
        return str(candidate.resolve())
    names = (
        ("mold.exe", "mold", "mesh-cli.exe", "mesh-cli")
        if os.name == "nt"
        else ("mold", "mesh-cli")
    )
    here = Path(__file__).resolve()
    search_dirs = []
    if len(here.parents) >= 5:
        search_dirs.append(here.parents[4] / "target" / "release")
    if len(here.parents) >= 3:
        search_dirs.append(here.parents[2] / "target" / "release")
        search_dirs.append(here.parents[2])
    search_dirs.extend((here.parent, here.parent.parent))
    for directory in search_dirs:
        for name in names:
            path = directory / name
            if path.is_file():
                return str(path)
    for name in names:
        located = shutil.which(name)
        if located:
            return str(Path(located).resolve())
    exe_name = "mold.exe" if os.name == "nt" else "mold"
    if len(here.parents) >= 5:
        return str(here.parents[4] / "target" / "release" / exe_name)
    if len(here.parents) >= 3:
        return str(here.parents[2] / "target" / "release" / exe_name)
    return exe_name


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--binary", default=_default_binary())
    common.add_argument("--reference", action="store_true", help="Explicit CPU reference; default is GPU")
    commands = parser.add_subparsers(dest="command", required=True)
    add_surface_command(commands, common)
    describe = commands.add_parser("describe-drawing", help="Discover drawing kinds, fields, examples and edit paths; no engine required")
    describe.add_argument("kind", nargs="?", metavar="KIND")
    intervals = commands.add_parser("check-intervals", help="Measure solid material intervals through a triangular OBJ in metres")
    intervals.add_argument("--obj", type=Path, required=True)
    intervals.add_argument("--spec", type=Path, required=True, help="JSON object with named probes and endpoint tolerance")
    intersections = commands.add_parser("check-intersections", help="Check bounded exported OBJ triangle contacts; no engine calls")
    intersections.add_argument("--obj", type=Path, required=True)
    receipt_check = commands.add_parser("check-receipt", help="Match native/OBJ sibling hashes against a supplied verified receipt; no engine calls")
    receipt_check.add_argument("--receipt", type=Path, required=True)
    compare = commands.add_parser("compare-revisions", parents=[common],
                                  help="Reopen two ordinary native programs and report retained source and target changes")
    compare.add_argument("--before", type=Path, required=True)
    compare.add_argument("--after", type=Path, required=True)
    compare.add_argument("--max-changes", type=int, default=32,
                         help="Maximum field changes shown per comparison section (default: 32)")
    build = commands.add_parser("build", parents=[common], help="Build one solid from a JSON spec")
    build.add_argument("--spec", default="-", help="JSON file, or - for stdin (default)")
    draw = commands.add_parser("draw", parents=[common], help="Build, check and retain one dimensioned drawing",
                               description="Build a drawing. Discover kinds and JSON examples with python3 -m mesh describe-drawing [KIND].")
    draw.add_argument("--spec", type=Path, required=True, help="Flat drawing with no dimensions, or drawing and explicit parameter_bounds objects")
    draw.add_argument("--out", type=Path, default=Path("."))
    batch = commands.add_parser("edit-dimensions", parents=[common],
                                help="Apply several guarded drawing dimensions in one native revision")
    batch.add_argument("--source", type=Path, required=True)
    batch.add_argument("--change", action="append", nargs=3, required=True,
                       metavar=("NAME", "EXPECTED", "NEW"))
    batch.add_argument("--out", type=Path, default=Path("."))
    dimension = commands.add_parser("edit-dimension", parents=[common],
                                    help="Guard and revise one named dimension of a saved drawing")
    dimension.add_argument("--source", type=Path, required=True)
    dimension.add_argument("--name", required=True, help="Name shared by the native parameter and drawing")
    dimension.add_argument("--expect", type=parse_parameter_value, required=True)
    dimension.add_argument("--to", type=parse_parameter_value, required=True)
    dimension.add_argument("--out", type=Path, default=Path("."))
    box_face = commands.add_parser("edit-box-face", parents=[common],
                                   help="Move one unshared literal plane of a retained box union")
    box_face.add_argument("--source", type=Path, required=True)
    box_face.add_argument("--box", type=int, required=True, help="Zero-based box index in the saved drawing")
    box_face.add_argument("--face", choices=("min-x", "max-x", "min-y", "max-y", "min-z", "max-z"), required=True)
    box_face.add_argument("--expect", type=parse_parameter_value, required=True)
    box_face.add_argument("--to", type=parse_parameter_value, required=True)
    box_face.add_argument("--out", type=Path, default=Path("."))
    box_faces = commands.add_parser("edit-box-faces", parents=[common],
                                    help="Atomically edit count-checked literal planes in a box union or difference")
    box_faces.add_argument("--source", type=Path, required=True)
    changes = box_faces.add_mutually_exclusive_group(required=True)
    changes.add_argument("--changes", help="JSON array of operand/axis/side/old/value/count changes")
    changes.add_argument("--changes-file", help="Read the JSON changes array from FILE, or - for stdin")
    box_faces.add_argument("--out", type=Path, default=Path("."))
    section_dimension = commands.add_parser("edit-section-dimension", parents=[common],
                                           help="Guard and edit a literal coordinate at a saved rectangular section")
    section_dimension.add_argument("--source", type=Path, required=True)
    section_dimension.add_argument("--station", type=parse_parameter_value, required=True, help="Exact original world-axis coordinate")
    section_dimension.add_argument("--field", choices=("station", "min-u", "min-v", "max-u", "max-v"), required=True)
    section_dimension.add_argument("--expect", type=parse_parameter_value, required=True)
    section_dimension.add_argument("--to", type=parse_parameter_value, required=True)
    section_dimension.add_argument("--out", type=Path, default=Path("."))
    profile_corner = commands.add_parser("edit-profile-corner", parents=[common],
                                         help="Move a corner on both caps of a saved plane_capped_profile")
    profile_corner.add_argument("--source", type=Path, required=True)
    profile_corner.add_argument("--loop", required=True, help="outer or the exact hole name")
    profile_corner.add_argument("--index", type=int, required=True)
    profile_corner.add_argument("--local-offset", action="store_true",
                                help="Move this corner's affine offset while preserving its shared parameter and scale")
    profile_corner.add_argument("--expect", nargs=2, type=parse_parameter_value, required=True, metavar=("X", "Y"))
    profile_corner.add_argument("--to", nargs=2, type=parse_parameter_value, required=True, metavar=("X", "Y"))
    profile_corner.add_argument("--out", type=Path, default=Path("."))
    edit_corner = commands.add_parser("edit-prism-corner", parents=[common],
                                       help="Guard and edit one retained literal polygon-prism corner")
    edit_corner.add_argument("--source", type=Path, required=True)
    edit_corner.add_argument("--index", type=int, required=True, help="Zero-based authored outline index")
    edit_corner.add_argument("--expect", nargs=2, required=True, metavar=("U", "V"))
    edit_corner.add_argument("--to", nargs=2, required=True, metavar=("U", "V"))
    edit_corner.add_argument("--out", type=Path, default=Path("."))
    convex = commands.add_parser("build-convex", parents=[common],
                                 help="Build and check a convex solid from its authored extreme points")
    convex.add_argument("--points", type=Path, required=True, help="JSON array of 4..64 extreme XYZ points")
    convex.add_argument("--tolerance", type=parse_parameter_value, required=True)
    convex.add_argument("--max-triangles", type=int, required=True)
    convex.add_argument("--coordinate-bound", type=parse_parameter_value, default=1e6)
    convex.add_argument("--max-rounding-error", type=parse_parameter_value, default=1e-5)
    convex.add_argument("--out", type=Path, default=Path("."))
    knot = commands.add_parser("edit-height-knot", parents=[common],
                               help="Edit one literal contribution on a retained separable XY height grid")
    knot.add_argument("--source", type=Path, required=True)
    knot.add_argument("--axis", choices=("x", "y"), required=True)
    for option in ("--station", "--expect", "--to"):
        knot.add_argument(option, type=parse_parameter_value, required=True)
    knot.add_argument("--out", type=Path, default=Path("."))
    move_region = commands.add_parser("move-indexed-region", parents=[common],
                                      help="Move a count-checked retained indexed cage region")
    move_region.add_argument("--source", type=Path, required=True)
    move_region.add_argument("--step", required=True, help="Retained indexed_surface step name")
    move_region.add_argument("--group", help="Authored vertex group name")
    move_region.add_argument("--where", action="append", metavar="AXIS=VALUE",
                             help="Exact original coordinate condition; repeat for distinct axes")
    move_region.add_argument("--count", type=int, required=True, help="Expected selected vertex count")
    move_region.add_argument("--axis", choices=("x", "y", "z"), required=True)
    motion = move_region.add_mutually_exclusive_group(required=True)
    motion.add_argument("--delta", help="Add to each selected original coordinate")
    motion.add_argument("--to", help="Set each selected coordinate")
    move_region.add_argument("--tolerance", required=True, help="Positive physical check tolerance in metres")
    move_region.add_argument("--require-convex", action="store_true",
                             help="Certify exact maximal convex facets before and after the move")
    move_region.add_argument("--out", type=Path, default=Path("."))
    transform = commands.add_parser("transform-indexed-region", parents=[common],
                                    help="Transform a counted original indexed cage region with a 3x4 affine matrix")
    transform.add_argument("--source", type=Path, required=True)
    transform.add_argument("--step", required=True, help="Retained indexed_surface step name")
    transform.add_argument("--group", help="Authored vertex group name")
    transform.add_argument("--where", action="append", metavar="AXIS=VALUE",
                           help="Exact original coordinate condition; repeat for distinct axes")
    transform.add_argument("--count", type=int, required=True, help="Expected selected vertex count")
    matrix = transform.add_mutually_exclusive_group(required=True)
    matrix.add_argument("--matrix", help="JSON 3x4 matrix: destination XYZ rows applied to original [x,y,z,1]")
    matrix.add_argument("--matrix-file", metavar="FILE", help="Read the matrix JSON from FILE, or - for stdin")
    transform.add_argument("--tolerance", required=True, help="Physical check tolerance in metres")
    transform.add_argument("--require-convex", action="store_true",
                           help="Certify exact maximal convex facets before and after the transform")
    transform.add_argument("--out", type=Path, default=Path("."))
    batch = commands.add_parser("move-indexed-regions", parents=[common],
                                help="Apply counted moves to original cage coordinates in one revision")
    batch.add_argument("--source", type=Path, required=True)
    batch.add_argument("--step", required=True, help="Retained indexed_surface step")
    batch.add_argument("--moves", type=Path, required=True, help="JSON array of 1..64 counted moves")
    batch.add_argument("--tolerance", type=parse_parameter_value, required=True)
    batch.add_argument("--require-convex", action="store_true")
    batch.add_argument("--out", type=Path, default=Path("."))
    inspect = commands.add_parser("inspect", parents=[common], help="Read native parameters and geometry")
    inspect.add_argument("--source", type=Path, required=True)
    inspect.add_argument("--step", help="Inspect one exact top-level source step")
    inspect.add_argument("--surface", metavar="STEP",
                         help="List indexed groups and frequent exact coordinates with counts")
    inspect.add_argument("--dimension-target", action="store_true",
                         help="Read saved independent dimensions and their revision")
    revise = commands.add_parser("revise", parents=[common], help="Load native and update retained parameters")
    revise.add_argument("--source", type=Path, required=True)
    inspect_assembly = commands.add_parser("inspect-assembly", parents=[common],
                                           help="Show native assembly controls and named instances")
    inspect_assembly.add_argument("--source", type=Path, required=True)
    edit_assembly = commands.add_parser("revise-assembly", parents=[common],
                                        help="Edit retained assembly parameters, verify and deliver GLB")
    edit_assembly.add_argument("--source", type=Path, required=True)
    edit_assembly.add_argument("--out", type=Path, default=Path("."))
    edit_assembly.add_argument("--native-name", default="model.mesh")
    edit_assembly.add_argument("--glb-name", default="model.glb")
    edit_assembly.add_argument("--evidence-name", default="evidence.json")
    edit_assembly.add_argument("--export-checks", help="GLB bounds, distances or topology checks JSON file")
    for command in (revise, edit_assembly):
        command.add_argument("--set", action="append", nargs="+", required=True, metavar="NAME[=VALUE]",
                             help="One NAME=VALUE or NAME VALUE pair; repeat for multiple parameters")
        command.add_argument("--expect", action="append", nargs="+", metavar="NAME[=VALUE]",
                             help="Require original retained value before editing; repeat for multiple parameters")
    for command in (build, revise):
        command.add_argument("--receipt", action="store_true", help="Publish JSON delivery receipt beside native and OBJ")
        command.add_argument("--out", type=Path, default=Path("."))
        command.add_argument("--export-checks", help="OBJ landmark, panel or box union checks JSON file")
        command.add_argument("--checks", help="physical measurements JSON file")
        add_dimension_arguments(command, edit=command is revise)
        command.add_argument("--metres-per-model-unit", type=float, default=1)
        command.add_argument("--verify-reopen", action="store_true",
                             help="Independently reload saved native and compare OBJ bytes")
    args = parser.parse_args(argv)
    try:
        if args.command == "check-intersections":
            from .mesh_triangle_contacts import check_self_intersections
            report = check_self_intersections(args.obj)
            print(json.dumps(report, separators=(",", ":"), allow_nan=False))
            return 0 if report["ok"] else 1
        if args.command == "check-intervals":
            from .mesh_material_intervals import check_material_intervals
            options = read_check_spec(args.spec, strict_numbers=True)
            _object(options, "interval specification", ("probes", "tolerance"), ("probes", "tolerance"))
            report = check_material_intervals(args.obj, **options)
            print(json.dumps(report, separators=(",", ":"), allow_nan=False))
            return 0 if report["ok"] else 1
        if args.command == "describe-drawing":
            from .mesh_drawing import describe_drawing
            print(json.dumps(describe_drawing(args.kind), separators=(",", ":"), allow_nan=False))
            return 0
        if args.command == "check-receipt":
            from .mesh_receipt import check_delivery_receipt
            report = check_delivery_receipt(args.receipt)
            print(json.dumps(report, separators=(",", ":"), allow_nan=False))
            return 0 if report['ok'] else 1
        if args.command == "compare-revisions":
            from .mesh_revision_compare import compare_revisions
            report = compare_revisions(args.before, args.after, max_changes=args.max_changes,
                                       binary=args.binary, reference=args.reference)
            print(json.dumps(report, separators=(",", ":"), allow_nan=False))
            return 0 if report["ok"] else 1
        if args.command in ("build", "revise") and (not math.isfinite(args.metres_per_model_unit)
                                          or args.metres_per_model_unit <= 0):
            raise ValueError("--metres-per-model-unit must be finite and positive")
        if args.command == "help-surface":
            report = help_surface()
        elif args.command == "edit-info":
            from .mesh_edit_files import describe_edits
            report = describe_edits(args.source, binary=args.binary, reference=args.reference,
                                    step=args.step, limit=args.limit, detail=args.detail)
            if args.save_guards is not None:
                from .mesh_surface_cli import save_guards
                save_guards(args.save_guards, report)
        elif args.command == "edit-files":
            from .mesh_edit_files import edit_files
            changes = read_check_spec(args.changes, strict_numbers=True)
            options = dict(binary=args.binary, reference=args.reference, step=args.step)
            if args.expect is not None:
                options["expected"] = read_check_spec(args.expect, strict_numbers=True)
                if not isinstance(options["expected"], dict):
                    raise ValueError("--expect requires a JSON object from edit-info")
            report = edit_files(args.source, args.out, changes, **options)
        elif args.command == "edit-surface":
            report = edit_surface(args)
        elif args.command == "draw":
            from .mesh_drawing import build_drawing
            spec = read_check_spec(args.spec, strict_numbers=True)
            if isinstance(spec, dict) and "kind" in spec:
                if spec.get("dimensions", {}) != {}:
                    raise ValueError("A drawing with dimensions requires explicit drawing and parameter_bounds objects")
                drawing, bounds = spec, {}
            else:
                fields = ("drawing", "parameter_bounds")
                _object(spec, "drawing file", fields, fields)
                drawing, bounds = spec["drawing"], spec["parameter_bounds"]
            report = build_drawing(drawing, parameter_bounds=bounds,
                                   binary=args.binary, reference=args.reference, out=args.out,
                                   verify=True, receipt=True)
        elif args.command == "edit-box-face":
            from .mesh_box_face_edit import edit_box_face
            report = edit_box_face(args.source, box=args.box, face=args.face,
                                   expected=args.expect, value=args.to, binary=args.binary,
                                   reference=args.reference, out=args.out)
        elif args.command == "edit-box-faces":
            from .mesh_box_face_edit import edit_box_faces
            report = edit_box_faces(args.source, changes=_box_face_changes(args),
                                    binary=args.binary, reference=args.reference, out=args.out)
        elif args.command == "edit-section-dimension":
            from .mesh_section_edit import edit_section_dimension
            report = edit_section_dimension(args.source, station=args.station, field=args.field,
                                            expected=args.expect, value=args.to, binary=args.binary,
                                            reference=args.reference, out=args.out)
        elif args.command == "edit-profile-corner":
            from .mesh_plane_profile_edit import edit_profile_corner
            report = edit_profile_corner(args.source, loop=args.loop, index=args.index,
                                         expected=args.expect, value=args.to, binary=args.binary,
                                         reference=args.reference, out=args.out, local_offset=args.local_offset)
        elif args.command == "edit-dimensions":
            from .mesh_dimension_edit import edit_dimensions
            changes = [(name, parse_parameter_value(old), parse_parameter_value(new))
                       for name, old, new in args.change]
            report = edit_dimensions(args.source, changes=changes, binary=args.binary,
                                     reference=args.reference, out=args.out)
        elif args.command == "edit-dimension":
            from .mesh_dimension_edit import edit_dimension
            report = edit_dimension(args.source, name=args.name, expected=args.expect, value=args.to,
                                    binary=args.binary, reference=args.reference, out=args.out)
        elif args.command == "move-indexed-region":
            options = _indexed_region_options(args)
            options['require_convex'] = args.require_convex
            from .mesh_cage_edit import move_indexed_region
            report = move_indexed_region(args.source, binary=args.binary, out=args.out,
                                         reference=args.reference, **options)
        elif args.command == "transform-indexed-region":
            options = _indexed_region_selection(args)
            matrix = _indexed_transform_matrix(args)
            from .mesh_cage_edit import transform_indexed_region
            report = transform_indexed_region(args.source, matrix=matrix,
                                               require_convex=args.require_convex,
                                               binary=args.binary, out=args.out,
                                               reference=args.reference, **options)
        elif args.command == "move-indexed-regions":
            from .mesh_cage_edit import move_indexed_regions
            moves = read_check_spec(args.moves, strict_numbers=True)
            report = move_indexed_regions(args.source, step=args.step, moves=moves,
                                          tolerance=args.tolerance, require_convex=args.require_convex,
                                          binary=args.binary, reference=args.reference, out=args.out)
        elif args.command == "build-convex":
            from .mesh_convex_solid import build_convex_solid
            points = read_check_spec(args.points, strict_numbers=True)
            report = build_convex_solid(points, binary=args.binary, out=args.out,
                                        reference=args.reference, tolerance=args.tolerance,
                                        max_triangles=args.max_triangles,
                                        coordinate_bound=args.coordinate_bound,
                                        max_rounding_error=args.max_rounding_error)
        elif args.command == "edit-height-knot":
            from .mesh_relief_edit import edit_height_knot
            report = edit_height_knot(args.source, axis=args.axis, station=args.station,
                                      expected=args.expect, value=args.to, binary=args.binary,
                                      out=args.out, reference=args.reference)
        elif args.command == "edit-prism-corner":
            from .mesh_prism_edit import edit_prism_corner
            report = edit_prism_corner(args.source, index=args.index,
                                        expected=[parse_parameter_value(value) for value in args.expect],
                                        value=[parse_parameter_value(value) for value in args.to],
                                        binary=args.binary, out=args.out, reference=args.reference)
        elif args.command == "inspect-assembly":
            with Client(args.binary, reference=args.reference) as client:
                source = args.source.resolve(strict=True)
                snapshot = Assembly.open(client, source).inspect()
                definition = snapshot.get("parametric") or {"parameters": {}}
                report = {"ok": True, "source": str(source), "asset_id": snapshot["asset_id"],
                          "revision": snapshot["revision"], "parameters": definition["parameters"],
                          "instances": [item["name"] for item in snapshot["instances"]]}
        elif args.command == "revise-assembly":
            report = revise_assembly(args.source, _updates(args.set), binary=args.binary,
                                     expected_parameters=_updates(args.expect, "--expect") if args.expect else None,
                                     reference=args.reference, out=args.out, native_name=args.native_name,
                                     glb_name=args.glb_name, evidence_name=args.evidence_name,
                                     export_checks=read_check_spec(args.export_checks) if args.export_checks else None)
        elif args.command == "inspect":
            with Client(args.binary, reference=args.reference) as client:
                doc = SolidDocument(client)
                snapshot = doc.load(args.source.resolve(strict=True))
                report = mesh_author.program_summary(client, snapshot)
                report["source"] = str(args.source.resolve())
                report["steps"] = [{"name": step["name"], "kind": step["action"]["kind"]}
                                   for step in snapshot["program"]["steps"]]
                if args.step is not None:
                    report["step"] = ProgramSourceDocument(client).inspect_steps(args.step, snapshot=snapshot)
                if args.surface is not None:
                    from .mesh_surface_plan import SurfacePlan
                    action = ProgramSourceDocument(client).inspect_steps(args.surface, snapshot=snapshot)["action"]
                    if action["kind"] != "indexed_surface":
                        raise ValueError("--surface requires an indexed_surface step")
                    plan = SurfacePlan(action["params"], snapshot["program"]["parameters"])
                    report["surface"] = dict(plan.summary(), step=args.surface,
                                             axes={k: plan.levels(k) for k in "xyz"})
                if args.dimension_target:
                    report['dimension_target'] = read_saved_dimension_target(client, snapshot, require_current=False)
        else:
            options = dict(binary=args.binary, reference=args.reference, out=args.out,
                           metres_per_model_unit=args.metres_per_model_unit,
                           verify=args.verify_reopen, receipt=args.receipt)
            options.update(dimension_cli_options(args))
            if args.command == "build":
                program = program_from_spec(_read_spec(args.spec))
                report = mesh_author.build(program, **options)
            else:
                report = mesh_author.revise(args.source, _updates(args.set),
                                            expected_parameters=_updates(args.expect, "--expect") if args.expect is not None else None,
                                            **options)
        print(json.dumps(report, separators=(",", ":"), allow_nan=False))
        return 0
    except Exception as error:
        print(json.dumps({"ok": False, "error_type": type(error).__name__, "error": str(error)}), file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
