"""Two successive edits to identical starting surfaces with and without a discovery hint."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys

from cases import PACKS, drawings, program, requests

HERE = Path(__file__).resolve().parent
SHARED = HERE.parent / "astra-20"
sys.path.insert(0, str(SHARED))
from trial import BLENDER, ROOT, assess, fingerprint, metrics, physical, put, sha, target, verify_stage

ARMS = ("a", "b", "c")
STAGES = ("base", "first", "second")
HINT = "\nTip for the kernel SDK: see mesh.help_surface() for discovery and doc.surface().vertices(..., remember=...) for reusable selections.\n"


def hashes(root):
    return dict(sdk=fingerprint(root/"sdk"), binary=sha(root/"mesh-cli"),
                blender=sha(Path(BLENDER)), shared=fingerprint(SHARED),
                physical=fingerprint(HERE.parent/"confirmation-v7"),
                runner=fingerprint(HERE), instructions=sha(HERE/"task.txt"))


def tool(arm):
    return "blender" if arm == "c" else "kernel"


def instructions(arm):
    return (HERE/"task.txt").read_text() + (HINT if arm == "b" else "")


def blender(script, *args):
    subprocess.run([BLENDER, "--background", "--factory-startup", "--disable-autoexec",
                    "--python-exit-code", "1", "--python", str(script), "--", *map(str,args)],
                   check=True, timeout=120)


def seed(root):
    from mesh import ProgramDocument
    from mesh_kernel import Client
    from mesh_cage_edit import _resolve
    data = {}
    for n in range(1, len(PACKS)+1):
        folder = root/str(n)
        for arm in ARMS:
            d = folder/arm
            (d/"base").mkdir(parents=True)
            shutil.copyfile(HERE/"author.py", d/"author.py")
            (d/"arm.txt").write_text(tool(arm))
            (d/"task.txt").write_text(instructions(arm))
            if tool(arm) == "kernel":
                (d/"sdk").symlink_to("../../sdk", target_is_directory=True)
                (d/"mesh-cli").symlink_to("../../mesh-cli")
            put(d/"first.json",requests(n,1))
        for key, spec in drawings(n,0).items():
            base = folder/"a/base"/(key+".native.json")
            with Client(root/"mesh-cli", reference=True) as client:
                doc = ProgramDocument(client)
                doc.build(program(key,spec))
                doc.save(base)
                p = doc.inspect()["program"]
                params = p["steps"][0]["action"]["params"]
                points = [[_resolve(v,p["parameters"]) for v in row] for row in params["positions"]]
                data[f"{n}/c/base/{key}.blend"] = dict(points=points, faces=params["faces"],
                                                      groups=params["vertex_groups"])
            shutil.copyfile(base,folder/"b/base"/base.name)
    put(root/"positions.json",data)
    blender(HERE/"seed_blender.py",root)


def reopen(root, folder, dest, key, arm):
    from mesh import ProgramDocument
    from mesh_kernel import Client
    if tool(arm)=="blender":
        item = json.loads((dest/"meshes.json").read_text())[key]
        return physical.Mesh(item["vertices"],item["faces"]), dict(
            id=item["identity"], faces=item["connectivity"])
    with Client(root/"mesh-cli",reference=True) as client:
        doc = ProgramDocument(client)
        state = doc.load(folder/(key+".native.json"))
        step, = state["program"]["steps"]
        if step["action"]["kind"] != "indexed_surface" or step["name"] != "body":
            raise ValueError("lost indexed body")
        params = step["action"]["params"]
        obj = dest/(key+".obj")
        doc.export_obj(obj)
        return physical.Mesh.read(obj), dict(id=state["document_id"], revision=state["revision"],
            faces=params["faces"], groups=params["vertex_groups"],
            controls={k:v["value"] for k,v in state["program"]["parameters"].items()})


def evaluate(root,n,arm,stage,dest,previous=None):
    folder = root/str(n)/arm/STAGES[stage]
    dest.mkdir()
    if tool(arm)=="blender":
        blender(SHARED/"reopen.py", folder, dest/"meshes.json")
    cases = {}
    for key,spec in drawings(n,stage).items():
        try:
            mesh, info = reopen(root,folder,dest,key,arm)
            if previous is not None:
                old = previous[key]["native"]
                if info["id"] != old["id"] or info["faces"] != old["faces"]:
                    raise ValueError("identity or connectivity changed")
                if tool(arm)=="kernel" and info["revision"] <= old["revision"]:
                    raise ValueError("revision did not advance")
            cases[key] = dict(assess(mesh,target(spec)), native=info)
        except Exception as exc:
            cases[key] = dict(passed=False,error=str(exc))
    return cases


def freeze(root,binary):
    root.mkdir()
    (root/"sdk").mkdir()
    for name in fingerprint(ROOT/"sdk/python"):
        shutil.copyfile(ROOT/"sdk/python"/name, root/"sdk"/name)
    (root/"mesh-cli").symlink_to(binary)
    sys.path.insert(0,str(root/"sdk"))
    seed(root)
    base = {}
    for n in range(1,len(PACKS)+1):
        for stage in (1,2):
            for key,spec in drawings(n,stage).items():
                ref = target(spec)
                if not assess(ref,ref)["passed"] or assess(target(drawings(n,stage-1)[key]),ref)["passed"]:
                    raise ValueError(f"control failure: {n}/{stage}/{key}")
        for arm in ARMS:
            checks = evaluate(root,n,arm,0,root/f"check-{n}-{arm}")
            if not all(c["passed"] for c in checks.values()):
                raise ValueError({k:v for k,v in checks.items() if not v["passed"]})
            for f in (root/str(n)/arm/"base").iterdir():
                base[str(f.relative_to(root))] = sha(f)
    put(root/"freeze.json",dict(hashes=hashes(root),bases=base,model="gpt-6.3-astra",effort="medium"))
    print("48 native seeds, 32 positive controls and 32 stale negatives passed")


def verify(root,n,stages):
    manifest = json.loads((root/"freeze.json").read_text())
    if manifest["hashes"] != hashes(root):
        raise ValueError("frozen sources or binaries changed")
    for name,digest in manifest["bases"].items():
        if sha(root/name) != digest:
            raise ValueError(f"modified source {name}")
    for arm in ARMS:
        d = root/str(n)/arm
        if (sha(d/"author.py") != sha(HERE/"author.py") or
                (d/"task.txt").read_text()!=instructions(arm) or (d/"arm.txt").read_text()!=tool(arm)):
            raise ValueError("changed task or runner")
        for i in stages:
            if json.loads((d/(STAGES[i]+".json")).read_text())!=requests(n,i):
                raise ValueError("changed instructions")
            verify_stage(d,STAGES[i])


def grade(root,n,out):
    verify(root,n,(1,2))
    sys.path.insert(0,str(root/"sdk"))
    out.mkdir()
    report = {}
    for arm in ARMS:
        report[arm] = {}
        folder = root/str(n)/arm
        previous = evaluate(root,n,arm,0,out/(arm+"-base"))
        if not all(c["passed"] for c in previous.values()):
            raise ValueError("invalid initial asset")
        for i in (1,2):
            stage = STAGES[i]
            record = metrics(folder,stage,360)
            events = [json.loads(s) for s in (folder/"events.jsonl").read_text().splitlines()]
            clock = [e for e in events if e["stage"]==stage and e["event"] in ("attempt","exit")]
            if [r["event"] for r in clock]!=["attempt","exit"]*record["attempts"]:
                raise ValueError("unmatched execution")
            record["execution"] = sum((b["time_ns"]-a["time_ns"])/1e9
                                      for a,b in zip(clock[::2],clock[1::2]))
            cases = evaluate(root,n,arm,i,out/(arm+"-"+stage),previous)
            for key in cases:
                suffix = ".blend" if arm=="c" else ".native.json"
                if key+suffix not in record["files"]:
                    cases[key] = dict(passed=False,error="missing sealed native")
            previous = cases
            ok = all(c["passed"] for c in cases.values()) and record["within_budget"]
            report[arm][stage] = dict(record,cases=cases,accepted=ok,
                                      charged_seconds=record["seconds"] if ok else 360)
            print(arm,stage,round(record["seconds"],2),[k for k,v in cases.items() if not v["passed"]])
    put(out/"score.json",report)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action",choices=("freeze","release","grade"))
    p.add_argument("root",type=Path)
    p.add_argument("--binary",type=Path)
    p.add_argument("--group",type=int,choices=range(1,len(PACKS)+1))
    p.add_argument("--out",type=Path)
    args = p.parse_args()
    root = args.root.resolve()
    if args.action=="freeze":
        freeze(root,args.binary.resolve(strict=True))
    elif args.action=="release":
        verify(root,args.group,(1,))
        for arm in ARMS:
            put(root/str(args.group)/arm/"second.json",requests(args.group,2))
    else:
        grade(root,args.group,args.out.resolve())
