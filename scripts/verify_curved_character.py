#!/usr/bin/env python3
"""Verify attached curved character features with a frozen CLI and fresh output.

Independent topology, position and Catmull-Clark checks accompany CPU/Metal
comparisons. No retained artifact is overwritten and no GPU fallback is used.
"""
import argparse
from collections import defaultdict
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import sys

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "subdivision_head", ROOT / "artifacts/subdivision-topology-tools/verify-head.py")
head = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(head)
driver = head.driver


def refs(session, name, count, kind):
    head.named(session, name, count, kind)
    return session.call(dict(command="resolve", name=name))["references"]


def boundary(mesh, selected):
    owners = defaultdict(list)
    for fid in selected:
        v = mesh["faces"][str(fid)]["vertices"]
        for a, b in zip(v, v[1:] + v[:1]):
            owners[tuple(sorted((a, b)))].append((a, b))
    following = dict(entries[0] for entries in owners.values() if len(entries) == 1)
    # The geometric minimum fixes correspondence without a generated-ID rule.
    first = min(following, key=lambda v: tuple(mesh["vertices"][str(v)]))
    ordered = [first]
    while following[ordered[-1]] != first:
        ordered.append(following[ordered[-1]])
        assert len(ordered) <= len(following)
    assert len(ordered) == len(following)
    return ordered


def select_faces(session, name, lo, hi, count=2):
    session.select(name, dict(kind="face_bounds", min=lo, max=hi, mode="contained"), count)


def base_head(session):
    head.apply(session, "box", head.op("primitive", kind="box", size=[2., 2., 2.]))
    head.all_faces(session, "cube", 6)
    head.apply(session, "grid", dict(kind="subdivide_faces", segments=4), "cube")
    head.all_faces(session, "grid_faces", 96)
    head.apply(session, "diagonals", dict(kind="set_quad_diagonal", diagonal="zero_two"), "grid_faces")
    for name, x0, x1, z0, z1 in [
        ("left_eye", -1, 0, .5, 1), ("right_eye", 0, 1, .5, 1),
        ("nose", -.5, .5, 0, .5), ("lips", -.5, .5, -.5, 0),
    ]:
        select_faces(session, name, [x0-1e-6, .999999, z0-1e-6],
                     [x1+1e-6, 1.000001, z1+1e-6])
    for name, x in [("left_ear", -1), ("right_ear", 1)]:
        select_faces(session, name, [x-1e-6, -.500001, -.500001],
                     [x+1e-6, .000001, .500001])
    session.select("all_vertices", dict(kind="vertex_bounds", min=[-2]*3, max=[2]*3), 98)
    head.apply(session, "rounded_head", dict(kind="spherize", center=[0, 0, 0],
               radii=[1., .85, 1.3], strength=1.), "all_vertices")
    head.apply(session, "shading", dict(kind="set_face_shading", shading="smooth"), "grid_faces")
    mesh = session.snapshot("rounded-head")
    session.evidence["base"] = head.closed(mesh, 96)
    return mesh


