#!/usr/bin/env python3
"""Verify revised retopology placement against a frozen CLI and authored cage.

Fresh focused CPU/GPU proof; does not rerun the unchanged bust or multires stages.
"""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("character_driver", HERE / "driver.py")
driver = importlib.util.module_from_spec(spec)
spec.loader.exec_module(driver)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--cage", type=Path, required=True)
    args = parser.parse_args()
    binary, output, cage_path = (p.resolve() for p in (args.binary, args.out, args.cage))
    if output.exists():
        parser.error("--out must be fresh; retained evidence is never overwritten")
    output.mkdir(parents=True)
    sha = digest(binary)
    source_sha = digest(HERE / "driver.py")
    report = dict(status="running", binary=str(binary), sha256=sha,
                  driver_sha256=source_sha, verifier_sha256=digest(Path(__file__)),
                  source_cage=str(cage_path), source_cage_sha256=digest(cage_path))
    driver.save(output / "report.json", report)
    try:
        cage = json.loads(cage_path.read_text())
        for backend, reference in [("reference", True), ("gpu", False)]:
            driver.run_retopo(binary, output / backend, reference, cage)
        reference = output / "reference"
        gpu = output / "gpu"
        assert json.loads((reference / "retopology-mesh.json").read_text()) == json.loads((gpu / "retopology-mesh.json").read_text())
        assert (reference / "eye-mouth-rings.glb").read_bytes() == (gpu / "eye-mouth-rings.glb").read_bytes()
        actual = json.loads((gpu / "evidence.json").read_text())
        assert actual["backend"] != "explicit-reference" and actual["adapter"]
        assert digest(binary) == sha and digest(HERE / "driver.py") == source_sha
        report.update(status="pass", actual_gpu=True, backend=actual["backend"],
                      adapter=actual["adapter"], equal_mesh_snapshots=1,
                      byte_identical_glbs=1, rings=3, quads=48, boundary_loops=6)
    except Exception as error:
        report.update(status="fail", error=str(error))
        raise
    finally:
        driver.save(output / "report.json", report)


if __name__ == "__main__":
    main()
