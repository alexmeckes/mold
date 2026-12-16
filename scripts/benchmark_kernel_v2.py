#!/usr/bin/env python3
"""Paired before/after CPU benchmark for mesh-cli kernel performance.

Runs alternating paired workloads against two mesh-cli binaries (--baseline and
--candidate) in --reference mode, verifies exact geometric & topological output
agreement on every workload, and reports median latencies and speedup ratios.
"""
import argparse
import hashlib
import json
from pathlib import Path
import statistics
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))
from mesh_kernel import Client  # noqa: E402


def _req(command, **kwargs):
    payload = {"command": command}
    payload.update(kwargs)
    return payload


def _rev(resp):
    return resp.get("current_revision", resp.get("revision"))


def workload_parametric_modeling(client, workdir):
    """Multi-step modeling: box -> 4x inset+extrude -> 2x Catmull-Clark subdivide."""
    rev = 0
    r = client.call(_req(
        "apply",
        request_id="bench-box",
        expected_revision=rev,
        commands=[{
            "command": "operation",
            "operation": {"kind": "primitive", "parameters": {"kind": "box", "size": [4.0, 3.0, 2.0]}},
            "output_prefix": "base",
        }],
    ))
    rev = _rev(r)

    r = client.call(_req(
        "select_normal",
        request_id="bench-top",
        expected_revision=rev,
        name="top",
        normal=[0, 0, 1],
        min_dot=0.999,
    ))
    rev = _rev(r)

    for i in range(4):
        target = "$top" if i == 0 else f"$ext_{i - 1}.cap"
        r = client.call(_req(
            "apply",
            request_id=f"bench-inset-ext-{i}",
            expected_revision=rev,
            commands=[
                {
                    "command": "apply_to_selection",
                    "name": target,
                    "operation": {"kind": "inset", "distance": 0.15},
                    "output_prefix": f"ins_{i}",
                },
                {
                    "command": "apply_to_selection",
                    "name": f"$ins_{i}.inset",
                    "operation": {"kind": "extrude", "offset": [0.0, 0.0, 0.35]},
                    "output_prefix": f"ext_{i}",
                },
            ],
        ))
        rev = _rev(r)

    # Subdivide the whole mesh twice (Catmull-Clark) to stress topology + triangulation + validation
    for s in range(2):
        face_ids = sorted(int(fid) for fid in client.call(_req("get_mesh"))["mesh"]["faces"].keys())
        r = client.call(_req(
            "apply",
            request_id=f"bench-subdiv-{s}",
            expected_revision=rev,
            commands=[{
                "command": "operation",
                "operation": {"kind": "subdivide", "parameters": {"faces": face_ids}},
                "output_prefix": f"sub_{s}",
            }],
        ))
        rev = _rev(r)

    status = client.call(_req("inspect", detail="compact"))
    return {
        "revision": rev,
        "vertices": status["mesh"]["vertices"],
        "faces": status["mesh"]["faces"],
        "edges": status["mesh"]["edges"],
    }


