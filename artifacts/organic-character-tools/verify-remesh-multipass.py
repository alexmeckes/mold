#!/usr/bin/env python3
"""Supplemental frozen-binary remesh evidence for multiple edits and passes.

Runs explicit CPU reference and actual GPU recipes independently. Imports existing
workflow helpers read-only and refuses to replace any existing output directory.
"""
import argparse
from collections import Counter
import hashlib
import importlib.util
import json
import math
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HELPER = ROOT / "artifacts/organic-character-tools/verify-remesh.py"
spec = importlib.util.spec_from_file_location("remesh_workflow", HELPER)
workflow = importlib.util.module_from_spec(spec)
spec.loader.exec_module(workflow)
driver = workflow.driver


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(binary, out, reference):
    s = driver.Session(binary, out, reference)
    try:
        obj = out / "authored.obj"
        obj.write_text(workflow.obj_grid([0, 1, 2, 3, 4, 5], 4))
        s.call(dict(command="import_obj", expected_revision=s.rev, path=str(obj)))
        s.select("patch", dict(kind="material", material=0), 40)
        for label, edit in [
            ("uv1", dict(kind="project_uv", channel=1, projection=dict(kind="planar", origin=[0, 0, 0], u=[1, 0, 0], v=[0, 1, 0]))),
            ("colors", dict(kind="set_colors", rgba=[.2, .4, .6, 1]))]:
            s.apply(label, [dict(command="apply_to_selection", name="$patch", operation=dict(kind="game", edit=edit))])
        s.select("seam", driver.bounds([1.99999, -.00001, -.1], [2.00001, 1.00001, .3], "edge_bounds"), 1)
        s.apply("seam", [dict(command="apply_to_selection", name="$seam", operation=dict(kind="set_edge_attributes", seam=True, crease=.5))])
        s.select("pin", driver.bounds([1.99999, 1.99999, -.00001], [2.00001, 2.00001, .00001]), 1)
        source = s.snapshot("source")
        ref = dict(mesh=source, faces=[int(f) for f in source["faces"]], max_distance=1.)
        params = dict(target_length=.65, iterations=3, max_edits=24, relaxation=.1)
        revision = s.rev
        report = s.surface(dict(kind="inspect_remesh", selection="$patch", pins="$pin", reference=ref, params=params))["result"]["report"]
        assert s.rev == revision and s.mesh() == source
        driver.save(out / "prediction.json", report)
        assert report["iterations"] == 3 and report["splits"] + report["collapses"] > 1
        receipt = s.apply("multipass", [dict(command="apply_to_selection", name="$patch", output_prefix="multipass",
            operation=dict(kind="remesh_triangles", pins="$pin", reference=ref, params=params))])["receipt"]
        final = s.snapshot("remeshed")
        assert report["changed"] and final != source
        assert len(final["vertices"]) - len(source["vertices"]) == report["splits"] - report["collapses"]
        assert len(final["faces"]) - len(source["faces"]) == 2 * (report["splits"] - report["collapses"])
        counts = workflow.length_counts(final, params["target_length"])
        assert counts == {k: report[k] for k in counts}
        assert report["converged"] == (counts["remaining_long_edges"] == counts["remaining_short_edges"] == 0)
        assert abs(workflow.projected_area(final) - 20.) < 3e-6
        source_edges = {tuple(sorted(e["vertices"])): e for e in source["edges"].values()}
        final_edges = {tuple(sorted(e["vertices"])): e for e in final["edges"].values()}
        protected = {pair for pair, n in workflow.pairs(source).items() if n == 1}
        protected.update(pair for pair, e in source_edges.items() if e["seam"] or e["crease"])
        fixed = {v for pair in protected for v in pair}
        fixed.update(int(v) for v, p in source["vertices"].items() if math.dist(p, [2, 2, 0]) < 1e-5)
        for pair in protected:
            assert final_edges[pair] == source_edges[pair]
        for vertex in fixed:
            assert final["vertices"][str(vertex)] == source["vertices"][str(vertex)]
        expected_color = next(iter(source["game_attributes"]["colors"].values()))[0]
        for fid, face in final["faces"].items():
            assert len(face["vertices"]) == 3 and face["material"] == 0
            assert final["game_attributes"]["colors"][fid] == [expected_color] * 3
            assert final["game_attributes"]["uv1"][fid] == face["corner_uvs"]
            for corner in face["corner_uvs"]:
                assert 0 <= corner[0] <= 5 and 0 <= corner[1] <= 4
        ancestry = receipt["provenance"][0]["face_ancestry"]
        assert set(ancestry) == set(final["faces"])
        assert all(parents and all(str(parent) in source["faces"] for parent in parents) for parents in ancestry.values())
        descendants = Counter(parent for parents in ancestry.values() for parent in parents)
        assert max(descendants.values()) >= 3  # repeated editing within an original face's neighborhood
        driver.save(out / "face-ancestry.json", ancestry)
        projection = s.surface(dict(kind="inspect_projection", reference=ref, points=list(final["vertices"].values())))["result"]["projection"]
        maximum_error = max(math.dist(p, hit["point"]) for p, hit in zip(final["vertices"].values(), projection["samples"]))
        assert maximum_error < 2e-6 and all(hit["face"] in ref["faces"] for hit in projection["samples"])
        named_faces = s.call(dict(command="resolve", name="multipass.faces"))
        assert len(named_faces["references"]) == len(final["faces"])
        for command, suffix in [("save", "native.json"), ("view", "html"), ("export_glb", "glb")]:
            s.call(dict(command=command, path=str(out / f"multipass.{suffix}")))
        s.evidence.update(params=params, prediction=report, before_vertices=len(source["vertices"]), after_vertices=len(final["vertices"]),
            before_faces=len(source["faces"]), after_faces=len(final["faces"]), protected_edges=len(protected), fixed_vertices=len(fixed),
            projected_area=workflow.projected_area(final), maximum_reference_error=maximum_error,
            ancestral_source_faces=len(descendants), maximum_descendants_per_source_face=max(descendants.values()),
            read_only_prediction=True, all_final_ancestry_valid=True)
    finally:
        s.finish()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    binary, out = args.binary.resolve(), args.out.resolve()
    if out.exists():
        parser.error("--out must be fresh")
    out.mkdir(parents=True)
    binary_sha, helper_sha = sha(binary), sha(HELPER)
    report = dict(status="running", binary=str(binary), binary_sha256=binary_sha, helper_sha256=helper_sha,
                  verifier_sha256=sha(Path(__file__)))
    driver.save(out / "report.json", report)
    try:
        run(binary, out / "reference", True)
        run(binary, out / "gpu", False)
        for filename in ["source-mesh.json", "remeshed-mesh.json", "prediction.json", "face-ancestry.json"]:
            assert json.loads((out / "reference" / filename).read_text()) == json.loads((out / "gpu" / filename).read_text())
        assert (out / "reference/multipass.glb").read_bytes() == (out / "gpu/multipass.glb").read_bytes()
        evidence = json.loads((out / "gpu/evidence.json").read_text())
        assert evidence["backend"] != "explicit-reference" and evidence["adapter"]
        assert sha(binary) == binary_sha and sha(HELPER) == helper_sha
        report.update(status="pass", actual_gpu=True, backend=evidence["backend"], adapter=evidence["adapter"],
                      exact_mesh_prediction_ancestry_matches=4, byte_identical_glbs=1, checks=evidence["checks"])
    except Exception as error:
        report.update(status="fail", error=str(error))
        raise
    finally:
        driver.save(out / "report.json", report)


if __name__ == "__main__":
    main()
