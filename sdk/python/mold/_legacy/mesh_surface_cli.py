"""Offline discovery and JSON edits for an ordinary indexed surface."""
import json
from pathlib import Path

from .mesh_measure import read_check_spec
from .mesh_moves import compile_moves


def help_surface():
    """Return JSON-ready examples for ordinary indexed surfaces without starting a client."""
    return {
        "setup": "Set PYTHONPATH=sdk/python. Run live examples inside the session's with block. "
                 "For file edits use source='box.json' and a fresh destination per revision.",
        "session": "import mesh\nfrom mesh_kernel import Client\nbinary = 'target/release/mesh-cli'\n"
                   "with Client(binary, reference=True) as client:\n    doc = mesh.ProgramDocument(client)",
        "programs": {
            "box": "mesh.editable_box(width=2, depth=3, height=1)",
            "prism": "mesh.editable_prism([(0, 0), (2, 0), (0, 1)], height=1)",
            "loft": "mesh.editable_loft([(0, 0, 0, 1), (2, .25, 0, .5)], sides=8)",
        },
        "controls": "Box width/depth/height. Prism CCW XY points with x0, y0, ... and height. "
                    "Loft ascending (z, center_x, center_y, radius) rows with z0, radius0, ...",
        "inspect": "python3 -m mesh inspect --source box.json --surface body --reference",
        "live": {
            "build": "doc.build(mesh.editable_box(2, 3, 1))",
            "controls": "doc.surface().controls()",
            "groups": "doc.surface().summary()",
            "levels": "doc.surface().levels('z')",
            "top_right": "doc.surface().points(where={'z': 1}, between={'x': (0, 1)}, count=2)",
            "name_and_raise": "doc.surface().vertices(where={'z': 1}, count=4, remember='rim').shift(z=.1).apply()",
            "save": "doc.save('box.json')",
            "set": "doc.surface().vertices('rim', count=4).set(z=1.5).apply()",
            "scale": "doc.surface().vertices('rim', count=4).scale(x=.75, y=.75, origin=(0, 0, 0)).apply()",
        },
        "files": {
            "move_group": "mesh.revise_surface(source, destination, binary=binary, reference=True, "
                          "edit=lambda s: s.vertices('rim', count=4).shift(z=.1))",
            "resize": "mesh.revise_surface(source, destination, binary=binary, reference=True, "
                      "parameters={'height': 1.5})",
        },
        "batch": {
            "setup": "Use originals/box.native.json and originals/lid.native.json. "
                     "Save the changes object as changes.json.",
            "inspect": "python3 -m mesh edit-info --source originals --detail compact --limit 256 "
                       "--save-guards guards.json --reference",
            "changes": {"box": {"height": 1.5},
                        "lid": [{"where": {"z": 1}, "count": 4, "remember": "rim", "to": {"z": 1.25}}]},
            "edit": "python3 -m mesh edit-files --source originals --out revised "
                    "--changes changes.json --expect guards.json --reference",
        },
        "selection": "Intersect group, face_group, exact where coordinates and inclusive between ranges. "
                     "Supply the exact vertex count on the original authored coordinates. "
                     "Use a new doc.surface() after any client request.",
        "preview": "Use with plan.prepare() as preview and call preview.commit() to keep the edit.",
        "guide": "sdk/python/surface-edit.md",
    }


def add_surface_command(commands, common):
    commands.add_parser("help-surface", help="Show editable surface examples offline as JSON")
    info = commands.add_parser(
        "edit-info", parents=[common],
        help="Discover file keys, controls and vertex selections for edit-files",
        description="Inspect one ordinary native program or a directory of *.native.json and "
                    "*.mesh.json programs. Save the output for edit-files --expect.")
    info.add_argument("--source", type=Path, required=True, metavar="DIR_OR_FILE")
    info.add_argument("--detail", choices=("compact", "full"), default="full",
                      help="Use compact for each control's value, vertex count, axes and common "
                           "coordinates. Surfaces with no bound vertices retain selection hints.")
    info.add_argument("--save-guards", type=Path, metavar="NEW_FILE",
                      help="Save just the source guards for edit-files --expect (64 KiB maximum). "
                           "The complete report still goes to stdout.")
    info.add_argument("--limit", type=int, default=8,
                      help="Limit bindings, groups per binding and levels per axis (1–256, default 8)")
    files = commands.add_parser(
        "edit-files", parents=[common],
        help="Revise saved programs by file key without overwriting files",
        description="Use edit-info to find keys. Give each file either a control object or "
                    "1–64 ordered edit-surface operations.",
        epilog='For box.native.json and lid.native.json, changes.json could contain '
               '{"box":{"height":1.5},"lid":[{"where":{"z":1},"count":4,"remember":"rim","to":{"z":1.25}}]}')
    files.add_argument("--source", type=Path, required=True, metavar="DIR_OR_FILE")
    files.add_argument("--out", type=Path, required=True, metavar="DIR", help="Destination directory")
    files.add_argument("--changes", type=Path, required=True, metavar="FILE",
                       help="JSON object keyed by file (64 KiB maximum)")
    files.add_argument("--expect", type=Path, metavar="FILE",
                       help="Check source against a saved edit-info report (64 KiB maximum)")
    for command in (info, files):
        command.add_argument("--step", help="Choose by name when there are multiple indexed surfaces")
    parser = commands.add_parser(
        "edit-surface", parents=[common],
        help="Remember vertex groups and move vertices in one native revision",
        description='Intersect group, face_group, exact where coordinates or inclusive ranges '
                    'such as "between":{"x":[0,1]}. Each edit needs a count. Move with to or '
                    'delta and optionally remember the selection. Moves may omit "op":"move".',
        epilog='Example edits: [{"op":"remember","name":"rim","where":{"z":1},"count":4},'
               '{"op":"move","group":"rim","delta":{"z":0.125},"count":4}]')
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--destination", type=Path, required=True)
    parser.add_argument("--step", default="body", help="Indexed surface step (default: body)")
    parser.add_argument("--edits", type=Path, required=True,
                        help="JSON file with 1–64 ordered edits (64 KiB maximum)")


def save_guards(path, report):
    """Project the same inspection, without reopening files that might have changed."""
    from .mesh_output import output_stage, publish_files

    fields = ("file", "source_sha256", "step", "document_id", "revision")
    guards = {key: {name: item[name] for name in fields} for key, item in report.items()}
    data = json.dumps(guards, separators=(",", ":"), allow_nan=False).encode()
    if len(data) > 65536:
        raise ValueError("Edit guards exceed 64 KiB. Inspect fewer files or use mesh.describe_edits().")
    with output_stage(path.parent) as (directory, stage):
        target = stage / path.name
        target.write_bytes(data)
        publish_files(directory, [target])


def edit_surface(args):
    from .mesh_surface_edit import revise_surface

    items = read_check_spec(args.edits, strict_numbers=True)
    return revise_surface(args.source, args.destination, binary=args.binary,
                          reference=args.reference, step=args.step, edit=compile_moves(items))