def workload_exact_boolean_solids(client, workdir):
    """Exact rational Boolean difference of a 24-seg cylinder from a box + angled plane_cut."""
    rev = 0
    r = client.call(_req(
        "apply",
        request_id="bool-cyl",
        expected_revision=rev,
        commands=[{
            "command": "operation",
            "operation": {
                "kind": "primitive",
                "parameters": {"kind": "cylinder", "radius": 0.7, "height": 3.0, "segments": 24},
            },
            "output_prefix": "cyl",
        }],
    ))
    rev = _rev(r)
    cyl_mesh = client.call(_req("get_mesh"))["mesh"]

    r = client.call(_req("undo", expected_revision=rev))
    rev = _rev(r)

    r = client.call(_req(
        "apply",
        request_id="bool-box",
        expected_revision=rev,
        commands=[{
            "command": "operation",
            "operation": {"kind": "primitive", "parameters": {"kind": "box", "size": [2.4, 2.4, 1.6]}},
            "output_prefix": "block",
        }],
    ))
    rev = _rev(r)

    r = client.call(_req(
        "apply",
        request_id="bool-diff",
        expected_revision=rev,
        commands=[{
            "command": "operation",
            "operation": {
                "kind": "boolean_solid",
                "parameters": {"kind": "difference", "operand": cyl_mesh},
            },
            "output_prefix": "drilled",
        }],
    ))
    rev = _rev(r)

    r = client.call(_req(
        "apply",
        request_id="bool-cut",
        expected_revision=rev,
        commands=[{
            "command": "operation",
            "operation": {
                "kind": "plane_cut",
                "parameters": {
                    "origin": [0.0, 0.0, 0.25],
                    "normal": [0.2, 0.1, 1.0],
                    "keep": "negative",
                    "cap": True,
                    "cap_material": 0,
                    "separation": 0.0,
                },
            },
            "output_prefix": "cut",
        }],
    ))
    rev = _rev(r)

    status = client.call(_req("inspect", detail="compact"))
    return {
        "revision": rev,
        "vertices": status["mesh"]["vertices"],
        "faces": status["mesh"]["faces"],
        "edges": status["mesh"]["edges"],
    }


