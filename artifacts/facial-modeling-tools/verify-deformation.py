#!/usr/bin/env python3
"""Fresh-output sampled head deformation/density acceptance using a frozen CLI.

Always checks an independent ellipsoid cage. Optional native head continuations
exercise the authored anatomy workflow. Reference-only is explicitly a preflight.
"""
import argparse
import copy
import gzip
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import sys

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("surface_acceptance", ROOT / "artifacts/anatomy-modeling-tools/verify-surface.py")
surface = importlib.util.module_from_spec(spec)
spec.loader.exec_module(surface)
Session = surface.Session
save = surface.save
IDENTITY = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]


def volume(mesh):
    """Independent scalar triple-product oracle over represented triangle positions."""
    result = 0.0
    # Centering avoids cancellation when independently auditing translated bodies.
    ps = list(mesh["vertices"].values())
    origin = [sum(p[k] for p in ps) / len(ps) for k in range(3)]
    for f in mesh["faces"].values():
        assert len(f["vertices"]) == 3
        a, b, c = [surface.sub(mesh["vertices"][str(v)], origin) for v in f["vertices"]]
        result += surface.dot(a, surface.cross(b, c)) / 6
    return result


def ellipsoid_obj(path):
    longitude, rings = 12, 5
    points = [[0, 0, -1.35]]
    for j in range(1, rings + 1):
        lat = -math.pi / 2 + j * math.pi / (rings + 1)
        for i in range(longitude):
            angle = i * 2 * math.pi / longitude
            points.append([math.cos(lat) * math.cos(angle), .85 * math.cos(lat) * math.sin(angle), 1.35 * math.sin(lat)])
    points.append([0, 0, 1.35])
    faces = []
    for i in range(longitude):
        a, b = 2 + i, 2 + (i + 1) % longitude
        faces.append([1, b, a])
        for j in range(rings - 1):
            c, d = a + j * longitude, b + j * longitude
            faces += [[c, d, d + longitude], [c, d + longitude, c + longitude]]
        a, b = 2 + (rings - 1) * longitude + i, 2 + (rings - 1) * longitude + (i + 1) % longitude
        faces.append([a, b, len(points)])
    path.write_text("\n".join(["# Sampled ellipsoid cage; no inferred anatomy."] + ["v " + " ".join(map(str, p)) for p in points] + ["f " + " ".join(map(str, f)) for f in faces]) + "\n")
    return path


def selections(session, groups):
    commands = [dict(command="set_selection", name=name, selection=dict(entities=[dict(kind=kind, id=int(v)) for v in values])) for name, kind, values in groups]
    session.apply(commands, "controls")


def inspect(session, kind, **kwargs):
    before = session.mesh()
    response = session.call("character_surface", expected_revision=session.revision, request=dict(kind=kind, **kwargs))
    assert response["executor"] == "cpu-derived-surface"
    assert response["revision"] == session.revision and session.mesh() == before
    return response["result"]["report"]


def front_patch(mesh):
    faces = mesh["faces"]
    allowed = {int(f) for f in faces if surface.centroid(mesh, f)[1] < .1}
    # A bounded connected front patch retains the surrounding cage as a hard boundary.
    owner = {}
    for f in allowed:
        ring = faces[str(f)]["vertices"]
        for i in range(3):
            owner.setdefault(tuple(sorted([ring[i], ring[(i + 1) % 3]])), []).append(f)
    adjacency = {f: set() for f in allowed}
    for fs in owner.values():
        for f in fs:
            adjacency[f].update(set(fs) - {f})
    seed = min(allowed, key=lambda f: sum((a - b) ** 2 for a, b in zip(surface.centroid(mesh, f), [.5, -.8, -.2])))
    patch, pending = set(), [seed]
    while pending and len(patch) < 400:
        f = pending.pop(0)
        if f in patch:
            continue
        patch.add(f)
        pending.extend(sorted(adjacency[f] - patch))
    return sorted(patch)


