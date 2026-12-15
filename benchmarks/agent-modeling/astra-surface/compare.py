"""Run the same supervisor with fresh drawings, two frozen SDKs and one Blender arm."""
import argparse
import json
from pathlib import Path
import shutil
import sys
import tarfile

# Resolve the local drawings before importing the original, unchanged harness.
import briefs
HERE = Path(__file__).resolve().parent
ORIGINAL = HERE.parent / "astra-20"
sys.path.insert(0, str(ORIGINAL))
import trial
from grade import controls

ARMS = {"red": ("kernel", "blender"), "blue": ("kernel",)}


def hashes():
    return dict(design=trial.fingerprint(HERE), shared=trial.fingerprint(ORIGINAL),
                physical=trial.fingerprint(HERE.parent / "confirmation-v7"))


def freeze(root, binary):
    controls()
    root.mkdir()
    trial.freeze(root / "red", binary)
    actual = json.loads((root / "red/freeze.json").read_text())
    prior = json.loads((ORIGINAL / "results/freeze.json").read_text())
    assert all(prior[k] == v for k, v in actual.items() if k != "sdk")
    blue = root / "blue"
    (blue / "sdk").mkdir(parents=True)
    with tarfile.open(ORIGINAL / "results/submissions.tar.gz") as tar:
        for name in prior["sdk"]:
            (blue / "sdk" / name).write_bytes(tar.extractfile("sdk/" + name).read())
    assert trial.fingerprint(blue / "sdk") == prior["sdk"]
    (blue / "mesh-cli").symlink_to("../red/mesh-cli")
    trial.put(blue / "freeze.json", prior)
    for n in range(1, 5):
        folder = blue / str(n) / "kernel"
        folder.mkdir(parents=True)
        for file in ["author.py", "build.json", "arm.txt"]:
            shutil.copyfile(root / "red" / str(n) / "kernel" / file, folder / file)
        for name in ["sdk", "mesh-cli"]:
            (folder / name).symlink_to("../../" + name, target_is_directory=name=="sdk")
    trial.put(root / "design.json", dict(**hashes(), freezes={
        color:trial.sha(root/color/"freeze.json") for color in ARMS}))


def run(action, root, group, out):
    design = json.loads((root / "design.json").read_text())
    if any(v != design[k] for k,v in hashes().items()):
        raise ValueError("changed supervisor")
    for color, arms in ARMS.items():
        if trial.sha(root/color/"freeze.json") != design["freezes"][color]:
            raise ValueError("changed manifest")
        for arm in arms:
            trial.verify_stage(root/color/str(group)/arm, "build")
    for color, arms in ARMS.items():
        trial.ARMS = arms
        if action == "release":
            trial.release(root/color, group)
        else:
            trial.grade_group(root/color, group, out/f"{color}-{group}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["freeze","release","grade"])
    parser.add_argument("root", type=Path)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--group", type=int, choices=range(1,5))
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if args.action == "freeze":
        freeze(args.root.resolve(), args.binary.resolve(strict=True))
    else:
        run(args.action, args.root.resolve(), args.group, args.out)
