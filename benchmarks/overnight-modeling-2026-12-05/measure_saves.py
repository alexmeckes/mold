"""Measure actual warm CPU reference asset saves with identical policy and wire calls."""
import argparse
from contextlib import ExitStack
import hashlib
import json
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


def sha(path):
    with path.open('rb') as source:
        digest = hashlib.sha256()
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
        return digest.hexdigest()


def call(process, **request):
    payload = json.dumps(request, separators=(',', ':')).encode() + b'\n'
    start = time.perf_counter_ns()
    process.stdin.write(payload)
    process.stdin.flush()
    line = process.stdout.readline()
    elapsed = (time.perf_counter_ns() - start) / 1e6
    result = json.loads(line)
    if not result["ok"]:
        raise RuntimeError(result)
    return result["result"], elapsed


def run(args):
    items = json.loads(args.inputs.read_text())
    variants = {"baseline": args.baseline.resolve()}
    if args.candidate:
        variants["candidate"] = args.candidate.resolve()
    report = {"rounds": args.rounds, "binary_sha256": {v: sha(p) for v, p in variants.items()},
              "executor": "CPU reference, persistent JSONL, same real path and command; one warmup then alternating order", "cases": {}}
    for item in items:
        source = Path(item["path"])
        if sha(source) != item["sha256"]:
            raise RuntimeError("fixture changed")
        with tempfile.TemporaryDirectory(dir=args.out.parent) as folder, ExitStack() as stack:
            sessions = {}
            before = {}
            for variant, binary in variants.items():
                p = stack.enter_context(subprocess.Popen([binary, 'run', '--reference'], stdin=subprocess.PIPE, stdout=subprocess.PIPE))
                stack.callback(p.stdin.close)
                sessions[variant] = p
                call(p, command="asset_load", expected_revision=0, path=str(source))
                before[variant] = call(p, command="asset_inspect")[0]
            assert all(v == before["baseline"] for v in before.values())
            result = {"fixture_sha256": item["sha256"], "commands": {}}
            for cmd in ("asset_save", "asset_save_compact"):
                path = Path(folder) / "output.asset.json"
                samples = {v: [] for v in variants}
                hashes = set()
                for i in range(args.rounds + 1):
                    for v in (list(variants) if i % 2 else list(reversed(variants))):
                        _, elapsed = call(sessions[v], command=cmd, path=str(path))
                        if i == 0 or i == args.rounds:
                            hashes.add(sha(path))
                        if i:
                            samples[v].append(elapsed)
                assert len(hashes) == 1, "checkpoint bytes differ"
                result["commands"][cmd] = {"ms": samples, "median_ms": {v: statistics.median(xs) for v, xs in samples.items()},
                                           "checkpoint_sha256": hashes.pop(), "bytes": path.stat().st_size}
            for v, p in sessions.items():
                assert call(p, command="asset_inspect")[0] == before[v]
            report["cases"][item["name"]] = result
            print(item["name"], {k:x["median_ms"] for k,x in result["commands"].items()}, flush=True)
    args.out.write_text(json.dumps(report, indent=2) + '\n')


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for arg in ("baseline", "inputs", "out"):
        parser.add_argument("--" + arg, type=Path, required=True)
    parser.add_argument("--candidate", type=Path)
    parser.add_argument("--rounds", type=int, default=8)
    run(parser.parse_args())
