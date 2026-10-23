#!/usr/bin/env python3
"""Fresh CPU/reference and actual GPU evidence for bounded curved patch remeshing.

The supplied release binary is frozen by its digest. Existing outputs and retained
character-foundations evidence are never rewritten. No performance measurements.
"""
import argparse
import hashlib
import importlib.util
import json
import math
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HELPER = ROOT / "artifacts/character-foundations/driver.py"
spec = importlib.util.spec_from_file_location("character_foundation_driver", HELPER)
driver = importlib.util.module_from_spec(spec)
spec.loader.exec_module(driver)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def obj_grid(xs, ny):
    points = [(x, y, .035 * (x - 2) ** 2 + .025 * (y - 2) ** 2)
              for y in range(ny + 1) for x in xs]
    faces = []
    nx = len(xs)
    for y in range(ny):
        for x in range(nx - 1):
            a = y * nx + x + 1
            b, d = a + 1, a + nx
            faces.extend([(a, b, b + nx), (a, b + nx, d)])
    return obj_text(points, faces)


def obj_text(points, faces):
    return ("".join(f"v {x:.9g} {y:.9g} {z:.9g}\n" for x, y, z in points)
            + "".join(f"vt {x:.9g} {y:.9g}\n" for x, y, _ in points)
            + "".join("f " + " ".join(f"{i}/{i}" for i in f) + "\n" for f in faces))


def obj_fan():
    points = [(-1, -1, .12), (1, -1, .12), (1, 1, .12), (-1, 1, .12), (.2, .1, .0045)]
    return obj_text(points, [(1, 2, 5), (2, 3, 5), (3, 4, 5), (4, 1, 5)])


def pairs(mesh):
    out = {}
    for face in mesh["faces"].values():
        v = face["vertices"]
        for a, b in zip(v, v[1:] + v[:1]):
            pair = tuple(sorted([a, b]))
            out[pair] = out.get(pair, 0) + 1
    return out


def edge_length(mesh, pair):
    return math.dist(*(mesh["vertices"][str(v)] for v in pair))


def length_counts(mesh, target):
    lengths = [edge_length(mesh, pair) for pair in pairs(mesh)]
    return dict(remaining_long_edges=sum(v > target * 4 / 3 for v in lengths),
                remaining_short_edges=sum(v < target * .8 for v in lengths))


def projected_area(mesh):
    total = 0
    for face in mesh["faces"].values():
        a, b, c = [mesh["vertices"][str(v)] for v in face["vertices"]]
        total += ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) * .5
    return total


