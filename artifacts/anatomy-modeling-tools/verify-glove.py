#!/usr/bin/env python3
"""Verify an attached authored glove patch on explicit CPU and actual GPU executors.

Fresh output only; optimization is paused. This is an open fingerless glove back
sheet, matching the undeformed hand fixture's palm and finger dimensions. It is
not a collision-fitted closed garment or an automatic quad layout experiment.
"""
import argparse
from collections import defaultdict
from datetime import datetime, timezone
import gzip
import hashlib
import json
import struct
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from check import Client, save


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def fixture(path):
    # Same Cartesian palm/finger axes as verify-hand.py. Y cells are half units.
    # Short finger and thumb coverage leaves the hand fixture's tips exposed.
    cells = {(x, y) for x in range(7) for y in range(-2, 6)}
    cells |= {(x, y) for x in (0, 2, 4, 6) for y in range(6, 8)}
    cells |= {(-1, y) for y in range(2, 4)}
    points = sorted({(x + dx, y + dy) for x, y in cells for dx, dy in ((0, 0), (1, 0), (1, 1), (0, 1))})
    indices = {p: i + 1 for i, p in enumerate(points)}
    lines = ["# Authored fingerless glove back sheet; matched to hand palm z=0.3."]
    lines += [f"v {x} {y / 2} 0.36" for x, y in points]
    lines += [f"vt {x / 7} {y / 16}" for x, y in points]
    lines += ["usemtl glove_leather"]
    for x, y in sorted(cells):
        ids = [indices[(x + dx, y + dy)] for dx, dy in ((0, 0), (1, 0), (1, 1), (0, 1))]
        lines.append("f " + " ".join(f"{i}/{i}" for i in ids))
    path.write_text("\n".join(lines) + "\n")
    return dict(palm_bounds=[[0, 0, 0.36], [7, 3, 0.36]], hand_top_z=0.3,
                authored_clearance=0.06, fingerless_end_y=4, cuff_end_y=-1,
                source_faces=len(cells), source_vertices=len(points), central_patch_faces=16)


def preset(kind):
    index = lambda x, y: x if y == 0 else 4 + y if x == 4 else 12 - x if y == 4 else 16 - y if x == 0 else 16 + (y - 1) * 3 + x - 1
    positions = {index(x, y): [float(x), float(y), 0.] for y in range(5) for x in range(5)}
    quads = [[index(x, y), index(x + 1, y), index(x + 1, y + 1), index(x, y + 1)] for y in range(4) for x in range(4)]
    quads[5] = [16, 17, 20, 23]
    quads[9] = [23, 22, 19, 16]
    if kind == "vertical_pole_quartet":
        lookup = {index(x, y): index(4 - y, x) for y in range(5) for x in range(5)}
        quads = [[lookup[i] for i in q] for q in quads]
    neighbors = [set() for _ in range(25)]
    for q in quads:
        for a, b in zip(q, q[1:] + q[:1]):
            neighbors[a].add(b)
            neighbors[b].add(a)
    # Explicit guide authoring in the driver, separate from runtime construction.
    for _ in range(500):
        for i in range(16, 25):
            positions[i] = [sum(positions[j][axis] for j in neighbors[i]) / len(neighbors[i]) for axis in range(3)]
    guides = [[1 + positions[i][0], 0.5 + positions[i][1] * 0.5, 0.36] for i in range(16, 25)]
    return dict(boundary_anchor=[1., 0.5, 0.36], anchor_tolerance=1e-4,
                interior_points=guides, topology=dict(kind=kind), reference=None)


def incidence(mesh):
    edges = defaultdict(list)
    for face_id, face in mesh["faces"].items():
        vertices = face["vertices"]
        for a, b in zip(vertices, vertices[1:] + vertices[:1]):
            edges[tuple(sorted((a, b)))].append((face_id, a, b))
    return edges


