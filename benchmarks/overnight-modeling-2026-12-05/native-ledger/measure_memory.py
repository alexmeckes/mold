"""Process-peak memory on an archived 21 MiB character head, with full published mesh verification."""
import argparse
import hashlib
import json
import re
import statistics
import subprocess
from pathlib import Path

HEAD = Path("artifacts/subdivision-topology-tools/head-final/reference/head-smooth-level-2.native.json")


def commands(rows):
    return b"".join(json.dumps(row, separators=(",", ":")).encode() + b"\n" for row in rows)


def protocol(binary, rows, timed=False):
    args = [str(binary), "run", "--reference"]
    if timed:
        args = ["/usr/bin/time", "-l", *args]
    run = subprocess.run(args, input=commands(rows), capture_output=True, check=True)
    results = [json.loads(line) for line in run.stdout.splitlines()]
    assert len(results) == len(rows) and all(item["ok"] for item in results), results[-1]
    return run.stdout, results, run.stderr.decode()


def run(args):
    args.out.mkdir(parents=True, exist_ok=False)
    binaries = [args.baseline.resolve(), args.candidate.resolve()]
    original = HEAD.resolve()
    archived = json.loads(original.read_bytes())["payload"]
    current = (args.out / "current-capabilities.native.json").resolve()
    def load(path):
        return dict(command="load", expected_revision=0, path=str(path), detail="compact")
    protocol(binaries[0], [load(original), dict(command="save_compact", path=str(current))])
    sources = {"archived": original, "current_prefix": current}
    report = {}
    for label, source in sources.items():
        rows = [load(source), dict(command="get_mesh"), dict(command="inspect", detail="compact")]
        measurements = [[], []]
        matched = None
        for pair in range(args.pairs):
            for index in ([0, 1] if pair % 2 == 0 else [1, 0]):
                raw, results, trace = protocol(binaries[index], rows, timed=True)
                digest = hashlib.sha256(raw).hexdigest()
                if matched is None:
                    matched = digest
                assert matched == digest
                mesh = results[1]["result"]["mesh"]
                assert mesh == archived["content"]["mesh"] and len(mesh["faces"]) == 1376
                rss = re.search(r"^\s*(\d+)\s+maximum resident set size\s*$", trace, re.MULTILINE)
                peak = re.search(r"^\s*(\d+)\s+peak memory footprint\s*$", trace, re.MULTILINE)
                assert rss, trace[-1200:]
                measurements[index].append(dict(rss_bytes=int(rss[1]), footprint_bytes=int(peak[1]) if peak else None))
        report[label] = dict(source_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),
            source_bytes=source.stat().st_size, capability_count=len(json.loads(source.read_bytes())["payload"]["capabilities"]),
            full_responses_sha256=matched, observations=measurements,
            median_rss_bytes=[statistics.median(r["rss_bytes"] for r in lane) for lane in measurements])
    summary = dict(policy="Darwin /usr/bin/time -l on fresh mesh-cli run --reference processes. Each loads the fixed head, returns the entire mesh, and inspects compact state. Process peak RSS includes startup and serialization. Response bytes match within each source. The second source is the baseline's compact re-save with its full current capability prefix.",
        binaries_sha256=[hashlib.sha256(b.read_bytes()).hexdigest() for b in binaries], pairs=args.pairs, results=report)
    (args.out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("baseline", "candidate", "out"):
        parser.add_argument("--" + field, type=Path, required=True)
    parser.add_argument("--pairs", type=int, default=3)
    run(parser.parse_args())