def extrude_feature(session, name, direction, offset, scale, twist):
    before = session.mesh()
    selected = [r["entity"]["id"] for r in refs(session, name, 2, "face")]
    selected_vertices = {v for fid in selected for v in before["faces"][str(fid)]["vertices"]}
    pivot = [sum(before["vertices"][str(v)][k] for v in selected_vertices)/len(selected_vertices)
             for k in range(3)]
    tangent = [1, 0, 0] if direction[1] else [0, 1, 0]
    params = dict(direction=direction, tangent=tangent, pivot=pivot,
                  offset=offset, scale=scale, twist_degrees=twist, segments=2)
    head.apply(session, name+"_extruded", dict(kind="extrude_curved_region", params=params), name)
    after = session.snapshot(name+"-extruded")
    expected_faces = len(before["faces"])+2*len(boundary(before, selected))
    session.evidence[name] = head.closed(after, expected_faces)
    cap = refs(session, name+"_extruded.cap", 2, "face")
    bitangent = [direction[1]*tangent[2]-direction[2]*tangent[1],
                 direction[2]*tangent[0]-direction[0]*tangent[2],
                 direction[0]*tangent[1]-direction[1]*tangent[0]]
    angle = math.radians(twist)
    errors = []
    for old, new in zip(sorted(selected), sorted(r["entity"]["id"] for r in cap)):
        # Cap IDs and corners are operation-defined; attributes must remain attached.
        source, result = before["faces"][str(old)], after["faces"][str(new)]
        for field in ("corner_uvs", "material", "shading"):
            if field in source:
                assert result[field] == source[field]
        for a, b in zip(source["vertices"], result["vertices"]):
            delta = [before["vertices"][str(a)][k]-pivot[k] for k in range(3)]
            u = sum(delta[k]*tangent[k] for k in range(3))*scale[0]
            v = sum(delta[k]*bitangent[k] for k in range(3))*scale[1]
            w = sum(delta[k]*direction[k] for k in range(3))
            expected = [pivot[k]+tangent[k]*(u*math.cos(angle)-v*math.sin(angle))
                        + bitangent[k]*(u*math.sin(angle)+v*math.cos(angle))
                        + direction[k]*w+offset[k] for k in range(3)]
            errors.append(math.dist(after["vertices"][str(b)], expected))
    assert max(errors) < 3e-7
    session.evidence[name]["maximum_cap_transform_error"] = max(errors)
    for vid in set(before["vertices"]) & set(after["vertices"]):
        if int(vid) not in selected_vertices:
            assert after["vertices"][vid] == before["vertices"][vid]


def inset_feature(session, name):
    before = session.mesh()
    selected = [r["entity"]["id"] for r in refs(session, name, 2, "face")]
    vertices = boundary(before, selected)
    assert len(vertices) == 6
    points = [before["vertices"][str(v)] for v in vertices]
    center = [sum(p[k] for p in points)/len(points) for k in range(3)]
    rings = [[[center[k]+(p[k]-center[k])*factor-(depth if k == 1 else 0)
               for k in range(3)] for p in points]
             for factor, depth in [(.85, .005), (.65, .035)]]
    params = dict(boundary_anchor=points[0], anchor_tolerance=.00001, rings=rings)
    head.apply(session, name+"_inset", dict(kind="quad_region_inset", params=params), name)
    after = session.snapshot(name+"-inset")
    session.evidence[name+"_inset"] = head.closed(after, len(before["faces"])+12)
    # Inset retains every original boundary point, and all untouched faces.
    for v in vertices:
        assert after["vertices"][str(v)] == before["vertices"][str(v)]
    for fid, face in before["faces"].items():
        if int(fid) not in selected:
            assert after["faces"][fid] == face
    refs(session, name+"_inset.cap", 2, "face")
    refs(session, name+"_inset.edges.loop_2", 6, "edge")
    return rings[-1]


def fit_contour(session, name, authored_ring):
    before = session.mesh()
    # Resolve exact represented anchors from the current output loop. Authored
    # guide rounding cannot become an approximate lookup or a guessed numeric ID.
    edge_refs = refs(session, name+"_inset.edges.loop_2", 6, "edge")
    ids = {v for r in edge_refs for v in before["edges"][str(r["entity"]["id"])]["vertices"]}
    anchors = [min((before["vertices"][str(v)] for v in ids), key=lambda q: math.dist(p, q))
               for p in authored_ring]
    assert len({tuple(p) for p in anchors}) == 6
    center = [sum(p[k] for p in anchors)/6 for k in range(3)]
    max_x = max(abs(p[0]-center[0]) for p in anchors)
    pinned = [abs(p[0]-center[0]) > max_x*.95 for p in anchors]
    points = [[p[0], p[1], p[2] if pin else center[2]+.90*(p[2]-center[2])]
              for p, pin in zip(anchors, pinned)]
    assert any(not pin for pin in pinned)
    params = dict(points=points, landmarks=[dict(source=p, point_index=i, pinned=pin)
                  for i, (p, pin) in enumerate(zip(anchors, pinned))], strength=1.)
    head.apply(session, name+"_fit", dict(kind="fit_loop_curve", **params),
               name+"_inset.edges.loop_2")
    after = session.snapshot(name+"-contour")
    assert after["faces"] == before["faces"] and after["edges"] == before["edges"]
    errors = []
    for anchor, point, pin in zip(anchors, points, pinned):
        vid = next(v for v in ids if before["vertices"][str(v)] == anchor)
        actual = after["vertices"][str(vid)]
        errors.append(math.dist(actual, point))
        if pin:
            assert actual == anchor
    assert max(errors) < 2e-7
    assert after != before
    session.evidence[name+"_fit"] = dict(pinned_landmarks=sum(pinned),
        maximum_target_error=max(errors), **head.closed(after, len(before["faces"])))


