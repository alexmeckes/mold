#!/usr/bin/env python3
"""Audit retained character workflow evidence without rerunning modeling.

The initial retopology placement had a recorded one-ULP backend difference.
Only that scenario is replaced by the explicit, separately retained revised run.
"""
import argparse
import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read(path):
    return json.loads(path.read_text())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.out.exists():
        parser.error("--out must be a fresh file")
    initial = read(HERE / "verified/report.json")
    revised = read(HERE / "retopo-revised/report.json")
    skin = read(HERE / "skin-verified/report.json")
    assert initial["executors"] == ["reference", "gpu"]
    assert initial["status"] == "fail" and "retopo/retopology-mesh.json differs" in initial["error"]
    assert digest(HERE / "driver-initial.py") == initial["driver_sha256"]
    assert revised["status"] == skin["status"] == "pass"
    assert initial["sha256"] == revised["sha256"] == skin["sha256"]
    assert digest(HERE / "driver.py") == revised["driver_sha256"]
    assert digest(HERE / "verify-retopo.py") == revised["verifier_sha256"]
    assert digest(HERE / "verify-skin.py") == skin["driver_sha256"]
    assert digest(HERE / "verified/reference/bust/regenerated-mesh.json") == revised["source_cage_sha256"]
    assert digest(HERE / "verified/gpu/bust/stylized-bust.native.json") == skin["checkpoint_sha256"]
    snapshots, derived, glbs, evidence = [], [], [], {}
    for root, scenarios in [(HERE / "verified", ["bust", "draw", "density", "flow"]),
                            (HERE / "retopo-revised", [""])]:
        for scenario in scenarios:
            a, b = root / "reference" / scenario, root / "gpu" / scenario
            cpu, gpu = read(a / "evidence.json"), read(b / "evidence.json")
            assert cpu["backend"] == "explicit-reference"
            assert gpu["backend"] != "explicit-reference" and gpu["adapter"]["backend"] == "Metal"
            evidence[str(b.relative_to(HERE))] = gpu["adapter"]
            for path in sorted(a.glob("*-mesh.json")):
                assert read(path) == read(b / path.name), path
                snapshots.append(str(path.relative_to(HERE)))
            for path in sorted(a.glob("*-preview.json")):
                assert read(path) == read(b / path.name), path
                derived.append(str(path.relative_to(HERE)))
            for path in sorted(a.glob("*.glb")):
                other = b / path.name
                assert path.read_bytes() == other.read_bytes(), path
                for model in [path, other]:
                    validation = read(Path(str(model) + ".validation.json"))
                    assert validation["input_sha256"] == digest(model)
                    assert validation["issues"]["numErrors"] == validation["issues"]["numWarnings"] == 0
                glbs.append(str(path.relative_to(HERE)))
    assert len(snapshots) == 9 and len(derived) == 3 and len(glbs) == 5
    assert skin["validator"]["errors"] == skin["validator"]["warnings"] == 0
    for audit in ["schema-audit", "example-audit"]:
        report = read(HERE / audit / "report.json")
        assert report["status"] == "pass" and report["binary_sha256"] == initial["sha256"]
    report = dict(status="pass", scope="retained modeling, derived surfaces, skin/export, schemas and examples; workspace suite recorded separately",
                  binary_sha256=initial["sha256"], verifier_sha256=digest(Path(__file__)),
                  exact_mesh_snapshots=snapshots, exact_derived_previews=derived,
                  byte_identical_glb_pairs=glbs, validated_static_glbs=10,
                  skin_report="skin-verified/report.json", actual_adapters=evidence,
                  initial_attempt="verified/report.json", corrected_retopology="retopo-revised/report.json")
    args.out.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