def topology(mesh):
    edges = incidence(mesh)
    adjacency = defaultdict(set)
    for owners in edges.values():
        assert len(owners) in (1, 2)
        if len(owners) == 2:
            (a, u, v), (b, w, x) = owners
            assert (u, v) == (x, w)
            adjacency[a].add(b)
            adjacency[b].add(a)
    seen = set()
    queue = [next(iter(mesh["faces"]))]
    while queue:
        f = queue.pop()
        if f not in seen:
            seen.add(f)
            queue.extend(adjacency[f] - seen)
    assert len(seen) == len(mesh["faces"])
    area = 0.
    for f in mesh["faces"].values():
        assert len(f["vertices"]) == 4
        points = [mesh["vertices"][str(v)] for v in f["vertices"]]
        area += sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(points, points[1:] + points[:1])) * 0.5
    euler = len(mesh["vertices"]) - len(edges) + len(mesh["faces"])
    assert euler == 1
    return dict(vertices=len(mesh["vertices"]), edges=len(edges), faces=len(mesh["faces"]),
                boundary_edges=sum(len(o) == 1 for o in edges.values()), euler=euler,
                connected_components=1, signed_xy_area=area)


def audit(source, after, selected, roles):
    before_topology, after_topology = topology(source), topology(after)
    assert abs(before_topology["signed_xy_area"] - after_topology["signed_xy_area"]) < 2e-6
    assert {k: v for k, v in before_topology.items() if k != "signed_xy_area"} == {
        k: v for k, v in after_topology.items() if k != "signed_xy_area"}
    assert len(roles["patch"]) == 16 and len(roles["vertices.interior"]) == 9
    assert len(roles["vertices.boundary"]) == len(roles["edges.boundary"]) == 16
    assert len(roles["vertices.poles_3"]) == len(roles["vertices.poles_5"]) == 2
    for v in roles["vertices.boundary"]:
        assert source["vertices"][str(v)] == after["vertices"][str(v)]
    for e in roles["edges.boundary"]:
        assert source["edges"][str(e)] == after["edges"][str(e)]
    # The central replacement remains attached: all sixteen boundary edges
    # have exactly two owners in the complete glove, before and after.
    old_edges, new_edges = incidence(source), incidence(after)
    for e in roles["edges.boundary"]:
        pair = tuple(sorted(after["edges"][str(e)]["vertices"]))
        assert len(old_edges[pair]) == len(new_edges[pair]) == 2
    for role, valence in (("vertices.poles_3", 3), ("vertices.poles_5", 5)):
        for v in roles[role]:
            assert sum(v in edge for edge in new_edges) == valence
    retired = set(map(str, selected))
    assert retired.isdisjoint(after["faces"])
    for face_id, f in source["faces"].items():
        if face_id not in retired:
            assert after["faces"][face_id] == f
            for channel in ("uv1", "colors"):
                assert after.get("game_attributes", {}).get(channel, {}).get(face_id) == source.get("game_attributes", {}).get(channel, {}).get(face_id)
    for face_id in roles["patch"]:
        f = after["faces"][str(face_id)]
        for i, v in enumerate(f["vertices"]):
            x, y, z = after["vertices"][str(v)]
            assert abs(z - 0.36) < 2e-7
            assert abs(f["corner_uvs"][i][0] - x / 7) < 2e-6
            assert abs(f["corner_uvs"][i][1] - y / 8) < 2e-6
            uv1 = after["game_attributes"]["uv1"][str(face_id)][i]
            assert abs(uv1[0] - x / 7) < 2e-6 and abs(uv1[1] - y / 8) < 2e-6
            assert all(abs(a - b) < 2e-7 for a, b in zip(
                after["game_attributes"]["colors"][str(face_id)][i], [0.18, 0.08, 0.035, 1.]))
    return dict(topology=after_topology, attached_boundary_edges=16, exact_boundary_vertices=16,
                poles_3=2, poles_5=2, unchanged_outside_faces=len(source["faces"]) - 16,
                coherent_uv0_uv1_colors=True, replaced_faces_retired=True)


