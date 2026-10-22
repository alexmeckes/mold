#!/usr/bin/env python3
"""Read-only public JSONL cable-cap contact measurements on the final native asset.
This checks cap vertices only, not global clearance or penetration depth.
"""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess

parser = argparse.ArgumentParser()
parser.add_argument("document", type=Path)
parser.add_argument("--manifest", type=Path, default=Path(__file__).with_name("assembly.json"))
parser.add_argument("--output", type=Path, required=True)
args = parser.parse_args()
request_output = args.output.with_name(args.output.stem + "-requests.json")
if any(path.exists() or path.is_symlink() for path in [args.output, request_output]):
    parser.error("Use fresh output paths; attachment reports and request evidence are immutable")
repo = Path(__file__).resolve().parents[2]
cli = repo / "target/release/mesh-cli"
process = subprocess.Popen([str(cli), "run", "--reference"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
records = []
def call(request):
    process.stdin.write(json.dumps(request) + "\n")
    process.stdin.flush()
    response = json.loads(process.stdout.readline())
    records.append(dict(request=request, response=response))
    if not response["ok"]:
        raise RuntimeError(response)
    return response["result"]
def f32(value):
    return struct.unpack("<f", struct.pack("<f", value))[0]
def transform(frame, position):
    result = []
    for row, translation in zip(frame["rotation"], frame["translation"]):
        total = f32(0)
        for weight, coordinate in zip(row, position):
            total = f32(total + f32(f32(weight) * f32(coordinate)))
        result.append(f32(f32(translation) + total))
    return result
sha = lambda path: hashlib.sha256(path.read_bytes()).hexdigest()
try:
    loaded = call(dict(command="load", path=str(args.document.resolve()), expected_revision=0))
    revision = loaded["revision"]
    parameter_values = {name: spec["value"] for name, spec in (loaded.get("program") or {}).get("parameters", {}).items()}
    body = call(dict(command="extract_region", selection="body_part.faces", cap="open"))["mesh"]
    resolved = call(dict(command="assemble", assembly=json.loads(args.manifest.read_text())))["assembly"]
    instance = next(i for i in resolved["instances"] if i["name"] == "cable")
    cable = resolved["parts"][instance["part"]]["mesh"]
    caps = [(face_id, face) for face_id, face in cable["faces"].items() if face.get("quad_diagonal") is None]
    if len(caps) != 2:
        raise RuntimeError("Expected the two original unretopologized MultiSweep polygon caps")
    reports = []
    maximum = 0.0
    for face_id, face in caps:
        samples = []
        for vertex in face["vertices"]:
            position = transform(instance["frame"], cable["vertices"][str(vertex)])
            result = call(dict(command="nearest", point=position))
            assert result["revision"] == revision, "Read-only query mutated revision"
            hit = result["hit"]
            if hit is None or str(hit["face"]) not in body["faces"]:
                raise RuntimeError(f"Cap vertex {vertex} nearest hit does not belong to body_part.faces: {hit}")
            maximum = max(maximum, hit["distance"])
            samples.append(dict(vertex=vertex, position=position, hit=hit))
        center = [sum(s["position"][k] for s in samples) / len(samples) for k in range(3)]
        reports.append(dict(face=face_id, vertex_mean=center, samples=samples, max_distance=max(s["hit"]["distance"] for s in samples)))
    report = dict(passed=maximum <= 2e-6, distance_tolerance=2e-6, max_distance=maximum,
                  document=str(args.document.resolve()), document_sha256=sha(args.document),
                  manifest_sha256=sha(args.manifest), cli_sha256=sha(cli), revision=revision, parameter_values=parameter_values,
                  caps=reports, query_backend="reference session for read-only native loading and queries; no geometry regeneration",
                  claim="Approximate nearest-point contact at represented f32 assembled cable cap vertices; every hit belongs to body_part.faces. No global clearance, solid containment or penetration-depth guarantee.")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n")
    request_output.write_text(json.dumps(records, indent=2) + "\n")
    print(json.dumps({key: report[key] for key in ["passed", "max_distance", "distance_tolerance"]}))
finally:
    process.stdin.close()
    if process.wait(timeout=30) != 0:
        raise RuntimeError("CLI exited unsuccessfully")
if not report["passed"]:
    raise SystemExit(1)
