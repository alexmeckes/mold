"""Measure verified file edits on frozen inputs. No author scripts are executed."""
import argparse
import hashlib
import itertools
import json
from pathlib import Path
import statistics
import subprocess
import sys
import tarfile
import tempfile
import time


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
TRIAL = HERE.parent / "astra-first-edit"
SDK = ROOT / "sdk/python"
ARMS = ("frozen", "full", "compact")
sys.path.insert(0, str(TRIAL))
from cases import PACKS


def digest(data):
    return hashlib.sha256(data).hexdigest()


def canonical(value):
    return digest(json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False).encode())


def prepare(work):
    """Extract only hash-pinned SDK modules and the 24 native starting files."""
    frozen = json.loads((TRIAL / "results/freeze.json").read_text())
    expected = {"sdk/" + name: sha for name, sha in frozen["hashes"]["sdk"].items()
                if name.endswith(".py")}
    expected.update({name: sha for name, sha in frozen["bases"].items() if "/b/base/" in name})
    with tarfile.open(TRIAL / "results/submissions.tar.xz") as archive:
        for member in archive:
            if member.name not in expected:
                continue
            path = (work / member.name).resolve()
            if not path.is_relative_to(work) or not member.isfile():
                raise ValueError(member.name)
            data = archive.extractfile(member).read()
            if digest(data) != expected.pop(member.name):
                raise ValueError("Changed input " + member.name)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
    if expected:
        raise ValueError("Missing inputs " + repr(list(expected)))


def changes(group, stage):
    _, dimension, values, edge, height, ring, radius, peaks = PACKS[group-1]
    selection = (dict(where=dict(y=.08, z=peaks[0]), between=dict(x=[-.22, .16]),
                      remember="ridge") if stage == 1 else dict(group="ridge"))
    return dict(foot={dimension: values[stage]},
                bracket=dict(height=height[stage], x2=edge[stage], x3=edge[stage]),
                spire={"radius" + str(ring): radius[stage]},
                tile=[dict(selection, count=2, to=dict(z=peaks[stage]))])


def evidence(path, report):
    state = json.loads(path.read_bytes())["payload"]
    proof = report["verification"]
    if not proof["reproducible_export_bytes"] or not proof["obj_topology"]["ok"]:
        raise ValueError("Verification failed")
    if state["revision"] != report["input_revision"] + 1 or state["cursor"] != len(state["history"]):
        raise ValueError("Unexpected history")
    # Fresh request UUIDs vary. Compare every history state and command,
    # including the complete old and new meshes and retained programs.
    history = [[s[k] for k in ("before", "after", "commands", "operation_version")]
               for s in state["history"]]
    return canonical([state["document_id"], state["revision"], state["content"], history,
                      len(state["requests"]), report["before_program_sha256"],
                      report["after_program_sha256"], proof])


def worker(binary, work, arm, group, reference):
    sys.path.insert(0, str(work / "sdk" if arm == "frozen" else SDK))
    import mesh
    import mesh_output
    if arm == "full":
        # Identical current verification path with the complete discovery reply.
        mesh_output._checkpoint_capabilities = lambda c: c.call({"command": "capabilities"})
    source = work / str(group) / "b/base"
    durations, proofs = [], []
    with tempfile.TemporaryDirectory(dir=work) as temp:
        for stage in (1, 2):
            out = Path(temp) / str(stage)
            edits = changes(group, stage)
            start = time.perf_counter_ns()
            reports = mesh.edit_files(source, out, edits, binary=binary, reference=reference)
            durations.append((time.perf_counter_ns() - start) / 1e6)
            proofs.append({k: evidence(out / (k + ".native.json"), reports[k]) for k in edits})
            source = out
    print(json.dumps(dict(ms=durations, proofs=proofs)))


def run(binary, target, repeats, reference):
    sys.path.insert(0, str(SDK))
    from mesh_kernel import Client
    with Client(binary, reference=reference) as client:
        facts = client.call(dict(command="capabilities", detail="compact"))
        full = client.call(dict(command="capabilities"))
        for key in ("backend", "adapter", "full_history_checkpoint"):
            if facts[key] != full[key]:
                raise ValueError("Mismatched " + key)
    rows, proofs = [], {}
    orders = list(itertools.permutations(ARMS))
    with tempfile.TemporaryDirectory(dir=target) as temp:
        work = Path(temp)
        prepare(work)
        for iteration in range(repeats):
            for group, order in enumerate(orders, 1):
                if iteration % 2:
                    order = order[::-1]
                row = dict(group=group, iteration=iteration, order=order, ms={})
                for arm in order:
                    result = json.loads(subprocess.check_output([
                        sys.executable, "-B", __file__, "--binary", binary, "--worker", arm,
                        "--out", work, "--group", str(group), *([] if reference else ["--gpu"])]))
                    if proofs.setdefault(group, result["proofs"]) != result["proofs"]:
                        raise ValueError(f"Different native or export evidence in {group} {arm}")
                    row["ms"][arm] = result["ms"]
                rows.append(row)
                print(group, {arm: round(sum(t), 1) for arm, t in row["ms"].items()}, flush=True)
    ratios = {arm: statistics.median(sum(r["ms"]["compact"]) / sum(r["ms"][arm])
                                     for r in rows) for arm in ("frozen", "full")}
    medians = {arm: statistics.median(sum(r["ms"][arm]) for r in rows) for arm in ARMS}
    sdk = {p.name: digest(p.read_bytes()) for p in sorted(SDK.glob("*.py"))}
    result = dict(binary=digest(binary.read_bytes()), sdk=canonical(sdk), script=digest(Path(__file__).read_bytes()),
                  backend=facts["backend"], adapter=facts["adapter"], rows=rows, proofs=proofs,
                  median_ms=medians, median_paired_compact_over=ratios)
    with (target / "score.json").open("x") as f:
        json.dump(result, f, indent=2, sort_keys=True, allow_nan=False)
        f.write("\n")
    print("Medians", medians, "ratios", ratios)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--gpu", action="store_true")
    parser.add_argument("--repeats", type=int, default=2, choices=range(1, 11))
    parser.add_argument("--worker", choices=ARMS, help=argparse.SUPPRESS)
    parser.add_argument("--group", type=int, choices=range(1, 7), help=argparse.SUPPRESS)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    target = args.out.resolve()
    if args.worker:
        worker(binary, target, args.worker, args.group, not args.gpu)
    else:
        target.mkdir()
        run(binary, target, args.repeats, not args.gpu)
