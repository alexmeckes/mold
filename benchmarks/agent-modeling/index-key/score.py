"""Score one index-key attempt from the relay events, agent rollout and native file."""
import argparse
from datetime import datetime
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from grade import check

sys.path.insert(0, str(Path(__file__).resolve().parents[1]/"enclosure"))
from usage import summarize


def timestamp(s):
    return datetime.fromisoformat(s.replace("Z", "+00:00"))


def run(binary, requests):
    proc = subprocess.run([binary, "run", "--reference"],
                          input="".join(json.dumps(r)+"\n" for r in requests),
                          text=True, capture_output=True, check=True)
    replies = [json.loads(line) for line in proc.stdout.splitlines()]
    if len(replies) != len(requests) or not all(r["ok"] for r in replies):
        raise ValueError(f"replay failed: {[r.get('error') for r in replies]}")
    return replies


def export(path):
    return {"command":"export_obj","path":str(path),"units":"metres",
            "metres_per_model_unit":0.001,"triangulated":True}


def audit_native(binary, native, submitted, tmp):
    definition = json.loads(native.read_text())["payload"]["content"]["program"]["definition"]
    load = {"command":"load","path":str(native),"expected_revision":0}
    out = tmp/"native.obj"
    run(binary, [load, export(out)])
    # Compare parsed oriented triangles; OBJ formatting and indexing can vary.
    from grade import plate
    def geometry(path):
        t = plate.Mesh.read(path).t
        oriented = []
        for tri in t:
            a,b,c = map(tuple,tri)
            oriented.append(min((a,b,c),(b,c,a),(c,a,b)))
        return sorted(oriented)
    if geometry(out) != geometry(submitted):
        raise ValueError("native reopen differs from submitted triangles")
    revision = json.loads(native.read_text())["payload"]["revision"]
    for name, param in definition["parameters"].items():
        if abs(param["value"] - 6) > 1e-6:
            continue
        new_value = max([param["min"],param["max"]], key=lambda x: abs(x-6))
        new_value = max(5, min(7, new_value))
        if abs(new_value-6) <= .4:
            continue
        request = {"command":"apply","expected_revision":revision,"request_id":"score-thickness-edit",
                   "commands":[{"command":"set_parameters","values":{name:new_value}}]}
        try:
            run(binary,[load,request,export(out)])
            check(out, new_value)
        except ValueError:
            continue
        return {"reopened_triangles_equal":True,"edited_parameter":name,"verified_thickness_mm":new_value}
    raise ValueError("could not independently verify editable thickness")


def capture_usage(rollout):
    usage, = summarize(rollout)
    calls = []
    with rollout.open() as stream:
        for line in stream:
            row = json.loads(line)
            if row["type"] == "response_item" and row["payload"].get("type") in ("function_call", "custom_tool_call"):
                calls.append(row["timestamp"])
    return {"usage": usage, "calls_utc": calls}


def score(arm, metrics, binary):
    events = [json.loads(line) for line in (arm/"events.jsonl").read_text().splitlines()]
    usage = metrics["usage"]
    start = timestamp(usage["started_utc"])
    seed = events[0]
    assert not seed["ok"] and seed["request"] == {"command":"describe_operation","operation":"profile_solid"}
    tools = [timestamp(t) for t in metrics["calls_utc"]]
    def timing(i):
        at = timestamp(events[i]["received"])
        return {"seconds_from_start":round((at-start).total_seconds(),3),
                "seconds_from_lookup":round((at-timestamp(seed["received"])).total_seconds(),3),
                "agent_tool_calls":sum(t<=at for t in tools),"jsonl_requests":i+1}
    data = {"submission":usage,"seed_had_example":"example_request" in seed["diagnostic"],
            "describe_task_calls":sum(e["request"] is not None and e["request"].get("command")=="describe_task" for e in events),
            "jsonl_requests_total":len(events)}
    with tempfile.TemporaryDirectory(dir=arm) as temp:
        tmp = Path(temp)
        for i,e in enumerate(events):
            if not e["ok"] or e["request"]["command"] not in ("apply","commit"):
                continue
            # Contestants work in fresh processes. Replay the request prefix for
            # this process only, omitting read-only queries and file publications.
            prefix = [x["request"] for x in events[:i+1] if x["pid"]==e["pid"] and x["ok"] and
                      x["request"]["command"] in ("apply","load","prepare","commit","undo","redo")]
            out = tmp/"edit.obj"
            run(binary,[*prefix,export(out)])
            data.setdefault("first_accepted",timing(i))
            try:
                grade = check(out)
            except ValueError:
                continue
            data["first_correct"] = {**timing(i),**grade}
            break
        submitted = arm/"key.obj"
        data["submitted_grade"] = check(submitted)
        data["native_audit"] = audit_native(binary,arm/"key.mesh.json",submitted,tmp)
    data["file_sha256"] = {name:hashlib.sha256((arm/name).read_bytes()).hexdigest()
                           for name in ("key.mesh.json","key.obj","events.jsonl")}
    return data


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("arm",type=Path)
    p.add_argument("telemetry", type=Path, help="recorded content-free metrics JSON, or raw rollout JSONL")
    p.add_argument("--binary", type=Path, required=True)
    a = p.parse_args()
    if a.telemetry.suffix == ".jsonl":
        metrics = capture_usage(a.telemetry)
    else:
        metrics = json.loads(a.telemetry.read_text())
    print(json.dumps(score(a.arm.resolve(), metrics, a.binary.resolve()), indent=2))
