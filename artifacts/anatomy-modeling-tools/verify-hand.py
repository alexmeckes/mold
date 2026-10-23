#!/usr/bin/env python3
"""Fresh hand-cage ARAP proof using a frozen CLI, explicit CPU and actual GPU.

Historical Session/client helpers are imported read-only. Retained output is never
overwritten; use artifacts/local/ for preflight and a fresh retained final path.
"""
import argparse
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import sys

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[2]
FOUNDATION = ROOT / "artifacts/character-foundations/driver.py"
spec = importlib.util.spec_from_file_location("character_foundation", FOUNDATION)
driver = importlib.util.module_from_spec(spec)
spec.loader.exec_module(driver)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def cage():
    """Shared XY cell union, extruded to z±.3: no disconnected finger pieces."""
    cells = {(x, y) for x in range(7) for y in range(6)}
    for x, end in [(0, 12), (2, 13), (4, 12), (6, 11)]:
        cells.update((x, y) for y in range(6, end))
    cells.update((x, y) for x in [-2, -1] for y in [2, 3])
    points = sorted({p for x, y in cells for p in
                     [(x, y), (x+1, y), (x+1, y+1), (x, y+1)]})
    ids = {(x, y, layer): i+1+layer*len(points)
           for layer in [0, 1] for i, (x, y) in enumerate(points)}
    lines = ["# Connected authored hand: palm, four fingers and side thumb."]
    for layer in [0, 1]:
        lines.extend(f"v {x} {y/2} {-.3 if layer == 0 else .3}" for x, y in points)
    lines.extend(["vt 0 0", "vt 1 0", "vt 1 1", "vt 0 1"])
    faces = []
    directed = {}
    for x, y in sorted(cells):
        ring = [(x, y), (x+1, y), (x+1, y+1), (x, y+1)]
        faces.append([ids[(*p, 1)] for p in ring])
        faces.append([ids[(*p, 0)] for p in reversed(ring)])
        for a, b in zip(ring, ring[1:]+ring[:1]):
            key = tuple(sorted((a, b)))
            directed.setdefault(key, []).append((a, b))
    boundary = [owners[0] for _, owners in sorted(directed.items()) if len(owners) == 1]
    for a, b in boundary:
        faces.append([ids[(*a, 0)], ids[(*b, 0)], ids[(*b, 1)], ids[(*a, 1)]])
    lines.extend("f " + " ".join(f"{v}/{i+1}" for i, v in enumerate(face)) for face in faces)
    return "\n".join(lines)+"\n", dict(vertices=2*len(points), faces=len(faces),
        cells=len(cells), expected_volume=len(cells)*.5*.6, boundary_segments=len(boundary),
        palm=[0, 7, 0, 3], thickness=.6,
        fingers=[dict(x=x, width=1, tip_y=y) for x, y in [(0, 6), (2, 6.5), (4, 6), (6, 5.5)]],
        thumb=dict(x=[-2, 0], y=[1, 2]))


def selected(s, name, source, lo, hi):
    count = sum(all(lo[k] <= p[k] <= hi[k] for k in range(3)) for p in source["vertices"].values())
    assert count > 0, name
    s.select(name, driver.bounds(lo, hi), count)
    refs = s.call(dict(command="resolve", name=name))["references"]
    return count, refs


def constraints(s, source):
    selected(s, "hand_vertices", source, [-3, -.1, -1], [8, 7, 1])
    pin_count, _ = selected(s, "palm_pins", source, [0, -.001, -.31], [7, 3.001, .31])
    handles = []
    for i, (x, y, angle) in enumerate([(0, 6, 20), (2, 6.5, 30), (4, 6, 25), (6, 5.5, 15)]):
        name = f"finger_{i}_tip"
        count, _ = selected(s, name, source, [x-.001, y-.001, -.31], [x+1.001, y+.001, .31])
        assert count == 4
        a = math.radians(angle)
        handles.append(dict(selection=name, center=[x+.5, 3, 0],
            matrix=[[1, 0, 0], [0, math.cos(a), -math.sin(a)], [0, math.sin(a), math.cos(a)]], offset=[0, 0, 0]))
    count, _ = selected(s, "thumb_tip", source, [-2.001, .999, -.31], [-1.999, 2.001, .31])
    assert count == 6
    a = math.radians(25)
    handles.append(dict(selection="thumb_tip", center=[0, 1.5, 0],
        matrix=[[math.cos(a), 0, math.sin(a)], [0, 1, 0], [-math.sin(a), 0, math.cos(a)]], offset=[0, 0, 0]))
    return pin_count, handles


