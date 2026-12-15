"""Run the two-arm follow-up with the unchanged two-stage supervisor and physical grader."""
import argparse
import contextlib
import io
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
SOURCE = HERE.parent / "astra-first-edit"
sys.path.insert(0, str(SOURCE))
import cases

# Keep the same four shape families and edit types, changing the dimensions.
cases.PACKS[:] = [
    ("Courtyard", "width", (1.07,1.19,.93), (.39,.52,.45), (.23,.14,.26), 2, (.31,.25,.37), (.16,.24,.32)),
    ("Beacon", "height", (.36,.44,.52), (.44,.35,.58), (.17,.23,.19), 1, (.25,.32,.28), (.25,.17,.29)),
    ("Grove", "depth", (.68,.81,.58), (.48,.57,.38), (.13,.25,.16), 1, (.32,.27,.38), (.31,.22,.16)),
    ("Relay", "width", (1.14,.96,1.24), (.53,.46,.59), (.29,.16,.21), 2, (.28,.37,.25), (.15,.28,.21)),
    ("Basin", "height", (.51,.34,.45), (.38,.51,.43), (.16,.27,.22), 2, (.36,.24,.39), (.23,.16,.3)),
    ("Landing", "depth", (.76,.56,.87), (.51,.4,.56), (.21,.15,.25), 1, (.27,.35,.24), (.28,.2,.17)),
]
sys.path.insert(0, str(HERE.parent / "astra-repeat"))
import run as shared

shared.ARMS = ("a", "c")
if shared.PACKS is not cases.PACKS or shared.instructions("a") != shared.instructions("c"):
    raise ValueError("Mismatched cases or instructions")


def design():
    return dict(sources=shared.fingerprint(HERE), generator=shared.sha(SOURCE / "cases.py"))


def freeze(root, binary):
    # The original seeder also writes an exact copy for the unused B arm.
    # Neither scoring nor the frozen evidence needs that duplicate.
    seed = shared.seed

    def paired_seed(folder):
        for n in range(1, len(cases.PACKS) + 1):
            (folder / str(n) / "b/base").mkdir(parents=True)
        seed(folder)

    shared.seed = paired_seed
    with contextlib.redirect_stdout(io.StringIO()):
        shared.freeze(root, binary)
    shared.put(root / "design.json", design())
    print("48 starting files, 48 positive targets and 48 stale negatives passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("freeze", "release", "grade"))
    parser.add_argument("root", type=Path)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--group", type=int, choices=range(1, len(cases.PACKS) + 1))
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    root = args.root.resolve()
    n = args.group
    if args.action == "freeze":
        freeze(root, args.binary.resolve(strict=True))
    elif json.loads((root / "design.json").read_text()) != design():
        raise ValueError("Trial sources changed")
    elif args.action == "release":
        shared.verify(root, n, (1,))
        for link in ("mesh-cli", "sdk"):
            if (root / str(n) / "a" / link).resolve() != (root / link).resolve():
                raise ValueError("Wrong kernel or SDK")
        for arm in shared.ARMS:
            shared.put(root / str(n) / arm / "second.json", cases.requests(n, 2))
    else:
        shared.grade(root, n, args.out.resolve())
