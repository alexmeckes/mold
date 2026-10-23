#!/usr/bin/env python3
"""Re-audit retained anatomy evidence without trusting recorded equality flags.

Writes one fresh JSON report. Optional --binary additionally checks the current
binary hash and its live reference schema. Without it, recorded evidence remains
verifiable after the executable has been rebuilt or removed.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = Path(__file__).resolve().parent


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read(path):
    return json.loads(path.read_text())


def recorded_path(path):
    candidate = Path(path)
    if candidate.exists():
        return candidate.resolve()
    if not candidate.is_absolute():
        return (ROOT / candidate).resolve()
    marker = "/geometry/"
    if marker in str(candidate):
        return (ROOT / str(candidate).split(marker, 1)[1]).resolve()
    return candidate


def executor(evidence, reference):
    assert (evidence["backend"] == "explicit-reference") == reference
    if reference:
        assert evidence.get("adapter") is None
    else:
        assert evidence["adapter"]["backend"] == "Metal"
        assert evidence["adapter"]["name"]
    return dict(backend=evidence["backend"], adapter=evidence.get("adapter"))


def compare_directories(reference, gpu):
    assert reference.is_dir() and gpu.is_dir()
    mesh_names = sorted(p.name for p in reference.iterdir()
                        if p.name.endswith(("-mesh.json", ".mesh.json")))
    gpu_mesh_names = sorted(p.name for p in gpu.iterdir()
                            if p.name.endswith(("-mesh.json", ".mesh.json")))
    assert mesh_names and mesh_names == gpu_mesh_names, (reference, mesh_names, gpu_mesh_names)
    mesh_pairs = []
    for name in mesh_names:
        before, after = reference / name, gpu / name
        left, right = read(before), read(after)
        assert left == right, f"Mesh pair differs: {before} / {after}"
        assert {"vertices", "edges", "faces"} <= set(left)
        canonical = json.dumps(left, sort_keys=True, separators=(",", ":")).encode()
        mesh_pairs.append(dict(reference=str(before), gpu=str(after),
                               reference_sha256=digest(before), gpu_sha256=digest(after),
                               canonical_sha256=hashlib.sha256(canonical).hexdigest(),
                               vertices=len(left["vertices"]), faces=len(left["faces"])))
    glb_names = sorted(p.name for p in reference.glob("*.glb"))
    assert glb_names and glb_names == sorted(p.name for p in gpu.glob("*.glb"))
    glb_pairs = []
    for name in glb_names:
        before, after = reference / name, gpu / name
        assert before.read_bytes() == after.read_bytes(), f"GLB pair differs: {name}"
        glb_pairs.append(dict(reference=str(before), gpu=str(after), sha256=digest(before)))
    return dict(mesh_pairs=mesh_pairs, glb_pairs=glb_pairs)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--hand", type=Path, required=True)
    parser.add_argument("--glove", type=Path, required=True)
    parser.add_argument("--surface", type=Path, required=True)
    parser.add_argument("--schema", type=Path, required=True)
    parser.add_argument("--validators", type=Path, required=True,
                        help='JSON object with files:[{path,sha256,report:<Khronos report>}]')
    parser.add_argument("--out", type=Path, required=True, help="Fresh workflow-report.json file")
    parser.add_argument("--binary", type=Path, help="Optional live executable for hash/schema verification")
    args = parser.parse_args()
    output = args.out.resolve()
    if output.exists():
        parser.error("--out must be a fresh JSON file; retained evidence is never overwritten")
    output.parent.mkdir(parents=True, exist_ok=True)
    report = dict(status="running", timestamp_utc=datetime.now(timezone.utc).isoformat(),
                  optimization="paused", driver_sha256=digest(Path(__file__)),
                  live_binary_requested=args.binary is not None)
    # Exclusive creation protects retained output even if another process races.
    with output.open("x") as stream:
        json.dump(report, stream, indent=2)
        stream.write("\n")
    try:
        roots = {name: getattr(args, name).resolve() for name in ("hand", "glove", "surface", "schema")}
        evidence = {name: read(path / "report.json") for name, path in roots.items()}
        assert all(value["status"] == "pass" for value in evidence.values())
        binary_hashes = {name: value.get("binary_sha256", value.get("sha256")) for name, value in evidence.items()}
        assert len(set(binary_hashes.values())) == 1 and None not in binary_hashes.values(), binary_hashes
        frozen_hash = next(iter(binary_hashes.values()))
        report["binary_sha256"] = frozen_hash
        report["input_reports"] = {name: dict(path=str(path / "report.json"), sha256=digest(path / "report.json")) for name, path in roots.items()}
        driver_hashes = {}
        for name, value in evidence.items():
            driver = FIXTURE / f"verify-{name}.py"
            assert digest(driver) == value["driver_sha256"], f"Recorded driver differs: {driver}"
            driver_hashes[str(driver)] = digest(driver)
        report["verified_driver_sha256"] = driver_hashes
        # The hand driver records its shared retained helper. The binary path in
        # this legacy-shaped dictionary is optional unless --binary was supplied.
        for path, expected in evidence["hand"]["input_sha256"].items():
            if expected == frozen_hash:
                continue
            resolved = recorded_path(path)
            assert digest(resolved) == expected, f"Hand input/helper changed: {resolved}"
        assert digest(roots["glove"] / "glove-source.obj") == evidence["glove"]["source_sha256"]
        surface_checks = evidence["surface"]["checks"]
        for backend in ("reference", "gpu"):
            entry = surface_checks[f"{backend}_glove"]
            native = roots["glove"] / backend / "glove.native.json"
            assert recorded_path(entry["source"]) == native.resolve()
            assert digest(native) == entry["source_sha256"]
        report["glove_surface_checkpoint_chain_verified"] = True
        comparisons = {
            "hand": compare_directories(roots["hand"] / "reference", roots["hand"] / "gpu"),
            "glove": compare_directories(roots["glove"] / "reference", roots["glove"] / "gpu"),
        }
        for case in ("fixture", "symmetry", "glove"):
            comparisons[f"surface_{case}"] = compare_directories(
                roots["surface"] / f"reference-{case}", roots["surface"] / f"gpu-{case}")
        for path in ("solver-report.json",):
            assert read(roots["hand"] / "reference" / path) == read(roots["hand"] / "gpu" / path)
        report["recomputed_pairs"] = comparisons
        report["mesh_file_pairs"] = sum(len(c["mesh_pairs"]) for c in comparisons.values())
        report["glb_file_pairs"] = sum(len(c["glb_pairs"]) for c in comparisons.values())
        report["executors"] = {
            "hand_reference": executor(read(roots["hand"] / "reference/evidence.json"), True),
            "hand_gpu": executor(read(roots["hand"] / "gpu/evidence.json"), False),
            "glove_reference": executor(evidence["glove"]["reference"], True),
            "glove_gpu": executor(evidence["glove"]["gpu"], False),
        }
        for case in ("fixture", "symmetry", "glove"):
            for backend in ("reference", "gpu"):
                report["executors"][f"surface_{backend}_{case}"] = executor(surface_checks[f"{backend}_{case}"], backend == "reference")
        validation = read(args.validators.resolve())
        expected_glbs = {str(path.resolve()) for c in comparisons.values() for pair in c["glb_pairs"]
                         for path in (Path(pair["reference"]), Path(pair["gpu"]))}
        checked, summaries = set(), []
        for value in validation["files"]:
            path = recorded_path(value["path"])
            assert str(path) not in checked, f"Duplicate GLB validation: {path}"
            checked.add(str(path))
            assert digest(path) == value["sha256"], f"Validated GLB changed: {path}"
            result = value["report"]
            assert result["validatorVersion"]
            issues = result["issues"]
            assert issues["numErrors"] == issues["numWarnings"] == 0, (path, issues)
            assert not issues.get("truncated", False)
            summaries.append(dict(path=str(path), sha256=value["sha256"], validator=result["validatorVersion"],
                                  errors=issues["numErrors"], warnings=issues["numWarnings"], infos=issues.get("numInfos", 0)))
        assert expected_glbs <= checked, f"Missing GLB validation: {expected_glbs - checked}"
        report["gltf_validation"] = dict(input=str(args.validators.resolve()), input_sha256=digest(args.validators.resolve()),
                                         expected_glbs=len(expected_glbs), validated_files=len(summaries), files=summaries)
        schema = evidence["schema"]
        assert schema["schema_count"] == 31 and schema["operation_contract_count"] == 132
        report["schema"] = dict(schemas=31, operation_contracts=132,
                                validated_requests=schema["validated_request_count"], local_links=schema["local_link_count"])
        if args.binary:
            binary = args.binary.resolve()
            assert digest(binary) == frozen_hash, "Live binary differs from retained acceptance"
            process = subprocess.run([str(binary), "run", "--reference"], input='{"command":"schema"}\n',
                                     text=True, capture_output=True, check=True, timeout=120, cwd=ROOT)
            response = json.loads(process.stdout)
            assert response["ok"]
            bundle = response["result"]
            assert len(bundle["schemas"]) == 31 and len(bundle["contracts"]) == 132
            assert bundle["contracts"] == read(ROOT / "crates/mesh-document/src/operation-contracts.json")
            kinds = {v["properties"]["kind"]["const"] for v in bundle["schemas"]["operation"]["oneOf"]}
            assert kinds == set(bundle["contracts"])
            assert digest(binary) == frozen_hash, "Live binary changed during schema verification"
            report["live_binary"] = dict(path=str(binary), sha256=digest(binary),
                                         schema_bundle_sha256=hashlib.sha256(process.stdout.encode()).hexdigest())
        assert digest(Path(__file__)) == report["driver_sha256"]
        report["status"] = "pass"
    except BaseException as error:
        report.update(status="fail", error=str(error))
        raise
    finally:
        output.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps({key: report[key] for key in ("status", "binary_sha256", "mesh_file_pairs", "glb_file_pairs")}, indent=2))


if __name__ == "__main__":
    main()