def expression(session):
    before = session.mesh()
    ids = sorted(map(int, before["vertices"]))
    jaw = [v for v in ids if before["vertices"][str(v)][2] < -.95]
    assert jaw
    session.apply("expression_controls", [dict(command="set_selection", name=name,
        selection=dict(entities=[dict(kind="vertex", id=v) for v in group]))
        for name, group in [("expression_vertices", ids), ("jaw_handles", jaw)]])
    # Use the existing masked transform, not a new deformation implementation.
    head.apply(session, "expression", dict(kind="character_shape", seeds="jaw_handles",
        params=dict(kind="masked_transform", center=[0, 0, -1.1], matrix=driver.IDENTITY,
                    offset=[0, .006, -.012], radius=.6, falloff="smooth")), "expression_vertices")
    after = session.snapshot("expression-cage")
    assert before["faces"] == after["faces"] and before["edges"] == after["edges"]
    displacement = max(math.dist(p, after["vertices"][v]) for v, p in before["vertices"].items())
    assert displacement > .001
    session.evidence["expression"] = dict(maximum_displacement=displacement,
        **head.closed(after, len(before["faces"])))
    return after


def run(binary, output, reference):
    session = driver.Session(binary, output, reference)
    try:
        for operation in ("extrude_curved_region", "quad_region_inset", "fit_loop_curve"):
            session.call(dict(command="describe_operation", operation=operation))
        base_head(session)
        for name, direction, offset, scale, twist in [
            ("nose", [0, 1, 0], [0, .22, -.025], [.7, .75], 0),
            ("left_ear", [-1, 0, 0], [-.15, 0, 0], [.8, .9], -5),
            ("right_ear", [1, 0, 0], [.15, 0, 0], [.8, .9], 5),
        ]:
            extrude_feature(session, name, direction, offset, scale, twist)
        for name in ("left_eye", "right_eye", "lips"):
            fit_contour(session, name, inset_feature(session, name))
        cage = session.snapshot("feature-head-cage")
        session.export("feature-head-cage")
        session.call(dict(command="load", expected_revision=session.rev,
                          path=str(output/"feature-head-cage.native.json")))
        assert session.mesh() == cage
        session.evidence["native_reload_exact"] = True
        deformed = expression(session)
        session.export("expression-cage")
        smooth = head.smooth_levels(session, len(deformed["faces"]), "feature-head")
        return dict(cage=cage, deformed=deformed, **smooth)
    finally:
        session.finish()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT/"target/release/mesh-cli")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--mode", choices=("reference", "gpu", "both"), default="both")
    args = parser.parse_args()
    output, binary = args.out.resolve(), args.binary.resolve()
    output.mkdir(parents=True, exist_ok=False)
    binary_hash = hashlib.sha256(binary.read_bytes()).hexdigest()
    results = {mode: run(binary, output/mode, mode == "reference")
               for mode in (("reference", "gpu") if args.mode == "both" else (args.mode,))}
    comparison = None
    if args.mode == "both":
        assert results["reference"] == results["gpu"]
        counts = {}
        for pattern in ("*-mesh.json", "*.glb"):
            paths = {p.name: p for p in (output/"reference").glob(pattern)}
            assert paths.keys() == {p.name for p in (output/"gpu").glob(pattern)}
            for name, path in paths.items():
                assert path.read_bytes() == (output/"gpu"/name).read_bytes(), name
            counts[pattern] = len(paths)
        comparison = dict(exact_snapshots=counts["*-mesh.json"], exact_glbs=counts["*.glb"])
    assert hashlib.sha256(binary.read_bytes()).hexdigest() == binary_hash
    summary = dict(status="pass", binary=str(binary), binary_sha256=binary_hash,
        driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        comparison=comparison, mode=args.mode,
        checks={mode: json.loads((output/mode/"evidence.json").read_text()) for mode in results})
    driver.save(output/"summary.json", summary)
    print(json.dumps(dict(summary=str(output/"summary.json"), comparison=comparison), indent=2))


if __name__ == "__main__":
    main()