def write_obj(path, mesh):
    """Explicit geometry/UV0 interchange; richer fields stay in native and GLB."""
    vertex_indices = {v: i + 1 for i, v in enumerate(mesh["vertices"])}
    lines = ["# Derived geometry/UV0 only; UV1/colors are retained in glove.native.json and glove.glb."]
    lines += ["v " + " ".join(map(str, p)) for p in mesh["vertices"].values()]
    corner_index = 1
    for f in mesh["faces"].values():
        lines += ["vt " + " ".join(map(str, uv)) for uv in f["corner_uvs"]]
    for f in mesh["faces"].values():
        lines.append(f"usemtl material_{f['material']}")
        lines.append("s 1" if f["shading"] == "smooth" else "s off")
        lines.append("f " + " ".join(
            f"{vertex_indices[str(v)]}/{corner_index+i}" for i, v in enumerate(f["vertices"])))
        corner_index += len(f["vertices"])
    path.write_text("\n".join(lines) + "\n")


def glb_fields(path):
    data = path.read_bytes()
    magic, version, size = struct.unpack_from("<III", data)
    assert magic == 0x46546C67 and version == 2 and size == len(data)
    length, kind = struct.unpack_from("<II", data, 12)
    assert kind == 0x4E4F534A
    document = json.loads(data[20:20+length])
    primitives = [p for mesh in document["meshes"] for p in mesh["primitives"]]
    required = {"POSITION", "NORMAL", "TEXCOORD_0", "TEXCOORD_1", "COLOR_0"}
    assert primitives and all(required <= set(p["attributes"]) for p in primitives)
    return sorted(required)


def compress(out):
    path = out / "protocol.json"
    if path.exists():
        data = path.read_bytes()
        compressed = gzip.compress(data, mtime=0)
        assert gzip.decompress(compressed) == data
        (out / "protocol.json.gz").write_bytes(compressed)
        path.unlink()


