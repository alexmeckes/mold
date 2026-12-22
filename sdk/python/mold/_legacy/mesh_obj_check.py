"""Bounded represented-f64 OBJ audits executed by the Rust mesh kernel."""
import argparse
import json
from pathlib import Path

MAX_BYTES = 32 * 1024 * 1024
MAX_LINE_BYTES = 16 * 1024
MAX_VERTICES = 250_000
MAX_TRIANGLES = 250_000
MAX_ATTRIBUTES = 500_000
MAX_ABS_COORDINATE = 1e90
SAMPLE_LIMIT = 8

class ObjCheckError(ValueError):
    """Invalid exported geometry or bounded audit request."""


def read_obj(path):
    from .mesh_rust_checks import verify
    result = verify("read_obj", path=path)
    return ([tuple(point) for point in result["positions"]],
            [tuple(face) for face in result["triangles"]])


def check_obj(path, *, expected=None):
    from .mesh_rust_checks import verify
    return verify("obj", path=path, options={"expected": expected})


def _check_mesh(positions, triangles, *, expected=None):
    from .mesh_rust_checks import verify
    return verify("obj", mesh={"positions": positions, "triangles": triangles},
                  options={"expected": expected})


def check_landmarks(path, points, *, tolerance, cover_all=False):
    from .mesh_rust_checks import verify
    return verify("landmarks", path=path, options={"points": points,
                  "tolerance": tolerance, "cover_all": cover_all})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", type=Path)
    parser.add_argument("--expected", help="JSON object of exact report expectations")
    args = parser.parse_args()
    try:
        result = check_obj(args.path, expected=json.loads(args.expected) if args.expected else None)
    except (ObjCheckError, ValueError) as error:
        print(json.dumps({"ok": False, "error": str(error)}, sort_keys=True, allow_nan=False))
        return 2
    print(json.dumps(result, sort_keys=True, separators=(",", ":"), allow_nan=False))
    return 0 if result["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