def run_fixture(binary, out, cpu_reference, label, obj, target, relaxation, pin_point=None, seam=None):
    s = driver.Session(binary, out, cpu_reference)
    try:
        path = out / "authored.obj"
        path.write_text(obj)
        s.call(dict(command="import_obj", expected_revision=s.rev, path=str(path)))
        count = len(s.mesh()["faces"])
        s.select("patch", dict(kind="material", material=0), count)
        s.apply("uv1", [dict(command="apply_to_selection", name="$patch", operation=dict(kind="game",
            edit=dict(kind="project_uv", channel=1, projection=dict(kind="planar", origin=[0, 0, 0],
                       u=[1, 0, 0], v=[0, 1, 0]))))])
        s.apply("colors", [dict(command="apply_to_selection", name="$patch", operation=dict(kind="game",
            edit=dict(kind="set_colors", rgba=[.2, .4, .6, 1])))])
        if seam:
            lo, hi = seam
            s.select("seam", driver.bounds(lo, hi, "edge_bounds"), 1)
            s.apply("seam", [dict(command="apply_to_selection", name="$seam",
                    operation=dict(kind="set_edge_attributes", seam=True, crease=.25))])
        if pin_point:
            lo, hi = ([p - 1e-5 for p in pin_point], [p + 1e-5 for p in pin_point])
            s.select("pins", driver.bounds(lo, hi), 1)
        source = s.snapshot("source")
        ref = dict(mesh=source, faces=[int(i) for i in source["faces"]], max_distance=1.)
        params = dict(target_length=target, iterations=1, max_edits=1, relaxation=relaxation)
        inspection = dict(kind="inspect_remesh", selection="$patch", reference=ref, params=params)
        operation = dict(kind="remesh_triangles", reference=ref, params=params)
        if pin_point:
            inspection["pins"] = "$pins"
            operation["pins"] = "$pins"
        before_revision = s.rev
        prediction = s.surface(inspection)["result"]["report"]
        assert s.rev == before_revision and s.mesh() == source
        driver.save(out / "prediction.json", prediction)
        s.apply("remesh", [dict(command="apply_to_selection", name="$patch", operation=operation,
                               output_prefix="remesh")])
        final = s.snapshot("remeshed")
        assert prediction["changed"] and final != source
        if label == "split":
            assert prediction["splits"] == 1 and prediction["collapses"] == 0
        elif label == "collapse":
            assert prediction["collapses"] == 1 and prediction["splits"] == 0
        else:
            assert prediction["moved_vertices"] > 0 and prediction["splits"] == prediction["collapses"] == 0
        assert len(final["vertices"]) - len(source["vertices"]) == prediction["splits"] - prediction["collapses"]
        assert len(final["faces"]) - len(source["faces"]) == 2 * (prediction["splits"] - prediction["collapses"])
        assert length_counts(final, target) == {k: prediction[k] for k in length_counts(final, target)}
        assert prediction["converged"] == (prediction["remaining_long_edges"] == prediction["remaining_short_edges"] == 0)
        assert not prediction["converged"]  # constrained boundary deliberately remains out of range
        assert abs(projected_area(final) - projected_area(source)) < 2e-6
        source_edges = {tuple(sorted(e["vertices"])): e for e in source["edges"].values()}
        final_edges = {tuple(sorted(e["vertices"])): e for e in final["edges"].values()}
        fixed = {v for pair, n in pairs(source).items() if n == 1 for v in pair}
        protected = {pair for pair, n in pairs(source).items() if n == 1}
        for pair, edge in source_edges.items():
            if edge["seam"] or edge["crease"]:
                protected.add(pair)
                fixed.update(pair)
        if pin_point:
            fixed.update(int(v) for v, p in source["vertices"].items() if math.dist(p, pin_point) < 1e-5)
        for pair in protected:
            assert final_edges[pair] == source_edges[pair]
        for v in fixed:
            assert final["vertices"][str(v)] == source["vertices"][str(v)]
        expected_color = next(iter(source["game_attributes"]["colors"].values()))[0]
        assert max(abs(a-b) for a,b in zip(expected_color,[.2,.4,.6,1])) < 3e-8
        for fid, face in final["faces"].items():
            assert len(face["vertices"]) == 3 and face["material"] == 0
            assert final["game_attributes"]["colors"][fid] == [expected_color] * 3
            assert final["game_attributes"]["uv1"][fid] == face["corner_uvs"]
        projection = s.surface(dict(kind="inspect_projection", reference=ref,
                         points=list(final["vertices"].values())))["result"]["projection"]
        assert all(hit["face"] in ref["faces"] for hit in projection["samples"])
        assert max(math.dist(p, hit["point"]) for p, hit in zip(final["vertices"].values(), projection["samples"])) < 2e-6
        # A failing operation leaves the complete successful mesh intact.
        bad = dict(operation, params=dict(params, target_length=0))
        s.apply("bad_target", [dict(command="apply_to_selection", name="remesh.faces", operation=bad)], ok=False)
        assert s.mesh() == final
        for command, suffix in [("save", "native.json"), ("view", "html"), ("export_glb", "glb")]:
            s.call(dict(command=command,path=str(out / f"curved-patch.{suffix}")))
        s.call(dict(command="load", expected_revision=s.rev, path=str(out / "curved-patch.native.json")))
        assert s.mesh() == final
        resolved = s.call(dict(command="resolve", name="remesh.faces"))
        assert len(resolved["references"]) == len(final["faces"])
        # Continue through a restored semantic output, rather than numeric IDs.
        continuation = dict(operation, params=dict(params, relaxation=0))
        s.apply("native_continue", [dict(command="apply_to_selection", name="remesh.faces",
                 operation=continuation, output_prefix="continued")])
        continued = s.snapshot("continued")
        assert all(continued["vertices"][str(v)] == source["vertices"][str(v)] for v in fixed)
        s.evidence.update(label=label, inspection_prediction=prediction, projected_area_before=projected_area(source),
            projected_area_after=projected_area(final), protected_edges=len(protected), fixed_vertices=len(fixed),
            source_immutable=True, read_only_inspection=True, native_reopen=True, semantic_continuation=True)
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
    binary_sha, helper_sha = digest(binary), digest(HELPER)
    report = dict(status="running", binary=str(binary), binary_sha256=binary_sha,
                  helper_sha256=helper_sha, driver_sha256=digest(Path(__file__)))
    driver.save(out / "report.json", report)
    fixtures = [dict(label="split", obj=obj_grid([0, 1, 2], 2), target=.9, relaxation=0,
                     pin_point=[1, 1, .06], seam=([.99999, -.00001, -.1], [1.00001, 1.00001, .3])),
                dict(label="collapse", obj=obj_grid([0, 1, 1.9, 2.1, 3, 4], 4), target=1.1, relaxation=0,
                     pin_point=[1, 1, .06]),
                dict(label="redistribute", obj=obj_fan(), target=1.4, relaxation=.5)]
    try:
        for mode, cpu_reference in [("reference", True), ("gpu", False)]:
            base = out / mode
            base.mkdir()
            for fixture in fixtures:
                run_fixture(binary, base / fixture["label"], cpu_reference, **fixture)
        equal_meshes = 0
        for fixture in fixtures:
            label = fixture["label"]
            for filename in ["source-mesh.json", "remeshed-mesh.json", "continued-mesh.json", "prediction.json"]:
                assert json.loads((out / "reference" / label / filename).read_text()) == json.loads((out / "gpu" / label / filename).read_text())
                equal_meshes += 1
            assert (out / "reference" / label / "curved-patch.glb").read_bytes() == (out / "gpu" / label / "curved-patch.glb").read_bytes()
        evidence = json.loads((out / "gpu/split/evidence.json").read_text())
        assert evidence["backend"] != "explicit-reference" and evidence["adapter"]
        assert digest(binary) == binary_sha and digest(HELPER) == helper_sha
        report.update(status="pass", actual_gpu=True, backend=evidence["backend"], adapter=evidence["adapter"],
                      equal_mesh_and_prediction_snapshots=equal_meshes, byte_identical_glbs=3,
                      workflows=[f["label"] for f in fixtures])
    except Exception as error:
        report.update(status="fail", error=str(error))
        raise
    finally:
        driver.save(out / "report.json", report)


if __name__ == "__main__":
    main()
