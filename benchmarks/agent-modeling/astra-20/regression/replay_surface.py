"""Untimed CPU regression on public Astra drawings and sealed kernel builds.

From the workspace root with NumPy and Pillow installed, run
python3 -B benchmarks/agent-modeling/astra-20/regression/replay_surface.py \
    --binary target/release/mesh-cli --out artifacts/local/astra-surface-01
Choose a fresh output directory. No archived author scripts are executed.
"""
import argparse
import json
import math
from pathlib import Path
import sys
import tarfile

TRIAL = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TRIAL))
from trial import ROOT, assess, batch, put, read_kernel, sha, target

sys.path.insert(0, str(ROOT / "sdk/python"))
from mesh import revise_surface


def ring(sides, z, x, y, radius):
    for i in range(sides):
        angle = math.tau * i / sides
        yield (x + radius * math.cos(angle), y + radius * math.sin(angle), z)


def move_point(s, old, new, count):
    changes = {axis: b for axis, a, b in zip("xyz", old, new) if a != b}
    s.move(count=count, where=dict(zip("xyz", old)), to=changes)


def edit_surface(s, before, after):
    kind = before["kind"]
    if kind == "outline":
        for old, new in zip(before["points"], after["points"]):
            if old != new:
                move_point(s, old, new, count=2)
        return
    if kind == "terrain":
        for y, row, revised in zip(before["y"], before["heights"], after["heights"]):
            for x, z, height in zip(before["x"], row, revised):
                if z != height:
                    s.move(count=1, where=dict(x=x, y=y, z=z), to=dict(z=height))
        return

    for old, new in zip(before["rows"], after["rows"]):
        if old == new:
            continue
        if kind == "loft":
            n = before["sides"]
            # Match the original authored coordinates and recompute only this row.
            replacements = dict(zip(ring(n, *old), ring(n, *new)))
            s.update(count=n, where=dict(z=old[0]), fn=replacements.__getitem__)
        elif kind == "sleeve":
            n = before["sides"]
            for radius, revised in zip(old[1:], new[1:]):
                if radius != revised:
                    for point, dest in zip(ring(n, old[0], 0, 0, radius),
                                           ring(n, new[0], 0, 0, revised)):
                        move_point(s, point, dest, count=1)
        elif kind == "recess":
            if old[0] != new[0]:
                s.remember("floor", count=4, where=dict(z=old[0]))
                s.move("floor", count=4, to=dict(z=new[0]))
            # Width/depth can be affine controls. Move paired corners together.
            for axis, size, center in [("x", 1, 3), ("y", 2, 4)]:
                if old[size] != new[size] or old[center] != new[center]:
                    for sign in (-1, 1):
                        a = old[center] + sign * old[size] / 2
                        b = new[center] + sign * new[size] / 2
                        s.move(count=2, where={"z": old[0], axis: a}, to={axis: b})
        else:
            raise ValueError(kind)


def revision(key, before, after):
    # Four sealed builds already have controls for the requested changes.
    if key == "p06":
        return dict(parameters={f"y{i}": after["points"][i][1] for i in (4, 5)})
    if key == "p07":
        return dict(parameters=dict(r1=after["rows"][1][3]))
    if key == "p08":
        return dict(parameters=dict(z1=after["rows"][1][0]))
    if key == "p09":
        return dict(parameters=dict(h2_1=after["heights"][2][1]))
    return dict(edit=lambda s: edit_surface(s, before, after))


def replay(binary, out):
    if (ROOT / "artifacts/local").resolve() not in out.parents:
        raise ValueError("choose a fresh directory under artifacts/local")
    out.mkdir(parents=True)
    (out / "mesh-cli").symlink_to(binary)
    source, dest = out / "build", out / "edit"
    source.mkdir()
    dest.mkdir()
    cases = {}
    with tarfile.open(TRIAL / "results/submissions.tar.gz") as archive:
        for group in range(1, 5):
            sealed = json.loads((TRIAL / f"results/group-{group}.json").read_text())["kernel"]["build"]
            before = batch(group)
            for key, drawing in batch(group, True).items():
                path = source / f"{key}.native.json"
                member = archive.getmember(f"{group}/kernel/build/{path.name}")
                if not member.isfile():
                    raise ValueError(member.name)
                path.write_bytes(archive.extractfile(member).read())
                if sha(path) != sealed["files"][path.name]:
                    raise ValueError(f"{key} differs from sealed build")
                try:
                    _, initial = read_kernel(out, source, key, source)
                    receipt = revise_surface(path, dest / path.name, binary=binary, reference=True,
                                             step="body", **revision(key, before[key], drawing))
                    mesh, final = read_kernel(out, dest, key, dest)
                    if final != dict(initial, revision=initial["revision"] + 1):
                        raise ValueError(f"unexpected identity change {initial} -> {final}")
                    cases[key] = dict(assess(mesh, target(drawing)), initial=initial, final=final,
                                      edit=receipt.get("surface", receipt.get("parameters")))
                except Exception as exc:
                    cases[key] = dict(passed=False, error=repr(exc))
                if sha(path) != sealed["files"][path.name]:
                    raise ValueError(f"{key} source modified")
                if not cases[key]["passed"]:
                    print(key, cases[key])
    passed = sum(c["passed"] for c in cases.values())
    put(out / "report.json", dict(executor="reference", binary_sha256=sha(binary),
                                  passed=passed, cases=cases))
    print(f"{passed}/{len(cases)} revisions passed on CPU reference")
    return passed == len(cases) == 20


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    sys.exit(0 if replay(args.binary.resolve(strict=True), args.out.resolve()) else 1)