def run(binary, out, source_path, reference):
    out.mkdir()
    client = Client(binary, out, reference, response_timeout=240)
    snapshots, report = {}, {}
    def revision():
        return client.call(dict(command="inspect"))["revision"]
    def mesh():
        return client.call(dict(command="get_mesh"))["mesh"]
    def apply(name, commands, ok=True):
        return client.call(dict(command="apply", request_id=name, expected_revision=revision(), commands=commands), ok=ok)
    def roles(prefix):
        return {role: [ref["entity"]["id"] for ref in client.call(dict(command="resolve", name=prefix + "." + role))["references"]]
                for role in ("patch", "vertices.boundary", "vertices.interior", "vertices.poles_3", "vertices.poles_5", "edges.boundary")}
    try:
        caps = client.call(dict(command="capabilities"))
        report.update(backend=caps["backend"], adapter=caps["adapter"])
        assert (caps["backend"] == "explicit-reference") == reference
        assert reference or caps["adapter"]
        client.call(dict(command="describe_operation", operation="quad_junction"))
        client.call(dict(command="import_obj", path=str(source_path), expected_revision=revision()))
        apply("glove-fields", [dict(command="select_query", name="glove", query=dict(kind="normal", direction=[0,0,1], min_dot=0.999)),
                               dict(command="apply_to_selection", name="$glove", operation=dict(kind="game", edit=dict(kind="project_uv", projection=dict(kind="planar", origin=[0,0,0], u=[1/7,0,0], v=[0,1/8,0]), channel=1))),
                               dict(command="apply_to_selection", name="$glove", operation=dict(kind="game", edit=dict(kind="set_colors", rgba=[0.18,0.08,0.035,1]))),
                               dict(command="apply_to_selection", name="$glove", operation=dict(kind="set_face_shading", shading="smooth")),
                               dict(command="select_query", name="central", query=dict(kind="face_bounds", min=[1-1e-6,0.5-1e-6,0.35], max=[5+1e-6,2.5+1e-6,0.37], mode="contained"))])
        selected = [r["entity"]["id"] for r in client.call(dict(command="resolve", name="central"))["references"]]
        assert len(selected) == 16
        snapshots["source"] = mesh()
        source_topology = topology(snapshots["source"])
        assert source_topology["faces"] == 66 and abs(source_topology["signed_xy_area"] - 33.) < 1e-6
        previous_positions = None
        for name, selection, kind in (("horizontal", "$central", "horizontal_pole_quartet"), ("vertical", "$horizontal.patch", "vertical_pole_quartet")):
            before = mesh()
            commands = [dict(command="apply_to_selection", name=selection, operation=dict(kind="quad_junction", params=preset(kind)), output_prefix=name)]
            at = revision()
            prepared = client.call(dict(command="prepare", request_id=name, expected_revision=at, commands=commands))
            assert mesh() == before and revision() == at
            client.call(dict(command="commit", token=prepared["token"]))
            result = mesh()
            output = roles(name)
            report[name] = audit(before, result, selected, output)
            pole_positions = [result["vertices"][str(v)] for v in output["vertices.poles_3"]]
            assert previous_positions is None or previous_positions != pole_positions
            previous_positions = pole_positions
            selected = output["patch"]
            snapshots[name] = result
            save(out / f"{name}-roles.json", output)
            replay = client.call(dict(command="apply", request_id=name, expected_revision=at, commands=commands))
            assert replay["receipt"]["replayed"] and mesh() == result
        saved = mesh()
        bad = preset("horizontal_pole_quartet")
        bad["interior_points"][0] = [50,50,0.36]
        at = revision()
        failure = apply("bad-guide", [dict(command="apply_to_selection", name="$vertical.patch", operation=dict(kind="quad_junction", params=bad))], False)
        assert mesh() == saved and revision() == at
        report["atomic_invalid_guide"] = failure["diagnostic"]["code"]
        client.call(dict(command="undo", expected_revision=revision()))
        assert mesh() == snapshots["horizontal"]
        client.call(dict(command="redo", expected_revision=revision()))
        assert mesh() == snapshots["vertical"]
        checkpoint = out / "glove.native.json"
        client.call(dict(command="save", path=str(checkpoint)))
        client.call(dict(command="load", path=str(checkpoint), expected_revision=revision()))
        assert mesh() == snapshots["vertical"]
        assert client.call(dict(command="intersections"))["intersections"] == []
        write_obj(out / "glove.obj", snapshots["vertical"])
        client.call(dict(command="export_glb", path=str(out / "glove.glb")))
        report["glb_fields"] = glb_fields(out / "glove.glb")
        client.call(dict(command="view", path=str(out / "viewer.html")))
        for name, value in snapshots.items():
            save(out / f"{name}.mesh.json", value)
        save(out / "glove.mesh.json", snapshots["vertical"])
        report.update(private_preview=True, replay=True, undo_redo=True, native_reopen=True,
                      intersection_free=True, pole_relocation=True,
                      continuation_selection="vertical.patch", clearance_is_authored_not_collision_fitted=True,
                      obj_scope="Derived geometry/UV0; native and GLB retain UV1/colors.")
    finally:
        client.close()
        compress(out)
    return report, snapshots


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/mesh-cli")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--reference-only", action="store_true")
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    binary = args.binary.resolve()
    source = out / "glove-source.obj"
    fixture_info = fixture(source)
    report = dict(status="running", timestamp_utc=datetime.now(timezone.utc).isoformat(),
                  optimization="paused", binary_sha256=digest(binary), driver_sha256=digest(Path(__file__)),
                  source_sha256=digest(source), fixture=fixture_info,
                  limits="Authored open fingerless back sheet; no closed garment fit, automatic layout, or deformation collision claim.")
    save(out / "report.json", report)
    try:
        snapshots = {}
        for reference in ([True] if args.reference_only else [True, False]):
            backend = "reference" if reference else "gpu"
            print(backend, flush=True)
            report[backend], snapshots[backend] = run(binary, out / backend, source, reference)
            save(out / "report.json", report)
        if not args.reference_only:
            assert snapshots["reference"] == snapshots["gpu"]
            assert (out / "reference/glove.glb").read_bytes() == (out / "gpu/glove.glb").read_bytes()
        assert digest(binary) == report["binary_sha256"]
        assert digest(Path(__file__)) == report["driver_sha256"]
        assert digest(source) == report["source_sha256"]
        report.update(status="pass", actual_gpu_checked=not args.reference_only,
                      complete_mesh_snapshots_equal=not args.reference_only, glb_bytes_equal=not args.reference_only,
                      snapshots_per_backend=len(snapshots["reference"]))
    except BaseException as error:
        report.update(status="fail", error=str(error))
        raise
    finally:
        save(out / "report.json", report)
    print(json.dumps({key: report[key] for key in ("status", "actual_gpu_checked", "snapshots_per_backend")}, indent=2))


if __name__ == "__main__":
    main()
