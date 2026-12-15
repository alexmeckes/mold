"""Untimed-policy development replay using native sources from the first confirmation.

The measured interval covers the edit request including its source inspection.
This is a scripted diagnostic, not an agent benchmark. Run from workspace root.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import time

ROOT = Path(__file__).resolve().parents[3]
BENCH = ROOT / "benchmarks/agent-modeling"
sys.path.insert(0, str(ROOT / "sdk/python"))
from mesh_kernel import Client
from mesh_polygon import PolygonDocument


def elbow(x, y, z):
    radius = math.hypot(x, z)
    return x + 0.15 * x / radius, y, z + 0.15 * z / radius


def terrain(x, y, z):
    return x, y, z + 0.10 * math.exp(-((x - 0.65) ** 2 / 0.20 + (y + 0.30) ** 2 / 0.30))


def hood(x, y, z):
    # On the base ellipsoid, sin(p)*cos(t) follows from the preserved Y and Z.
    cheek = max(0., 1. - (z / 0.35) ** 2 - (y / 0.20) ** 2) ** 2
    return x + math.copysign(0.03 * cheek, x), y, z


def flag(x, y, z):
    t = (x + 0.60) / 1.20
    u = z / (-1. + 0.12 * math.cos(3. * math.pi * t))
    return x, 0.14 * u * math.sin(2. * math.pi * t) + 0.025 * u ** 2, z


CASES = {"c02": elbow, "c04": terrain, "c05": hood, "c06": flag}


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def replay(case, args):
    directory = args.out / case
    directory.mkdir()
    source = directory / "input.mesh"
    archive = BENCH / f"confirmation-results/v1/{case}-kernel.tar.gz"
    with tarfile.open(archive) as bundle, source.open("xb") as output:
        with bundle.extractfile("initial/native.mesh.json") as original:
            shutil.copyfileobj(original, output)
    initial_hash = sha(source)
    baseline = json.loads((archive.parent / f"{case}-kernel.json").read_text())
    assert initial_hash == baseline["initial"]["hashes"]["native.mesh.json"]
    revised = directory / "revised.mesh"
    exported = directory / "revised.obj"
    with Client(args.binary, reference=True) as client:
        mesh = PolygonDocument(client)
        mesh.load(source)
        before = mesh.inspect()
        start = time.monotonic()
        mesh.map_vertices(CASES[case], count=before["mesh"]["vertices"],
                          max_rounding_error=1e-7)
        elapsed = time.monotonic() - start
        after = mesh.inspect()
        assert before["document_id"] == after["document_id"]
        assert after["revision"] == before["revision"] + 1
        assert before["mesh"]["vertex_details"].keys() == after["mesh"]["vertex_details"].keys()
        mesh.save(revised)
        mesh.export_obj(exported)
    reopened = directory / "reopened.obj"
    with Client(args.binary, reference=True) as client:
        mesh = PolygonDocument(client)
        mesh.load(revised)
        assert mesh.inspect()["mesh"] == after["mesh"]
        mesh.export_obj(reopened)
    assert sha(reopened) == sha(exported) and sha(source) == initial_hash
    grade = directory / "grade.json"
    subprocess.run([sys.executable, BENCH / "confirmation-v1/grade.py", "--case", case,
                    "--stage", "revised", "--input", reopened, "--out", grade], check=True)
    return {"case": case, "source_sha256": initial_hash, "export_sha256": sha(exported),
            "vertices": before["mesh"]["vertices"], "reference_edit_seconds": round(elapsed, 3),
            "one_native_revision": True, "reopened_native_geometry_equal": True,
            "identical_reexport": True, "grade": json.loads(grade.read_text())}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--cases", choices=CASES, nargs="+", default=list(CASES))
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    summary = {"binary_sha256": sha(args.binary), "runs": []}
    for case in args.cases:
        summary["runs"].append(replay(case, args))
        (args.out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
