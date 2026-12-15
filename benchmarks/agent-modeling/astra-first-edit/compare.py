"""Reuse the two-round supervisor with a frozen previous SDK and no author hints."""
import argparse
import contextlib
import io
import json
from pathlib import Path
import sys
import tarfile

# Load this trial's cases before importing the original supervisor.
from cases import PACKS, requests

HERE = Path(__file__).resolve().parent
PRIOR = HERE.parent/"astra-repeat"
sys.path.insert(0, str(PRIOR))
import run as shared

shared.HINT = ""
if shared.requests is not requests or any(shared.instructions(k) != shared.instructions("a") for k in shared.ARMS):
    raise RuntimeError("Expected new cases and identical author instructions")


def freeze(root, binary):
    # The shared runner's final message uses its original pack count.
    with contextlib.redirect_stdout(io.StringIO()):
        shared.freeze(root, binary)
    archived = json.loads((PRIOR/"results/freeze.json").read_text())["hashes"]
    previous = root/"previous"
    previous.mkdir()
    with tarfile.open(PRIOR/"results/submissions.tar.gz") as archive:
        for name in archived["sdk"]:
            (previous/name).write_bytes(archive.extractfile("sdk/"+name).read())
    if (shared.fingerprint(previous) != archived["sdk"] or shared.sha(binary) != archived["binary"]
            or shared.sha(Path(shared.BLENDER)) != archived["blender"]):
        raise ValueError("original SDK or executable mismatch")
    for n in range(1,len(PACKS)+1):
        link = root/str(n)/"a/sdk"
        link.unlink()
        link.symlink_to("../../previous",target_is_directory=True)
    shared.put(root/"comparison.json", dict(design=shared.fingerprint(HERE),
        prior=archived["sdk"], freeze=shared.sha(root/"freeze.json"), arms={
            "a":"archived SDK","b":"current SDK","c":"Blender"}))
    groups = len(PACKS)
    print(f"{groups*12} starting files, {groups*8} positive targets, {groups*8} stale negatives passed")


def check(root,n,live):
    spec = json.loads((root/"comparison.json").read_text())
    if (spec["design"] != shared.fingerprint(HERE) or spec["prior"] != shared.fingerprint(root/"previous")
            or spec["freeze"] != shared.sha(root/"freeze.json")):
        raise ValueError("comparison changed after freeze")
    if live:
        for arm, folder in [("a","previous"),("b","sdk")]:
            d = root/str(n)/arm
            if ((d/"sdk").resolve() != (root/folder).resolve()
                    or (d/"mesh-cli").resolve() != (root/"mesh-cli").resolve()):
                raise ValueError("unexpected SDK or executable path")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=["freeze","release","grade"])
    p.add_argument("root", type=Path)
    p.add_argument("--group", type=int, choices=range(1,len(PACKS)+1))
    p.add_argument("--binary", type=Path)
    p.add_argument("--out", type=Path)
    args = p.parse_args()
    root, n = args.root.resolve(), args.group
    if args.action=="freeze":
        freeze(root,args.binary.resolve(strict=True))
    elif args.action=="release":
        check(root,n,True)
        shared.verify(root,n,(1,))
        for arm in shared.ARMS:
            shared.put(root/str(n)/arm/"second.json", requests(n,2))
    else:
        check(root,n,(root/str(n)/"a/sdk").is_symlink())
        shared.grade(root,n,args.out.resolve())


if __name__=="__main__":
    main()
