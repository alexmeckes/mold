#!/usr/bin/env python3
"""Isolated paired public ordinary-session assay; never overwrites evidence.

Run from workspace root. Binary paths must be frozen release CLI copies. Loading
is outside current-mesh timings. Optional native-load timings include unchanged
retained history and are explicitly a different scope. No weaker quality policy.
"""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import statistics
import struct
import subprocess
import time

HERE = Path(__file__).resolve().parent

def sha(data):
    return hashlib.sha256(data).hexdigest()

def wire(request):
    return json.dumps(request, separators=(",", ":"), allow_nan=False).encode() + b"\n"

def assert_mesh(actual, expected):
    # Serde may render a represented f32 integral coordinate with or without a
    # decimal point. Interpret those numeric position/attribute leaves as f32.
    def same(a, b):
        if isinstance(a, dict) and isinstance(b, dict):
            return a.keys() == b.keys() and all(same(a[k], b[k]) for k in a)
        if isinstance(a, list) and isinstance(b, list):
            return len(a) == len(b) and all(same(x, y) for x, y in zip(a, b))
        if type(a) in (int, float) and type(b) in (int, float):
            if type(a) is int and type(b) is int:
                return a == b
            return struct.pack("<f", a) == struct.pack("<f", b)
        return type(a) is type(b) and a == b
    assert same(actual, expected), "source topology/attributes/f32 coordinate bits changed"

class Session:
    def __init__(self, binary, out, label):
        self.log = (out / (label + ".jsonl")).open("wb")
        self.err = (out / (label + ".stderr")).open("wb")
        self.proc = subprocess.Popen([str(binary), "run", "--reference"],
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.err)

    def request(self, encoded):
        # Caller encodes before the clock. Includes pipe transport, CLI command,
        # complete response and JSON parsing; excludes disk writes and hashing.
        start = time.perf_counter_ns()
        self.proc.stdin.write(encoded)
        self.proc.stdin.flush()
        raw = self.proc.stdout.readline()
        response = json.loads(raw)
        elapsed = time.perf_counter_ns() - start
        self.log.write(json.dumps({"request": json.loads(encoded), "response": response},
                                  separators=(",", ":")).encode() + b"\n")
        assert response.get("ok") is True, response
        return elapsed, raw, response["result"]

    def close(self):
        self.proc.stdin.close()
        try:
            assert self.proc.wait(timeout=20) == 0
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait()
            raise
        finally:
            self.log.close()
            self.err.close()

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", required=True, type=Path)
    parser.add_argument("--candidate", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--repeats", type=int, default=5)
    parser.add_argument("--fixture", choices=["all", "forearm", "head", "doorway", "head1376"], default="all")
    parser.add_argument("--operation", choices=["all", "quality", "intersections"], default="all")
    parser.add_argument("--include-native-load", action="store_true")
    args = parser.parse_args()
    assert 1 <= args.repeats <= 9
    binaries = {name: path.resolve(strict=True) for name, path in
                [("baseline", args.baseline), ("candidate", args.candidate)]}
    assert binaries["baseline"] != binaries["candidate"]
    args.out.mkdir(parents=True, exist_ok=False)
    items = json.loads((HERE / "fixtures.json").read_text())
    summary = {"executor": "cpu_diagnostic", "warmups_per_operation": 1,
               "order": "alternating paired baseline/candidate", "repeats": args.repeats,
               "policy": "unchanged default quality options; unchanged full contact audit",
               "binary_sha256": {name: sha(path.read_bytes()) for name, path in binaries.items()},
               "fixtures": []}
    for item in items:
        if args.fixture != "all" and item["name"] != args.fixture:
            continue
        out = args.out / item["name"]
        out.mkdir()
        mesh_bytes = Path(item["mesh"]).read_bytes()
        native_bytes = Path(item["native"]).read_bytes()
        assert sha(mesh_bytes) == item["mesh_sha256"]
        assert sha(native_bytes) == item["native_sha256"]
        native_bytes = gzip.decompress(native_bytes) if item["native"].endswith(".gz") else native_bytes
        assert sha(native_bytes) == item["native_json_sha256"]
        native = json.loads(native_bytes)
        mesh = json.loads(mesh_bytes)
        assert_mesh(native["payload"]["content"]["mesh"], mesh)
        assert native["payload"]["revision"] == item["revision"]
        assert sum(f.get("quad_diagonal") is not None for f in mesh["faces"].values()) == item["quads"]
        frozen_path = (out / "frozen.native.json").resolve()
        frozen_path.write_bytes(native_bytes)
        (out / "frozen.mesh.json").write_bytes(mesh_bytes)
        sessions = {name: Session(binary, out, name) for name, binary in binaries.items()}
        record = {"source": item, "operations": {}}
        try:
            for session in sessions.values():
                _, _, status = session.request(wire({"command": "inspect", "detail": "compact"}))
                session.request(wire({"command": "load", "expected_revision": status["revision"],
                                      "path": str(frozen_path), "detail": "compact"}))
                _, _, current = session.request(wire({"command": "get_mesh"}))
                assert_mesh(current["mesh"], mesh)
            requests = []
            if args.operation in ("all", "quality"):
                requests.append(("current_mesh_quality", {"command": "inspect_mesh_quality",
                                  "expected_revision": item["revision"], "options": {}}))
            if args.operation in ("all", "intersections"):
                requests.append(("current_mesh_full_contact", {"command": "intersections"}))
            if args.include_native_load:
                requests.append(("native_load_with_retained_history", {"command": "load",
                    "expected_revision": item["revision"], "path": str(frozen_path), "detail": "compact"}))
            for name, request in requests:
                encoded = wire(request)
                samples = {"baseline": [], "candidate": []}
                control = None
                response_hash = None
                for repetition in range(-1, args.repeats):
                    order = ["baseline", "candidate"] if repetition % 2 else ["candidate", "baseline"]
                    for label in order:
                        ns, raw, _ = sessions[label].request(encoded)
                        if control is None:
                            control = raw
                            response_hash = sha(raw)
                            (out / (name + ".control.json")).write_bytes(raw)
                        assert raw == control, (name, label, repetition, "public response changed")
                        if repetition >= 0:
                            samples[label].append(ns)
                medians = {label: statistics.median(ns) / 1e6 for label, ns in samples.items()}
                record["operations"][name] = {"request": request, "response_sha256": response_hash,
                    "samples_ns": samples, "median_ms": medians,
                    "candidate_over_baseline": medians["candidate"] / medians["baseline"]}
            final_raw = []
            for session in sessions.values():
                _, raw, current = session.request(wire({"command": "get_mesh"}))
                assert_mesh(current["mesh"], mesh)
                final_raw.append(raw)
            assert final_raw[0] == final_raw[1], "final exact serialized mesh mismatch"
            record["final_get_mesh_sha256"] = sha(final_raw[0])
        finally:
            for session in sessions.values():
                session.close()
        summary["fixtures"].append(record)
        (args.out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(json.dumps(summary, indent=2))

if __name__ == "__main__":
    main()
