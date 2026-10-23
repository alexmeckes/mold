#!/usr/bin/env python3
"""Fresh explicit-reference/actual-GPU proof for authored character quad tools.

Imports the retained foundation client's helpers read-only. Requires an already
built frozen CLI and authored bust cage; never overwrites retained evidence.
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

# Eight-edge loops keep small facial strips resolved at z~1 in f32.
N = 8
driver.N = N


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def retain(source, result):
    for kind in ("vertices", "faces", "edges"):
        assert all(result[kind][key] == value for key, value in source[kind].items()), kind
    for channel, values in source.get("game_attributes", {}).items():
        if isinstance(values, dict):
            assert all(result["game_attributes"][channel][key] == value for key, value in values.items()), channel


def edge_selection(s, name, mesh, loop):
    """Name a count-checked boundary query result at the current revision.

    Numeric IDs are consumed only from this immediate mesh/query response. They
    are never guessed, stored in a construction program or reused after reload.
    """
    pairs = {tuple(sorted((a, b))) for a, b in zip(loop, loop[1:] + loop[:1])}
    edges = [int(key) for key, value in mesh["edges"].items()
             if tuple(sorted(value["vertices"])) in pairs]
    assert len(edges) == len(loop)
    s.apply(name, [dict(command="set_selection", name=name,
                       selection=dict(entities=[dict(kind="edge", id=edge) for edge in edges]))])
    assert len(s.call(dict(command="resolve", name=name))["references"]) == len(loop)
    return name


def loops(s):
    return s.call(dict(command="query", query=dict(kind="boundary_loops")))["selection"]["boundary_loops"]


def area(mesh):
    total = 0.
    for face in mesh["faces"].values():
        points = [mesh["vertices"][str(v)] for v in face["vertices"]]
        indices = [[0, 1, 3], [1, 2, 3]] if len(points) == 4 and face.get("quad_diagonal") == "one_three" else [[0, i, i+1] for i in range(1, len(points)-1)]
        for a, b, c in indices:
            ab = [points[b][k]-points[a][k] for k in range(3)]
            ac = [points[c][k]-points[a][k] for k in range(3)]
            n = [ab[1]*ac[2]-ab[2]*ac[1], ab[2]*ac[0]-ab[0]*ac[2], ab[0]*ac[1]-ab[1]*ac[0]]
            total += math.sqrt(sum(x*x for x in n)) / 2
    return total



def write_context_overlay(out, cage, topology):
    """Derived visual export: distinct coincident shells, with no welding."""
    material = out / "facial-context.mtl"
    material.write_text("newmtl reference\nKd 0.55 0.58 0.62\nd 0.4\n"
                        "newmtl topology1\nKd 0.95 0.25 0.12\n"
                        "newmtl topology2\nKd 0.12 0.6 0.95\n"
                        "newmtl topology3\nKd 0.8 0.15 0.45\n")
    lines = ["# Read-only context: separate reference and retopology shells; no weld.",
             "mtllib facial-context.mtl"]
    cursor = 1
    for name, mesh in [("reference_bust", cage), ("retopology", topology)]:
        lines.append("o " + name)
        mapping = {}
        for vertex, point in mesh["vertices"].items():
            mapping[int(vertex)] = cursor
            cursor += 1
            lines.append("v " + " ".join(str(x) for x in point))
        for face in mesh["faces"].values():
            lines.append("usemtl " + ("reference" if name == "reference_bust" else "topology" + str(face["material"])))
            vertices = face["vertices"]
            if len(vertices) == 4 and face.get("quad_diagonal") is not None:
                triangles = [[0, 1, 3], [1, 2, 3]] if face["quad_diagonal"] == "one_three" else [[0, 1, 2], [0, 2, 3]]
                for triangle in triangles:
                    lines.append("f " + " ".join(str(mapping[vertices[i]]) for i in triangle))
            else:
                lines.append("f " + " ".join(str(mapping[v]) for v in vertices))
    (out / "facial-context.obj").write_text("\n".join(lines) + "\n")


def replay_and_reload(s, label, mesh):
    request = next(row["request"] for row in reversed(s.client.records)
                   if row["request"].get("request_id", "").endswith("-" + label))
    result = s.call(request)
    assert result["receipt"]["replayed"] and s.mesh() == mesh
    s.export(label)
    s.call(dict(command="load", expected_revision=s.rev, path=str(s.out / f"{label}.native.json")))
    assert s.mesh() == mesh
    s.evidence["request_replay_and_native_reload"] = True


def run_anatomy(binary, out, reference_mode, cage):
    s = driver.Session(binary, out, reference_mode)
    try:
        reference = driver.face_reference(cage)
        program = driver.retopo_program(reference)
        driver.save(out / "facial-base-program.json", program)
        s.apply("facial_rings", [dict(command="define_program", program=program)])
        s.apply("bake", [dict(command="bake_program")])
        base = s.snapshot("facial-base")
        assert len(base["faces"]) == 3*N and len(base["vertices"]) == 6*N
        original_loops = loops(s)
        assert len(original_loops) == 6 and all(len(loop) == N for loop in original_loops)
        # The two boundary loops of each authored eye/lip ring are identified by
        # geometry and expanded/shrunk around that feature's explicit center.
        features = [("left_eyelid", -.34, 1.13, .27, .15),
                    ("right_eyelid", .34, 1.13, .27, .15),
                    ("lips", 0., .51, .34, .13)]
        feature_loops = {name: [] for name, *_ in features}
        for loop in original_loops:
            points = [base["vertices"][str(v)] for v in loop]
            center = [sum(p[k] for p in points)/len(points) for k in (0, 2)]
            feature = min(features, key=lambda f: math.dist(center, [f[1], f[2]]))
            name, x, z, rx, rz = feature
            radial = sum(math.hypot((p[0]-x)/rx, (p[2]-z)/rz) for p in points)/len(points)
            feature_loops[name].append((radial, loop))
        created = 0
        for name, x, z, rx, rz in features:
            ranked = sorted(feature_loops[name])
            assert len(ranked) == 2
            outer = ranked[1][1]
            outer_points = [base["vertices"][str(v)] for v in outer]
            # A four-edge upper eyelid / lower lip chain, selected geometrically
            # from the current semantic boundary query. Keep both endpoints.
            sign = -1 if name == "lips" else 1
            selected = set(sorted(range(N), key=lambda i: sign*(outer_points[i][2]+outer_points[(i+1)%N][2]), reverse=True)[:N//2])
            assert len(selected) == N//2
            start = next(i for i in selected if (i-1)%N not in selected)
            chain = [outer[(start+i)%N] for i in range(N//2+1)]
            assert all((start+i)%N in selected for i in range(N//2))
            for row in range(2):
                before = s.mesh()
                points = [before["vertices"][str(v)] for v in chain]
                if row == 0:
                    pairs = {tuple(sorted((a,b))) for a,b in zip(chain,chain[1:])}
                    ids = [int(k) for k,e in before["edges"].items() if tuple(sorted(e["vertices"])) in pairs]
                    assert len(ids) == N//2
                    selection = name+"_chain"
                    s.apply(selection, [dict(command="set_selection",name=selection,
                        selection=dict(entities=[dict(kind="edge",id=edge) for edge in ids]))])
                    assert len(s.call(dict(command="resolve",name=selection))["references"]) == N//2
                else:
                    selection = name+"_row0.edges.frontier"
                label = name+"_row0" if row == 0 else name+"_outer"
                frontier = [[p[0], p[1]-.01, p[2]+sign*.15] for p in points]
                s.apply(label, [dict(command="apply_to_selection", name="$"+selection,
                    operation=dict(kind="retopo_strip", params=dict(anchor=points[0],
                        anchor_tolerance=.00001, frontier=frontier), reference=reference), output_prefix=label)])
                after = s.mesh()
                retain(before, after)
                assert len(after["faces"]) == len(before["faces"])+N//2
                assert len(after["vertices"]) == len(before["vertices"])+N//2+1
                for a,b in zip(chain,chain[1:]):
                    assert sum(a in face["vertices"] and b in face["vertices"] for face in after["faces"].values()) == 2
                assert len(s.call(dict(command="resolve",name=label+".edges.frontier"))["references"]) == N//2
                # The role preserves ordered frontier vertices for continuation.
                projected_role = s.call(dict(command="resolve",name=label+".vertices.projected"))["references"]
                # Resolve yields reference wrappers; use freshly added points and
                # nearest authored correspondence only within this one revision.
                fresh = {int(v):p for v,p in after["vertices"].items() if v not in before["vertices"]}
                assert len(projected_role) == len(fresh) == N//2+1
                chain = [min(fresh,key=lambda v:math.dist(fresh[v],p)) for p in frontier]
                assert len(set(chain)) == len(chain)
                created += N//2
        mesh = s.snapshot("facial-strips")
        retain(base,mesh)
        assert created == 3*N and len(mesh["faces"]) == 6*N and len(mesh["vertices"]) == 9*N+6
        assert len(loops(s)) == 6
        assert all(len(face["vertices"]) == 4 for face in mesh["faces"].values())
        projected = s.surface(dict(kind="inspect_projection", reference=reference,
            points=list(mesh["vertices"].values())))["result"]["projection"]
        assert all(hit["face"] in reference["faces"] for hit in projected["samples"])
        max_distance = max(math.dist(p, h["point"]) for p, h in zip(mesh["vertices"].values(), projected["samples"]))
        assert max_distance < 3e-6
        # A miss must leave all topology, fields, named selections and revision intact.
        current = s.rev
        s.apply("reject_miss", [dict(command="apply_to_selection", name="$lips_outer.edges.frontier",
            operation=dict(kind="retopo_strip", params=dict(anchor=next(p for v,p in mesh["vertices"].items() if v not in before["vertices"]), anchor_tolerance=.00001,
                frontier=[[100,100,100]]*(N//2+1)), reference=reference))], ok=False)
        assert s.mesh() == mesh and s.rev == current
        replay_and_reload(s, "lips_outer", mesh)
        driver.save(out / "reference-bust-mesh.json", cage)
        write_context_overlay(out, cage, mesh)
        s.evidence["connected_eyelids_lips"] = dict(features=3, strips=6, new_quads=3*N,
            total_quads=6*N, boundary_loops=6, surface_distance=max_distance, existing_samples_exact=True,
            context_overlay="facial-context.obj: separate reference and retopology shells; no weld")
    finally:
        s.finish()


def imported(s, name, text):
    path = s.out / (name + ".obj")
    path.write_text(text)
    s.call(dict(command="import_obj", expected_revision=s.rev, path=str(path)))
    return s.mesh()


def all_reference(mesh):
    return dict(mesh=mesh, faces=[int(fid) for fid in mesh["faces"]], max_distance=.5)


SQUARE_VERTICES = "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nv -1 -1 2\nv 1 -1 2\nv 1 1 2\nv -1 1 2\n"


def run_bridge(binary, out, reference_mode):
    s = driver.Session(binary, out, reference_mode)
    try:
        reference_mesh = imported(s, "bridge-reference", SQUARE_VERTICES+"f 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\nf 4 1 5 8\n")
        reference = all_reference(reference_mesh)
        source = imported(s, "bridge-source", SQUARE_VERTICES+"f 1 2 3 4\nf 8 7 6 5\n")
        s.select("first", driver.bounds([-1.001,-1.001,-.001], [1.001,1.001,.001], "edge_bounds"), 4)
        s.select("second", driver.bounds([-1.001,-1.001,1.999], [1.001,1.001,2.001], "edge_bounds"), 4)
        s.apply("bridge", [dict(command="apply_to_selection", name="$first", output_prefix="bridge",
            operation=dict(kind="retopo_bridge", second="$second", reference=reference,
                params=dict(first_anchor=[-1,-1,0], second_anchor=[-1,-1,2], anchor_tolerance=.001,
                            controls=[[0,0,2/3], [0,0,4/3]], segments=2)))])
        mesh = s.snapshot("bridge")
        retain(source, mesh)
        assert len(mesh["faces"]) == 10 and len(mesh["vertices"]) == 12
        assert len(loops(s)) == 0 and abs(area(mesh)-24) < 1e-6
        new = [p for v,p in mesh["vertices"].items() if v not in source["vertices"]]
        assert len(new) == 4 and all(p[2] == 1 for p in new)
        replay_and_reload(s, "bridge", mesh)
        s.evidence["equal_count_bridge"] = dict(source_loop_edges=4, new_quads=8,
            new_vertices=4, area=24, closed=True, existing_samples_exact=True)
    finally:
        s.finish()


def patch_source():
    ring = [[-1,-1],[0,-1],[1,-1],[1,0],[1,1],[0,1],[-1,1],[-1,0]]
    text = "".join(f"v {x} {y} {z}\n" for z in [0,-1] for x,y in ring)
    for i in range(8):
        j = (i+1)%8
        text += f"f {9+i} {9+j} {1+j} {1+i}\n"
    return text


def run_patch(binary, out, reference_mode):
    s = driver.Session(binary, out, reference_mode)
    try:
        reference_mesh = imported(s, "patch-reference", "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nv 0 0 0.25\nf 1 2 5\nf 2 3 5\nf 3 4 5\nf 4 1 5\n")
        reference = all_reference(reference_mesh)
        source = imported(s, "patch-source", patch_source())
        s.select("boundary", driver.bounds([-1.001,-1.001,-.001],[1.001,1.001,.001],"edge_bounds"),8)
        params = dict(corners=[[-1,-1,0],[1,-1,0],[1,1,0],[-1,1,0]], anchor_tolerance=.001,
                      projection_normal=[0,0,1], bulge=[0,0,.3], tangents=[[0,0,0]]*4, material=19)
        s.apply("patch", [dict(command="apply_to_selection", name="$boundary", output_prefix="patch",
            operation=dict(kind="retopo_patch", params=params, reference=reference))])
        mesh = s.snapshot("patch")
        retain(source, mesh)
        assert len(mesh["faces"]) == 12 and len(mesh["vertices"]) == 17
        new = [p for v,p in mesh["vertices"].items() if v not in source["vertices"]]
        assert new == [[0,0,.25]]
        assert len(s.call(dict(command="resolve", name="patch.fill"))["references"]) == 4
        assert len(s.call(dict(command="resolve", name="patch.vertices.projected"))["references"]) == 1
        # Stored ZeroTwo diagonals meet the apex in two cells; the other
        # two contain one flat triangle and one triangle spanning the apex.
        # Vertex conformity does not imply matching reference interiors.
        expected_area = 8+2*math.sqrt(1+.25**2)+1+math.sqrt(1+2*.25**2)
        assert abs(area(mesh)-expected_area) < 1e-6
        replay_and_reload(s, "patch", mesh)
        s.evidence["projected_four_sided_patch"] = dict(new_quads=4, new_vertices=1,
            projected_center=[0,0,.25], expected_area=expected_area, existing_samples_exact=True)
    finally:
        s.finish()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--cage", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--reference-only", action="store_true")
    args = parser.parse_args()
    binary, cage_path, output = (p.resolve() for p in (args.binary, args.cage, args.out))
    if output.exists():
        parser.error("--out must be fresh; retained evidence is never overwritten")
    output.mkdir(parents=True)
    fingerprints = {str(p): digest(p) for p in [binary, cage_path, FOUNDATION, Path(__file__)]}
    report = dict(status="running", binary=str(binary), source_cage=str(cage_path),
                  sha256=fingerprints[str(binary)], input_sha256=fingerprints, executors=[])
    driver.save(output / "report.json", report)
    try:
        cage = json.loads(cage_path.read_text())
        for reference_mode in ([True] if args.reference_only else [True, False]):
            label = "reference" if reference_mode else "gpu"
            root = output / label
            root.mkdir()
            run_anatomy(binary, root / "face", reference_mode, cage)
            run_bridge(binary, root / "bridge", reference_mode)
            run_patch(binary, root / "patch", reference_mode)
            report["executors"].append(label)
        if not args.reference_only:
            snapshots = sorted((output / "reference").rglob("*-mesh.json"))
            for path in snapshots:
                peer = output / "gpu" / path.relative_to(output / "reference")
                assert json.loads(path.read_text()) == json.loads(peer.read_text()), str(path)
            glbs = sorted((output / "reference").rglob("*.glb"))
            for path in glbs:
                assert path.read_bytes() == (output / "gpu" / path.relative_to(output / "reference")).read_bytes(), str(path)
            actual = json.loads((output / "gpu/face/evidence.json").read_text())
            assert actual["backend"] != "explicit-reference" and actual["adapter"]
            report.update(actual_gpu=True, backend=actual["backend"], adapter=actual["adapter"],
                          equal_mesh_snapshots=len(snapshots), byte_identical_glbs=len(glbs))
        else:
            report["actual_gpu"] = False
        assert all(digest(Path(path)) == value for path, value in fingerprints.items()), "frozen input changed"
        report["status"] = "pass"
    except Exception as error:
        report.update(status="fail", error=str(error))
        raise
    finally:
        driver.save(output / "report.json", report)


if __name__ == "__main__":
    main()