def affine(handle, point):
    return [handle["center"][i]+handle["offset"][i]+sum(handle["matrix"][i][j]*
        (point[j]-handle["center"][j]) for j in range(3)) for i in range(3)]


def export_assets(s, label, mesh):
    for command, suffix in [("save", "native.json"), ("view", "html"), ("export_glb", "glb")]:
        s.call(dict(command=command, path=str(s.out / f"{label}.{suffix}")))
    # OBJ cannot carry UV1/colors or explicit warped-quad definitions. This
    # clearly labeled derived triangle snapshot carries positions and UV0 only;
    # the native/mesh JSON and GLB retain the complete fields.
    lines = ["# Derived triangulated geometry/UV0 snapshot; UV1/colors omitted.",
             f"mtllib {label}.mtl", "usemtl hand_skin"]
    ids = {int(v): i+1 for i, v in enumerate(mesh["vertices"])}
    lines.extend("v " + " ".join(str(x) for x in p) for p in mesh["vertices"].values())
    uv_index = 1
    for face in mesh["faces"].values():
        lines.extend("vt " + " ".join(str(x) for x in uv) for uv in face["corner_uvs"])
        vertices = face["vertices"]
        triangles = [[0, 1, 3], [1, 2, 3]] if face.get("quad_diagonal") == "one_three" else [[0, 1, 2], [0, 2, 3]]
        for tri in triangles:
            lines.append("f " + " ".join(f"{ids[vertices[i]]}/{uv_index+i}" for i in tri))
        uv_index += len(vertices)
    (s.out / f"{label}.obj").write_text("\n".join(lines)+"\n")
    (s.out / f"{label}.mtl").write_text("newmtl hand_skin\nKd 0.65 0.35 0.16\n")


def independent_constraints(source, result, handles):
    errors = {}
    pinned = 0
    for v, p in source["vertices"].items():
        if p[0] >= 0 and p[1] <= 3:
            assert result["vertices"][v] == p
            pinned += 1
    for i, h in enumerate(handles):
        if i < 4:
            x, tip = [(0, 6), (2, 6.5), (4, 6), (6, 5.5)][i]
            vertices = [v for v, p in source["vertices"].items() if x <= p[0] <= x+1 and p[1] == tip]
        else:
            vertices = [v for v, p in source["vertices"].items() if p[0] == -2]
        assert len(vertices) == (4 if i < 4 else 6)
        error = max(math.dist(result["vertices"][v], affine(h, source["vertices"][v])) for v in vertices)
        assert error < 2e-6, (i, error)
        assert all(result["vertices"][v][2] > source["vertices"][v][2]+.4 for v in vertices)
        errors[h["selection"]] = error
    return dict(exact_pinned_vertices=pinned, hard_handle_vertices=22, handle_position_errors=errors)


