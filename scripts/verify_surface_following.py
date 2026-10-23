#!/usr/bin/env python3
"""Verify surface-following head and armor modeling using a frozen CLI.

Fresh outputs only. Independent geometry/topology checks supplement exact
reference/GPU comparisons; actual GPU failure never selects the reference path.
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
SPEC = importlib.util.spec_from_file_location("curved_character", ROOT / "scripts/verify_curved_character.py")
previous = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(previous)
head, driver = previous.head, previous.driver


def sub(a, b):
    return [x-y for x, y in zip(a, b)]


def dot(a, b):
    return sum(x*y for x, y in zip(a, b))


def cross(a, b):
    return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]


def unit(a):
    length = math.sqrt(dot(a, a))
    assert length > 0
    return [x/length for x in a]


def ids(s, name, count, kind="face"):
    return [r["entity"]["id"] for r in previous.refs(s, name, count, kind)]


def triangles(face):
    v = face["vertices"]
    assert len(v) == 4
    return ([v[0], v[1], v[3]], [v[1], v[2], v[3]]) if face.get("quad_diagonal") == "one_three" else ([v[0], v[1], v[2]], [v[0], v[2], v[3]])


def face_normal(mesh, fid):
    normals = []
    for tri in triangles(mesh["faces"][str(fid)]):
        a, b, c = [mesh["vertices"][str(v)] for v in tri]
        normals.append(cross(sub(b, a), sub(c, a)))
    return [sum(n[k] for n in normals) for k in range(3)]


def grid_base(s, armor=False):
    segments = 4 if armor else 6
    face_count = 6*segments*segments
    head.apply(s, "box", head.op("primitive", kind="box", size=[2., 2., .6 if armor else 2.]))
    head.all_faces(s, "cube", 6)
    head.apply(s, "grid", dict(kind="subdivide_faces", segments=segments), "cube")
    head.all_faces(s, "grid_faces", face_count)
    head.apply(s, "diagonals", dict(kind="set_quad_diagonal", diagonal="zero_two"), "grid_faces")
    if armor:
        previous.select_faces(s, "panel", [-.500001, -.500001, .299999], [.500001, .500001, .300001], 4)
    else:
        for name, x0, x1, z0, z1 in [
            ("left_eye", -2/3, 0, 1/3, 1), ("right_eye", 0, 2/3, 1/3, 1),
            ("nose", -1/3, 1/3, -1/3, 1/3), ("lips", -1/3, 1/3, -1, -1/3),
        ]:
            previous.select_faces(s, name, [x0-1e-6, .999999, z0-1e-6],
                                  [x1+1e-6, 1.000001, z1+1e-6], 4)
    s.select("all_vertices", dict(kind="vertex_bounds", min=[-2]*3, max=[2]*3), face_count+2)
    head.apply(s, "round", dict(kind="spherize", center=[0, 0, 0],
               radii=[1.4, 1.2, .6] if armor else [1., .85, 1.3],
               strength=1.), "all_vertices")
    head.apply(s, "shading", dict(kind="set_face_shading", shading="smooth"), "grid_faces")
    s.evidence["base"] = head.closed(s.snapshot("base"), face_count)


def normal_extrude(s, target, label, distance, taper=1., segments=2):
    before = s.mesh()
    selected = ids(s, target, 4)
    vertices = {v for fid in selected for v in before["faces"][str(fid)]["vertices"]}
    center = [sum(before["vertices"][str(v)][k] for v in vertices)/len(vertices) for k in range(3)]
    normals = {v: unit([sum(face_normal(before, fid)[k] for fid in selected
                           if v in before["faces"][str(fid)]["vertices"]) for k in range(3)]) for v in vertices}
    head.apply(s, label, dict(kind="extrude_normal_region", params=dict(distance=distance, taper=taper, segments=segments)), target)
    after = s.snapshot(label)
    report = head.closed(after, len(before["faces"])+segments*len(previous.boundary(before, selected)))
    cap = ids(s, label+".cap", 4)
    errors = []
    for old, new in zip(sorted(selected), sorted(cap)):
        source, result = before["faces"][str(old)], after["faces"][str(new)]
        for field in ("corner_uvs", "corner_uv1", "corner_colors", "material", "shading"):
            assert source.get(field) == result.get(field)
        for a, b in zip(source["vertices"], result["vertices"]):
            p = before["vertices"][str(a)]
            expected = [center[k]+taper*(p[k]-center[k])+distance*normals[a][k] for k in range(3)]
            errors.append(math.dist(after["vertices"][str(b)], expected))
    assert max(errors) < 3e-7, errors
    for v in before["vertices"].keys() & after["vertices"].keys():
        if int(v) not in vertices:
            assert before["vertices"][v] == after["vertices"][v]
    s.evidence[label] = dict(maximum_normal_target_error=max(errors), signed_distance=distance, taper=taper, **report)
    return label+".cap"


def inset_oracle(mesh, selected, width, depth, axis):
    """Independent chart supporting-line miters and source triangle lifting."""
    coords = [k for k in range(3) if k != axis]
    loop = previous.boundary(mesh, selected)
    points = [mesh["vertices"][str(v)] for v in loop]
    xy = [[p[k] for k in coords] for p in points]
    area = sum(p[0]*q[1]-p[1]*q[0] for p, q in zip(xy, xy[1:]+xy[:1]))
    sign = 1 if area > 0 else -1
    expected = []
    for i, point in enumerate(xy):
        incoming, outgoing = unit(sub(point, xy[i-1])), unit(sub(xy[(i+1) % len(xy)], point))
        n0, n1 = [-incoming[1]*sign, incoming[0]*sign], [-outgoing[1]*sign, outgoing[0]*sign]
        denom = 1+dot(n0, n1)
        assert denom > .1
        q = [point[k]+width*(n0[k]+n1[k])/denom for k in range(2)]
        heights = []
        for fid in selected:
            for tri in triangles(mesh["faces"][str(fid)]):
                a, b, c = [mesh["vertices"][str(v)] for v in tri]
                a2, b2, c2 = [[p[k] for k in coords] for p in (a, b, c)]
                ab, ac, aq = sub(b2, a2), sub(c2, a2), sub(q, a2)
                determinant = ab[0]*ac[1]-ab[1]*ac[0]
                u = (aq[0]*ac[1]-aq[1]*ac[0])/determinant
                v = (ab[0]*aq[1]-ab[1]*aq[0])/determinant
                if min(u, v, 1-u-v) >= -1e-6:
                    heights.append((1-u-v)*a[axis]+u*b[axis]+v*c[axis])
        assert heights and max(heights)-min(heights) < 1e-6
        position = [0., 0., 0.]
        for k, value in zip(coords, q):
            position[k] = value
        position[axis] = heights[0]+depth
        expected.append(position)
    return expected


def width_inset(s, target, label, axis, rings):
    before = s.mesh()
    selected = ids(s, target, 4)
    original_loop = previous.boundary(before, selected)
    normal = [float(k == axis) for k in range(3)]
    head.apply(s, label, dict(kind="inset_curved_region", params=dict(projection_normal=normal,
               rings=[dict(chart_width=w, depth=d) for w, d in rings])), target)
    after = s.snapshot(label)
    max_error = 0.
    for index, (width, depth) in enumerate(rings, 1):
        expected = inset_oracle(before, selected, width, depth, axis)
        vertices = ids(s, label+f".vertices.loop_{index}", len(expected), "vertex")
        actual = [after["vertices"][str(v)] for v in vertices]
        matches = [min(range(len(actual)), key=lambda i: math.dist(p, actual[i])) for p in expected]
        assert len(set(matches)) == len(matches)
        max_error = max(max_error, max(math.dist(p, actual[i]) for p, i in zip(expected, matches)))
    assert max_error < 5e-7, max_error
    for v in original_loop:
        assert after["vertices"][str(v)] == before["vertices"][str(v)]
    for fid, face in before["faces"].items():
        if int(fid) not in selected:
            assert after["faces"][fid] == face
    report = head.closed(after, len(before["faces"])+len(rings)*len(original_loop))
    s.evidence[label] = dict(maximum_chart_lift_target_error=max_error, **report)
    return label+".cap"


def reshape(s, target, label, axis, factor=.9, shift=.008):
    before = s.mesh()
    selected = ids(s, target, 4)
    loop = previous.boundary(before, selected)
    selected_vertices = {v for fid in selected for v in before["faces"][str(fid)]["vertices"]}
    interior = selected_vertices-set(loop)
    assert len(interior) == 1
    anchors = [before["vertices"][str(v)] for v in loop]
    center = sum(p[axis] for p in anchors)/len(anchors)
    # Two exact landmark pins, with the other six points driving the patch.
    pinned = {0, len(loop)//2}
    points = [[p[k] if k != axis or i in pinned else center+factor*(p[k]-center)+shift
               for k in range(3)] for i, p in enumerate(anchors)]
    strength = .8
    head.apply(s, label, dict(kind="fit_patch_boundary", points=points,
               landmarks=[dict(source=p, point_index=i, pinned=i in pinned) for i, p in enumerate(anchors)],
               pins=None, strength=strength, params=dict(iterations=256, tolerance=.0001)), target)
    after = s.snapshot(label)
    assert before["faces"] == after["faces"] and before["edges"] == after["edges"]
    errors = []
    for i, v in enumerate(loop):
        expected = [a+strength*(b-a) for a, b in zip(anchors[i], points[i])]
        actual = after["vertices"][str(v)]
        errors.append(math.dist(actual, expected))
        if i in pinned:
            assert actual == anchors[i]
    assert max(errors) < 3e-7
    displacement = max(math.dist(before["vertices"][str(v)], after["vertices"][str(v)]) for v in interior)
    assert displacement > 1e-5, displacement
    for v in set(map(int, before["vertices"]))-selected_vertices:
        assert before["vertices"][str(v)] == after["vertices"][str(v)]
    s.evidence[label] = dict(boundary_pins=len(pinned), interior_vertices=len(interior),
        maximum_boundary_target_error=max(errors), maximum_interior_displacement=displacement,
        **head.closed(after, len(before["faces"])))
    return target


def open_mouth(s):
    before = s.mesh()
    rim = ids(s, "lip_bands.vertices.loop_2", 8, "vertex")
    middle = sum(before["vertices"][str(v)][2] for v in rim)/len(rim)
    lower = [v for v in rim if before["vertices"][str(v)][2] < middle-.02]
    upper = [v for v in rim if before["vertices"][str(v)][2] > middle+.02]
    assert lower and upper
    all_vertices = sorted(map(int, before["vertices"]))
    seeds = sorted(set(lower) | {v for v in all_vertices if before["vertices"][str(v)][2] < -1.12})
    s.apply("jaw_controls", [dict(command="set_selection", name=name,
            selection=dict(entities=[dict(kind="vertex", id=v) for v in group]))
            for name, group in (("jaw_seeds", seeds), ("head_vertices", all_vertices))])
    head.apply(s, "open_mouth", dict(kind="character_shape", seeds="jaw_seeds",
        params=dict(kind="masked_transform", center=[0, 0, 0], matrix=driver.IDENTITY,
                    offset=[0, .008, -.055], radius=.42, falloff="smooth")), "head_vertices")
    after = s.snapshot("open-mouth-cage")
    assert before["faces"] == after["faces"] and before["edges"] == after["edges"]
    def opening(mesh):
        return sum(mesh["vertices"][str(v)][2] for v in upper)/len(upper)-sum(mesh["vertices"][str(v)][2] for v in lower)/len(lower)
    assert opening(after) > opening(before)+.01
    s.evidence["open_mouth"] = dict(rim_opening_before=opening(before), rim_opening_after=opening(after),
                                   **head.closed(after, len(before["faces"])))


def run(binary, output, reference, armor):
    s = driver.Session(binary, output, reference)
    try:
        for operation in ("extrude_normal_region", "inset_curved_region", "fit_patch_boundary"):
            s.call(dict(command="describe_operation", operation=operation))
        grid_base(s, armor)
        if armor:
            cap = width_inset(s, "panel", "panel_bands", 2, [(.035, 0.), (.085, -.015)])
            cap = normal_extrude(s, cap, "panel_ridge", .065, .98)
            reshape(s, cap, "panel_contour", 1, .92, .012)
        else:
            normal_extrude(s, "nose", "nose", .13, .75)
            for name in ("left_eye", "right_eye"):
                cap = width_inset(s, name, name+"_bands", 1, [(.018, .012), (.055, -.025)])
                cap = normal_extrude(s, cap, name+"_socket", -.035, .98)
                reshape(s, cap, name+"_contour", 2, .9, .008)
            cap = width_inset(s, "lips", "lip_bands", 1, [(.015, .018), (.045, -.01)])
            reshape(s, cap, "lip_contour", 2, .75, .012)
            normal_extrude(s, cap, "mouth_cavity", -.17, .85, 3)
        label = "armor" if armor else "head"
        cage = s.snapshot(label+"-cage")
        s.export(label+"-cage")
        s.call(dict(command="load", expected_revision=s.rev, path=str(output/(label+"-cage.native.json"))))
        assert s.mesh() == cage
        s.evidence["native_reload_exact"] = True
        if not armor:
            open_mouth(s)
            s.export("open-mouth-cage")
        deformed = s.mesh()
        smooth = head.smooth_levels(s, len(deformed["faces"]), label)
        return dict(cage=cage, deformed=deformed, **smooth)
    finally:
        s.finish()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT/"target/release/mesh-cli")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--mode", choices=("reference", "gpu", "both"), default="both")
    args = parser.parse_args()
    output, binary = args.out.resolve(), args.binary.resolve()
    output.mkdir(parents=True, exist_ok=False)
    digest = hashlib.sha256(binary.read_bytes()).hexdigest()
    modes = ("reference", "gpu") if args.mode == "both" else (args.mode,)
    results = {}
    for mode in modes:
        (output/mode).mkdir()
        results[mode] = {name: run(binary, output/mode/name, mode == "reference", name == "armor")
                         for name in ("head", "armor")}
    comparison = None
    if args.mode == "both":
        assert results["reference"] == results["gpu"]
        counts = {}
        for pattern in ("*-mesh.json", "*.glb"):
            paths = {p.relative_to(output/"reference"): p for p in (output/"reference").rglob(pattern)}
            assert paths.keys() == {p.relative_to(output/"gpu") for p in (output/"gpu").rglob(pattern)}
            for name, path in paths.items():
                assert path.read_bytes() == (output/"gpu"/name).read_bytes(), name
            counts[pattern] = len(paths)
        comparison = dict(exact_mesh_pairs=counts["*-mesh.json"], byte_identical_glb_pairs=counts["*.glb"])
    assert hashlib.sha256(binary.read_bytes()).hexdigest() == digest
    helpers = [Path(previous.__file__), Path(head.__file__), Path(driver.__file__), ROOT/"scripts/check.py"]
    summary = dict(status="pass", binary=str(binary), binary_sha256=digest,
        driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        helper_sha256={str(p.relative_to(ROOT)): hashlib.sha256(p.read_bytes()).hexdigest() for p in helpers},
        comparison=comparison, mode=args.mode,
        checks={mode: {name: json.loads((output/mode/name/"evidence.json").read_text())
                       for name in ("head", "armor")} for mode in results})
    driver.save(output/"summary.json", summary)
    print(json.dumps(dict(summary=str(output/"summary.json"), comparison=comparison), indent=2))


if __name__ == "__main__":
    main()