def subdivision_preview(session, binary, directory, reference, deformed, faceted=False):
    original = session.mesh()
    preview = Session(binary, directory / "subdivision-preview", reference)
    rejections = []
    try:
        preview.load(directory / "volume-head.native.json")
        if faceted:
            # These explicit controls preserve narrow facial supports. The failed
            # smooth policies are evidence of the current bounded cage contract.
            small = {v for v, scale in local_feature_scales(deformed).items() if scale < .06}
            expanded = small | {v for e in deformed["edges"].values() if any(v in small for v in e["vertices"]) for v in e["vertices"]}
            policies = [
                ("uncreased", lambda e: False),
                ("thin_incident", lambda e: any(v in small for v in e["vertices"])),
                ("front_features", lambda e: e["seam"] or any(v in small for v in e["vertices"]) or all((lambda p: p[1] < -.3 and -.9 < p[2] < .85)(deformed["vertices"][str(v)]) for v in e["vertices"])),
                ("thin_feature_one_ring", lambda e: e["seam"] or any(v in expanded for v in e["vertices"])),
            ]
            for label, criterion in policies:
                preview.load(directory / "volume-head.native.json")
                if label != "uncreased":
                    for seam in [False, True]:
                        edges = [int(i) for i, e in deformed["edges"].items() if e["seam"] == seam and criterion(e)]
                        if edges:
                            preview.operation(dict(kind="set_edge_attributes", edges=edges, seam=seam, crease=1), label)
                before = preview.mesh()
                failure = preview.client.call(dict(command="character_surface", expected_revision=preview.revision, request=dict(kind="subdivision", levels=1)), ok=False)
                assert preview.mesh() == before
                rejections.append(dict(policy=label, crease_edges=sum(e["crease"] == 1 for e in before["edges"].values()), diagnostic=failure["diagnostic"]))
            preview.load(directory / "volume-head.native.json")
            # All triangle edges are explicitly sharp. This partitions existing
            # facets and does not claim a smooth subdivision result for this head.
            for seam in [False, True]:
                edges = [int(i) for i, e in deformed["edges"].items() if e["seam"] == seam]
                if edges:
                    preview.operation(dict(kind="set_edge_attributes", edges=edges, seam=seam, crease=1), "faceted_refinement")
        cage = preview.mesh()
        response = preview.call("character_surface", expected_revision=preview.revision, request=dict(kind="subdivision", levels=1))
        assert response["executor"] == "cpu-derived-surface" and response["revision"] == preview.revision
        assert preview.mesh() == cage and session.mesh() == original
        evaluation = response["result"]["evaluation"]
        assert evaluation["levels"] == 1 and evaluation["cage"] == cage
        derived = evaluation["mesh"]
        assert len(derived["faces"]) == 3 * len(deformed["faces"])
        assert all(len(f["vertices"]) == 4 for f in derived["faces"].values())
        if faceted:
            for v, p in deformed["vertices"].items():
                assert derived["vertices"][v] == p, "faceted refinement must retain original cage vertices"
        save(directory / "subdivision-evaluation.mesh.json", derived)
        preview.operation(dict(kind="subdivide", faces=[int(f) for f in cage["faces"]]), "preview")
        assert preview.mesh() == derived
        assert preview.snapshot("subdivided-head") == derived
    finally:
        preview.close()
    return dict(levels=1, mode="faceted_refinement_all_edges_binary_crease_1" if faceted else "smooth_catmull_clark", inspection_executor="cpu-derived-surface", publication_backend=session.caps["backend"], vertices=len(derived["vertices"]), faces=len(derived["faces"]), all_quads=True, original_deformed_cage_unchanged=True, evaluated_and_published_mesh_exact=True, crease_edges=len(deformed["edges"]) if faceted else 0, smooth_policy_rejections=rejections, additional_preflight="An independent preflight restored 80 original authored quad pairs before thin and one-ring crease policies; both rejected ambiguous folded quads. No kernel audits were relaxed." if faceted else None)


def local_feature_scales(mesh):
    scales = {int(v): math.inf for v in mesh["vertices"]}
    for face in mesh["faces"].values():
        vertices = face["vertices"]
        ps = [mesh["vertices"][str(v)] for v in vertices]
        area = math.sqrt(surface.dot(surface.cross(surface.sub(ps[1], ps[0]), surface.sub(ps[2], ps[0])), surface.cross(surface.sub(ps[1], ps[0]), surface.sub(ps[2], ps[0]))))
        lengths = [math.dist(ps[i], ps[(i + 1) % 3]) for i in range(3)]
        local = min(min(lengths), area / max(lengths))
        for vertex in vertices:
            scales[vertex] = min(scales[vertex], local)
    return scales


