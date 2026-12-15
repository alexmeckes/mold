"""Freeze the public SDK, release briefs by stage and grade sealed native assets."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys

from author import BLENDER, sha
from briefs import batch
from grade import ROOT, assess, physical, target

HERE = Path(__file__).resolve().parent
ARMS = ("kernel", "blender")
STAGES = ("build", "edit")


def put(path, value):
    with path.open("x") as f:
        json.dump(value, f, sort_keys=True, indent=2, allow_nan=False)
        f.write("\n")


def fingerprint(folder):
    return {p.name: sha(p) for p in sorted(folder.iterdir())
            if p.is_file() and p.suffix in (".md", ".py")}


def freeze(run, binary):
    run.mkdir()
    sdk = run / "sdk"
    sdk.mkdir()
    for name in fingerprint(ROOT / "sdk/python"):
        shutil.copyfile(ROOT / "sdk/python" / name, sdk / name)
    shutil.copy2(binary, run / "mesh-cli")
    put(run / "freeze.json", dict(binary=sha(run / "mesh-cli"), blender=sha(Path(BLENDER)),
        sdk=fingerprint(sdk), supervisor=fingerprint(HERE), model="gpt-6.3-astra", effort="medium",
        stage_caps_seconds=dict(build=720, edit=360), groups=4, assets_per_group=5))
    for group in range(1,5):
        for arm in ARMS:
            folder = run / str(group) / arm
            folder.mkdir(parents=True)
            shutil.copyfile(HERE / "author.py", folder / "author.py")
            if arm == "kernel":
                (folder / "sdk").symlink_to(sdk.resolve(), target_is_directory=True)
                (folder / "mesh-cli").symlink_to((run / "mesh-cli").resolve())
            (folder / "arm.txt").write_text(arm)
            put(folder / "build.json", batch(group))


def verify_stage(folder, stage):
    manifest = json.loads((folder / stage / "manifest.json").read_text())
    if manifest["script_sha256"] != sha(folder / (stage + ".py")):
        raise ValueError("script changed after seal")
    for name, digest in manifest["files"].items():
        if sha(folder / stage / name) != digest:
            raise ValueError("native file changed after seal")
    return manifest


def release(run, group):
    for arm in ARMS:
        folder = run / str(group) / arm
        verify_stage(folder, "build")
        if json.loads((folder / "build.json").read_text()) != batch(group):
            raise ValueError("changed drawing")
    for arm in ARMS:
        folder = run / str(group) / arm
        put(folder / "edit.json", batch(group, True))


def metrics(folder, stage, limit):
    manifest = verify_stage(folder, stage)
    events = [json.loads(line) for line in (folder / "events.jsonl").read_text().splitlines()]
    events = [e for e in events if e["stage"] == stage]
    kinds = [e["event"] for e in events]
    if kinds[0] != "start" or kinds[-1] != "finish" or kinds.count("start") != 1 or kinds.count("finish") != 1:
        raise ValueError("invalid stage events")
    elapsed = (events[-1]["time_ns"] - events[0]["time_ns"]) / 1e9
    if elapsed < 0:
        raise ValueError("invalid elapsed time")
    attempts = [e for e in events if e["event"]=="attempt"]
    if not attempts or attempts[-1]["source_sha256"] != manifest["script_sha256"]:
        raise ValueError("final source was not run")
    return dict(**manifest, seconds=elapsed, within_budget=elapsed<=limit,
                attempts=len(attempts), retries=len(attempts)-1,
                failed_runs=sum(e.get("code",0)!=0 for e in events), cases={})


def read_kernel(run, folder, name, out):
    from mesh_kernel import Client
    from mesh_program import ProgramDocument
    with Client(run / "mesh-cli", reference=True) as c:
        doc = ProgramDocument(c)
        doc.load(folder / (name + ".native.json"), detail="compact")
        info = c.identity()
        obj = out / (name + ".obj")
        doc.export_obj(obj)
        return physical.Mesh.read(obj), info


def grade_group(run, group, out):
    out.mkdir()
    frozen = json.loads((run / "freeze.json").read_text())
    if (sha(run / "mesh-cli") != frozen["binary"] or sha(Path(BLENDER)) != frozen["blender"]
            or fingerprint(run / "sdk") != frozen["sdk"] or fingerprint(HERE) != frozen["supervisor"]):
        raise ValueError("frozen interface or grader changed")
    sys.path.insert(0, str(run / "sdk"))
    report = {}
    for arm in ARMS:
        folder = run / str(group) / arm
        if sha(folder / "author.py") != sha(HERE / "author.py"):
            raise ValueError("stopwatch changed")
        report[arm] = {}
        initial = {}
        for stage, limit in frozen["stage_caps_seconds"].items():
            record = metrics(folder, stage, limit)
            report[arm][stage] = record
            source = folder / stage
            drawings = batch(group, stage == "edit")
            if json.loads((folder / (stage + ".json")).read_text()) != drawings:
                raise ValueError("changed task")
            dest = out / (arm+"-"+stage)
            dest.mkdir()
            if arm == "blender":
                subprocess.run([BLENDER, "--background", "--factory-startup", "--disable-autoexec",
                     "--python-exit-code", "1", "--python", str(HERE/"reopen.py"),
                     "--", str(source), str(dest/"meshes.json")], check=True, timeout=120)
                reopened = json.loads((dest/"meshes.json").read_text())
            for key, drawing in drawings.items():
                try:
                    filename = key + (".blend" if arm=="blender" else ".native.json")
                    if filename not in record["files"]:
                        raise ValueError("native file missing from sealed submission")
                    if arm == "kernel":
                        mesh, info = read_kernel(run, source, key, dest)
                    else:
                        data = reopened[key]
                        if "error" in data:
                            raise ValueError(data["error"])
                        mesh = physical.Mesh(data["vertices"],data["faces"])
                        info = {k:data[k] for k in ("identity","connectivity")}
                    if stage == "build":
                        initial[key] = info
                    elif arm == "kernel":
                        if info["document_id"] != initial[key]["document_id"] or info["revision"] <= initial[key]["revision"]:
                            raise ValueError("expected same document and later revision")
                    elif info != initial[key]:
                        raise ValueError("changed Blender object, datablock or connectivity")
                    result = assess(mesh, target(drawing))
                    result["native"] = info
                except Exception as exc:
                    result = dict(passed=False, error=str(exc))
                record["cases"][key] = result
            record["accepted"] = record["within_budget"] and all(v["passed"] for v in record["cases"].values())
            record["charged_seconds"] = record["seconds"] if record["accepted"] else limit
    put(out / "score.json", report)
    for arm, stages in report.items():
        for stage, rec in stages.items():
            print(arm,stage,round(rec["seconds"],1),[k for k,v in rec["cases"].items() if not v["passed"]])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["freeze", "release", "grade"])
    parser.add_argument("run", type=Path)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--group", type=int, choices=range(1,5))
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    run = args.run.resolve()
    if args.action == "freeze":
        freeze(run, args.binary)
    elif args.action == "release":
        release(run, args.group)
    else:
        grade_group(run, args.group, args.out.resolve())