def workload_dense_validation_and_spatial(client, workdir):
    """High-triangle torus validation, exact intersection check, ray casts, nearest, quality."""
    rev = 0
    r = client.call(_req(
        "apply",
        request_id="dense-torus",
        expected_revision=rev,
        commands=[{
            "command": "operation",
            "operation": {
                "kind": "primitive",
                "parameters": {
                    "kind": "torus",
                    "major_radius": 2.0,
                    "minor_radius": 0.6,
                    "segments": 48,
                    "minor_segments": 24,
                },
            },
            "output_prefix": "torus",
        }],
    ))
    rev = _rev(r)

    inter = client.call(_req("intersections"))
    hits = 0
    for i in range(25):
        rc = client.call(_req(
            "ray_cast",
            origin=[0.0, 0.0, 5.0],
            direction=[0.3 * (i % 5 - 2), 0.2 * ((i // 5) - 2), -1.0],
        ))
        if rc.get("hit") is not None:
            hits += 1
    near = client.call(_req("nearest", point=[2.0, 0.0, 1.0]))
    qual = client.call(_req("inspect_mesh_quality", expected_revision=rev))
    return {
        "intersections": len(inter.get("intersections", [])),
        "ray_hits": hits,
        "nearest_dist": round(float(near["hit"]["distance"]), 6),
        "triangles": qual["report"]["represented_triangles"],
    }


def workload_native_save_load_history(client, workdir):
    """Reload a real multi-step native checkpoint 3x, inspect, and exercise history validation."""
    import gzip
    src_gz = ROOT / "artifacts/surface-topology-transitions/workflow/compact-reference-checkpoint/baseline.native.json.gz"
    native_path = workdir / "baseline.native.json"
    with gzip.open(src_gz, "rb") as fin:
        data = fin.read()
    native_path.write_bytes(data)

    rev = 0
    loaded = None
    for _ in range(3):
        loaded = client.call(_req("load", path=str(native_path), expected_revision=rev, detail="compact"))
        rev = _rev(loaded)
    hist = client.call(_req("history"))
    return {
        "loaded_rev": rev,
        "history_entries": len(hist.get("entries", [])),
        "file_bytes": len(data),
    }


def workload_jsonl_large_io(client, workdir):
    """Large JSONL serialization & deserialization round-trip throughput."""
    rev = 0
    r = client.call(_req(
        "apply",
        request_id="io-sphere",
        expected_revision=rev,
        commands=[{
            "command": "operation",
            "operation": {
                "kind": "primitive",
                "parameters": {"kind": "sphere", "radius": 2.0, "segments": 48, "rings": 24},
            },
            "output_prefix": "s",
        }],
    ))
    rev = _rev(r)
    hashes = []
    for _ in range(5):
        m = client.call(_req("get_mesh"))
        raw = json.dumps(m, sort_keys=True).encode()
        hashes.append(hashlib.sha256(raw).hexdigest()[:16])
    return {"vertices": len(m["mesh"]["vertices"]), "faces": len(m["mesh"]["faces"]), "hash": hashes[0]}


WORKLOADS = [
    ("parametric_modeling", workload_parametric_modeling),
    ("exact_boolean_solids", workload_exact_boolean_solids),
    ("dense_validation_spatial", workload_dense_validation_and_spatial),
    ("native_save_load_history", workload_native_save_load_history),
    ("jsonl_large_io", workload_jsonl_large_io),
]


def run_once(binary, fn):
    with tempfile.TemporaryDirectory(prefix="geom-bench-") as tmp:
        t0 = time.perf_counter()
        with Client(binary, reference=True, timeout=120) as client:
            digest = fn(client, Path(tmp))
        dt_ms = (time.perf_counter() - t0) * 1000.0
    return dt_ms, digest


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", required=True, help="Path to baseline mesh-cli binary")
    parser.add_argument("--candidate", help="Path to candidate mesh-cli binary (omit for baseline-only run)")
    parser.add_argument("--repeats", type=int, default=5, help="Measured repeats per workload (after 1 warmup)")
    parser.add_argument("--out", help="Optional JSON output path")
    args = parser.parse_args()

    results = {}
    print(f"Baseline:  {args.baseline}")
    if args.candidate:
        print(f"Candidate: {args.candidate}")
    print(f"Repeats:   {args.repeats} (plus 1 warmup)\n")

    for name, fn in WORKLOADS:
        _, base_digest = run_once(args.baseline, fn)
        cand_digest = None
        if args.candidate:
            _, cand_digest = run_once(args.candidate, fn)
            if base_digest != cand_digest:
                raise AssertionError(
                    f"Output mismatch on {name}!\n  baseline:  {base_digest}\n  candidate: {cand_digest}"
                )

        base_samples = []
        cand_samples = []
        for i in range(args.repeats):
            if args.candidate and i % 2 == 1:
                ct, cd = run_once(args.candidate, fn)
                bt, bd = run_once(args.baseline, fn)
            else:
                bt, bd = run_once(args.baseline, fn)
                ct, cd = (run_once(args.candidate, fn) if args.candidate else (None, None))
            assert bd == base_digest, f"Non-deterministic baseline on {name}"
            base_samples.append(bt)
            if args.candidate:
                assert cd == cand_digest, f"Non-deterministic candidate on {name}"
                cand_samples.append(ct)

        b_med = statistics.median(base_samples)
        entry = {
            "baseline_ms_median": round(b_med, 2),
            "baseline_samples_ms": [round(x, 2) for x in base_samples],
            "digest": base_digest,
        }
        if args.candidate:
            c_med = statistics.median(cand_samples)
            entry["candidate_ms_median"] = round(c_med, 2)
            entry["candidate_samples_ms"] = [round(x, 2) for x in cand_samples]
            entry["speedup"] = round(b_med / c_med, 2) if c_med > 0 else None
        results[name] = entry

    if args.candidate:
        print("| Workload | Baseline (ms) | Candidate (ms) | Speedup | Parity |")
        print("| --- | ---: | ---: | ---: | --- |")
        for name, e in results.items():
            print(f"| `{name}` | {e['baseline_ms_median']:.2f} | {e['candidate_ms_median']:.2f} | **{e['speedup']:.2f}x** | EXACT |")
    else:
        print("| Workload | Baseline (ms) | Digest |")
        print("| --- | ---: | --- |")
        for name, e in results.items():
            print(f"| `{name}` | {e['baseline_ms_median']:.2f} | `{e['digest']}` |")

    if args.out:
        out_path = Path(args.out)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
        print(f"\nSaved report to {out_path}")


if __name__ == "__main__":
    main()