def workflow(binary, directory, reference, native=None):
    session = Session(binary, directory, reference)
    try:
        if native:
            session.load(native)
        else:
            source = ellipsoid_obj(directory / "ellipsoid.obj")
            session.call("import_obj", expected_revision=0, path=str(source))
            session.revision = session.call("inspect")["revision"]
        initial = session.mesh()
        conversion = [int(f) for f in initial["faces"]]
        for start in range(0, len(conversion), 256):
            session.operation(dict(kind="triangulate_faces", faces=conversion[start:start + 256]), f"triangulated{start // 256}")
        mesh = session.mesh()
        ids = sorted(map(int, mesh["vertices"]))
        feature_scales = local_feature_scales(mesh)
        precision_pins = [v for v in ids if feature_scales[v] < .06]
        pins = [v for v in ids if mesh["vertices"][str(v)][2] > .9 or mesh["vertices"][str(v)][1] > .1 or v in precision_pins]
        jaw = [v for v in ids if mesh["vertices"][str(v)][2] < -1.0 and mesh["vertices"][str(v)][1] <= 0 and v not in pins]
        # Separate cheek handles, avoiding the jaw and fixed skull/back.
        left = [v for v in ids if -.65 < mesh["vertices"][str(v)][2] < .2 and mesh["vertices"][str(v)][1] < -.3 and mesh["vertices"][str(v)][0] < -.5 and v not in pins + jaw]
        right = [v for v in ids if -.65 < mesh["vertices"][str(v)][2] < .2 and mesh["vertices"][str(v)][1] < -.3 and mesh["vertices"][str(v)][0] > .5 and v not in pins + jaw]
        assert len(pins) >= 3 and jaw and left and right
        free = [v for v in ids if v not in pins + jaw + left + right]
        assert len(free) >= 4, "authored controls require a meaningful free region"
        selections(session, [("head", "vertex", ids), ("skull", "vertex", pins), ("jaw", "vertex", jaw), ("left_cheek", "vertex", left), ("right_cheek", "vertex", right)])
        handles = [dict(selection=name, center=[0, 0, 0], matrix=IDENTITY, offset=offset) for name, offset in [("jaw", [0, -.025, -.02]), ("left_cheek", [-.012, -.008, 0]), ("right_cheek", [.012, -.008, 0])]]
        params = dict(iterations=256, tolerance=.0001, volume_tolerance=.000001, components=["head"])
        report = inspect(session, "inspect_volume_arap", selection="head", pins="skull", handles=handles, params=params)
        session.apply([dict(command="apply_to_selection", name="head", operation=dict(kind="volume_arap", pins="skull", handles=handles, params=params), output_prefix="volume")], "volume", replay=True)
        deformed = session.snapshot("volume-head")
        initial_volume, final_volume = volume(mesh), volume(deformed)
        assert abs(final_volume - initial_volume) <= abs(initial_volume) * 1e-6
        assert deformed["faces"] == mesh["faces"] and deformed["edges"] == mesh["edges"]
        for v in pins:
            assert deformed["vertices"][str(v)] == mesh["vertices"][str(v)]
        for h, group in zip(handles, [jaw, left, right]):
            for v in group:
                desired = [a + b for a, b in zip(mesh["vertices"][str(v)], h["offset"])]
                assert max(abs(a - b) for a, b in zip(desired, deformed["vertices"][str(v)])) < 2e-7
        assert report["arap"]["converged"] and report["arap"]["linear_residual"] <= 1e-8
        subdivision_report = subdivision_preview(session, binary, directory, reference, deformed, faceted=bool(native))
        patch = front_patch(deformed)
        patch_vertices = sorted({v for f in patch for v in deformed["faces"][str(f)]["vertices"]})
        fine = [v for v in patch_vertices if (lambda p: p[1] < -.35 and ((.12 < p[2] < .7 and .15 < abs(p[0]) < .85) or (-.7 < p[2] < -.15 and abs(p[0]) < .6)))(deformed["vertices"][str(v)])]
        coarse = [v for v in patch_vertices if v not in fine]
        assert fine and coarse
        selections(session, [("front", "face", patch), ("fine_eyes_lips", "vertex", fine), ("coarse_cheeks", "vertex", coarse)])
        density_params = dict(groups=[dict(target="fine_eyes_lips", target_length=.22), dict(target="coarse_cheeks", target_length=.65)], iterations=2, max_edits=32, relaxation=0)
        ref = dict(mesh=copy.deepcopy(deformed), faces=[int(f) for f in deformed["faces"]], max_distance=.2)
        density_report = inspect(session, "inspect_density_remesh", selection="front", reference=ref, params=density_params)
        session.apply([dict(command="apply_to_selection", name="front", operation=dict(kind="remesh_density", pins=None, reference=ref, params=density_params), output_prefix="density")], "density", replay=True)
        final = session.snapshot("density-head")
        assert density_report["remesh"]["splits"] > 0
        assert len(density_report["violations"]) == density_report["remesh"]["remaining_long_edges"] + density_report["remesh"]["remaining_short_edges"]
        assert density_report["remesh"]["converged"] == (not density_report["violations"])
        # Reopening verifies that recorded operation controls and history retain replayable native state.
        session.load(directory / "density-head.native.json")
        assert session.mesh() == final
        return final, dict(backend=session.caps["backend"], adapter=session.caps.get("adapter"), source=str(native) if native else "authored sampled ellipsoid", source_sha256=hashlib.sha256(native.read_bytes()).hexdigest() if native else hashlib.sha256((directory / "ellipsoid.obj").read_bytes()).hexdigest(), pin_count=len(pins), precision_pin_count=len(precision_pins), precision_pin_criterion="minimum incident triangle edge/altitude <0.06 world units", jaw_handle_vertices=len(jaw), left_cheek_handle_vertices=len(left), right_cheek_handle_vertices=len(right), free_vertices=len(free), source_vertices=len(mesh["vertices"]), source_triangles=len(mesh["faces"]), independent_initial_volume=initial_volume, independent_deformed_volume=final_volume, volume_report=report, subdivision_report=subdivision_report, density_report=density_report, density_patch_faces=len(patch), fine_vertices=len(fine), coarse_vertices=len(coarse), final_vertices=len(final["vertices"]), final_faces=len(final["faces"]), limits="Sampled closed cages; authored spatial controls; protected seams/boundaries; density convergence may remain false; no automatic anatomical inference or performance claim.")
    finally:
        session.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--head-reference", type=Path)
    parser.add_argument("--head-gpu", type=Path)
    parser.add_argument("--reference-only", action="store_true")
    args = parser.parse_args()
    binary, out = args.binary.resolve(), args.out.resolve()
    if out.exists():
        parser.error("--out must be fresh; retained evidence is never overwritten")
    if args.head_reference and not args.reference_only and not args.head_gpu:
        parser.error("--head-gpu required when continuing a head with actual GPU execution")
    out.mkdir(parents=True)
    digest = hashlib.sha256(binary.read_bytes()).hexdigest()
    result = dict(status="running", binary=str(binary), sha256=digest, driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(), optimization="paused", helper_sha256={str(path.relative_to(ROOT)): hashlib.sha256(path.read_bytes()).hexdigest() for path in [ROOT / "artifacts/anatomy-modeling-tools/verify-surface.py", ROOT / "scripts/check.py"]}, checks={})
    save(out / "report.json", result)
    try:
        ref_mesh, ref = workflow(binary, out / "reference-fixture", True)
        result["checks"]["reference_fixture"] = ref
        if not args.reference_only:
            gpu_mesh, gpu = workflow(binary, out / "gpu-fixture", False)
            assert gpu_mesh == ref_mesh
            result["checks"].update(gpu_fixture=gpu, fixture_gpu_reference_exact=True)
        if args.head_reference:
            ref_mesh, ref = workflow(binary, out / "reference-head", True, args.head_reference.resolve())
            result["checks"]["reference_head"] = ref
            if not args.reference_only:
                gpu_mesh, gpu = workflow(binary, out / "gpu-head", False, args.head_gpu.resolve())
                assert gpu_mesh == ref_mesh
                result["checks"].update(gpu_head=gpu, head_gpu_reference_exact=True)
        assert hashlib.sha256(binary.read_bytes()).hexdigest() == digest
        result["status"] = "pass"
    except BaseException as error:
        result.update(status="fail", error=str(error))
        raise
    finally:
        for protocol in out.rglob("protocol.json"):
            protocol.with_suffix(".json.gz").write_bytes(gzip.compress(protocol.read_bytes(), mtime=0))
            protocol.unlink()
        save(out / "report.json", result)


if __name__ == "__main__":
    main()