def run(binary, out, reference):
    s = driver.Session(binary, out, reference)
    try:
        text, topology = cage()
        path = out / "authored-hand.obj"
        path.write_text(text)
        driver.save(out / "authored-topology.json", topology)
        s.call(dict(command="import_obj", expected_revision=s.rev, path=str(path)))
        mesh = s.mesh()
        assert len(mesh["vertices"]) == topology["vertices"] == 220
        assert len(mesh["faces"]) == topology["faces"] == 218
        assert abs(driver.volume(mesh)-topology["expected_volume"]) < 2e-6
        s.select("hand_faces", dict(kind="material", material=0), len(mesh["faces"]))
        edits = [dict(kind="set_quad_diagonal", diagonal="zero_two"),
                 dict(kind="set_face_shading", shading="smooth"),
                 dict(kind="set_material", material=3),
                 dict(kind="game", edit=dict(kind="project_uv", channel=1,
                    projection=dict(kind="planar", origin=[0, 0, 0], u=[.1, 0, 0], v=[0, .1, 0]))),
                 dict(kind="game", edit=dict(kind="set_colors", rgba=[.65, .35, .16, 1]))]
        for i, edit in enumerate(edits):
            s.apply(f"author_fields_{i}", [dict(command="apply_to_selection", name="$hand_faces", operation=edit)])
        source = s.snapshot("source-hand")
        revision = s.rev
        s.call(dict(command="export_obj", path=str(out / "rejected-lossy.obj")), ok=False)
        assert s.rev == revision and s.mesh() == source
        export_assets(s, "source-hand", source)
        pin_count, handles = constraints(s, source)
        assert pin_count == 112
        params = dict(iterations=256, tolerance=.0001)
        report = s.surface(dict(kind="inspect_arap", selection="hand_vertices", pins="palm_pins",
            handles=handles, params=params))["result"]["report"]
        driver.save(out / "solver-report.json", report)
        assert report["converged"] and report["linear_residual"] <= 1e-9
        assert report["stationarity_residual"] <= params["tolerance"]
        assert report["energy"] < report["initial_energy"]
        assert s.mesh() == source
        bad = [dict(h) for h in handles]
        bad[0] = dict(bad[0], matrix=[[0, 0, 0]]*3)
        revision = s.rev
        s.apply("reject_singular", [dict(command="apply_to_selection", name="$hand_vertices",
            operation=dict(kind="arap_deform", pins="palm_pins", handles=bad, params=params))], ok=False)
        assert s.rev == revision and s.mesh() == source
        stale = s.call(dict(command="resolve", name="finger_1_tip"))["references"][0]
        s.apply("bend_hand", [dict(command="apply_to_selection", name="$hand_vertices", output_prefix="bent",
            operation=dict(kind="arap_deform", pins="palm_pins", handles=handles, params=params))])
        request = next(row["request"] for row in reversed(s.client.records)
                       if row["request"].get("request_id", "").endswith("-bend_hand"))
        final = s.snapshot("bent-hand")
        for channel in ["faces", "edges", "game_attributes", "next_id"]:
            assert source[channel] == final[channel], channel
        independent = independent_constraints(source, final, handles)
        assert driver.volume(final) > 0
        for role, count in [("pinned", 112), ("handles", 22), ("selected", 220)]:
            assert len(s.call(dict(command="resolve", name=f"bent.vertices.{role}"))["references"]) == count
        s.call(dict(command="check_ref", reference=stale), ok=False)
        replay = s.call(request)
        assert replay["receipt"]["replayed"] and s.mesh() == final
        s.call(dict(command="undo", expected_revision=s.rev))
        assert s.mesh() == source
        s.call(dict(command="redo", expected_revision=s.rev))
        assert s.mesh() == final
        export_assets(s, "bent-hand", final)
        s.call(dict(command="load", expected_revision=s.rev, path=str(out / "bent-hand.native.json")))
        assert s.mesh() == final
        s.evidence.update(topology=topology, independent_constraints=independent, solver=report,
            fields_exact=True, replay=True, undo_redo=True, native_reload=True,
            singular_atomic_rejection=True, stale_reference_rejected=True,
            obj_export="derived triangles/UV0 only; UV1/colors in GLB/native/mesh JSON",
            lossy_obj_rejected=True)
    finally:
        s.finish()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--reference-only", action="store_true")
    args = parser.parse_args()
    binary, output = args.binary.resolve(), args.out.resolve()
    if output.exists():
        parser.error("--out must be fresh; retained evidence is never overwritten")
    output.mkdir(parents=True)
    fingerprints = {str(p): digest(p) for p in [binary, FOUNDATION, Path(__file__)]}
    report = dict(status="running", binary=str(binary), binary_sha256=digest(binary),
        driver_sha256=digest(Path(__file__)), input_sha256=fingerprints,
        optimization="paused", actual_gpu=False, executors=[])
    driver.save(output / "report.json", report)
    try:
        for reference in ([True] if args.reference_only else [True, False]):
            label = "reference" if reference else "gpu"
            run(binary, output / label, reference)
            report["executors"].append(label)
        if not args.reference_only:
            for name in ["source-hand-mesh.json", "bent-hand-mesh.json", "solver-report.json"]:
                assert json.loads((output / "reference" / name).read_text()) == json.loads((output / "gpu" / name).read_text()), name
            for name in ["source-hand.glb", "bent-hand.glb"]:
                assert (output / "reference" / name).read_bytes() == (output / "gpu" / name).read_bytes(), name
            gpu = json.loads((output / "gpu/evidence.json").read_text())
            assert gpu["backend"] != "explicit-reference" and gpu["adapter"]["backend"] == "Metal"
            report.update(actual_gpu=True, backend=gpu["backend"], adapter=gpu["adapter"],
                exact_mesh_pairs=2, exact_solver_report_pairs=1, byte_identical_glb_pairs=2)
        assert all(digest(Path(p)) == sha for p, sha in fingerprints.items()), "frozen input changed"
        report["status"] = "pass"
    except Exception as error:
        report.update(status="fail", error=str(error))
        raise
    finally:
        driver.save(output / "report.json", report)
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
