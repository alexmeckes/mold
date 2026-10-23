#!/usr/bin/env python3
"""Fresh-output acceptance for unfolded surface cuts and curve-guided glove creases.

Uses a frozen CLI. Reference and actual GPU sessions receive identical authored
inputs and must publish identical meshes. Existing retained evidence is never
rerun in place. Supply both glove checkpoints for the complete continuation.
"""
import argparse
import copy
import gzip
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import struct
import sys

sys.dont_write_bytecode = True

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("geometry_check", ROOT / "scripts/check.py")
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)


def save(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n")


def sub(a, b):
    return [x-y for x, y in zip(a, b)]


def dot(a, b):
    return sum(x*y for x, y in zip(a, b))


def cross(a, b):
    return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]


def unit(a):
    n = math.sqrt(dot(a, a))
    return [x/n for x in a]


def normal(mesh, face):
    p = [mesh["vertices"][str(v)] for v in mesh["faces"][str(face)]["vertices"]]
    return unit(cross(sub(p[1], p[0]), sub(p[2], p[0])))


def centroid(mesh, face):
    ps = [mesh["vertices"][str(v)] for v in mesh["faces"][str(face)]["vertices"]]
    return [sum(p[k] for p in ps)/len(ps) for k in range(3)]



def write_obj(path, mesh):
    """Derived geometry/UV0; richer fields remain in native, GLB and mesh JSON."""
    indices={v:i+1 for i,v in enumerate(mesh["vertices"])}
    rows=["# Derived geometry/UV0 only; UV1/colors retained in native/GLB/mesh JSON."]
    rows += ["v "+" ".join(map(str,p)) for p in mesh["vertices"].values()]
    for face in mesh["faces"].values():
        assert not face.get("hole_starts",[]), "derived OBJ writer needs hole-free output cells"
        rows += ["vt "+" ".join(map(str,uv)) for uv in face["corner_uvs"]]
    corner=1
    for face in mesh["faces"].values():
        rows += [f"usemtl material_{face['material']}", "s 1" if face.get("shading","flat")=="smooth" else "s off"]
        rows += ["f "+" ".join(f"{indices[str(v)]}/{corner+i}" for i,v in enumerate(face["vertices"]))]
        corner+=len(face["vertices"])
    path.write_text("\n".join(rows)+"\n")


class Session:
    def __init__(self, binary, directory, reference):
        directory.mkdir(parents=True)
        self.directory = directory
        self.client = check.Client(binary, directory, reference, response_timeout=180)
        self.revision = 0
        self.serial = 0
        self.caps = self.client.call(dict(command="capabilities"))
        assert (self.caps["backend"] == "explicit-reference") == reference

    def call(self, command, **kwargs):
        return self.client.call(dict(command=command, **kwargs))

    def mesh(self):
        return self.call("get_mesh")["mesh"]

    def apply(self, commands, prefix="edit", replay=False):
        self.serial += 1
        request = dict(command="apply", request_id=f"{prefix}-{self.serial}", expected_revision=self.revision, commands=commands)
        result = self.client.call(request)
        self.revision = result["current_revision"]
        if replay:
            repeated = self.client.call(request)
            assert repeated["receipt"]["replayed"] and repeated["current_revision"] == self.revision
        return result

    @staticmethod
    def direct(operation):
        if "parameters" in operation:
            return operation
        return dict(kind=operation["kind"], parameters={k:v for k,v in operation.items() if k!="kind"})

    def operation(self, operation, prefix="edit", replay=False):
        operation = self.direct(operation)
        return self.apply([dict(command="operation", operation=operation, output_prefix=prefix)], prefix, replay)

    def selections(self, faces, extra=()):
        commands = [dict(command="set_selection", name="triangles", selection=dict(entities=[dict(kind="face", id=int(f)) for f in faces]))]
        commands += [dict(command="set_selection", name=f"route.{f}", selection=dict(entities=[dict(kind="face", id=int(f))])) for f in faces]
        commands += [dict(command="set_selection", name=name, selection=dict(entities=[dict(kind="vertex", id=int(v)) for v in vertices])) for name, vertices in extra]
        self.apply(commands, "selections")

    def sculpt(self, params, pins=None, masks=(), prefix="crease"):
        op = dict(kind="curve_sculpt", pins=pins, masks=list(masks), params=params)
        return self.apply([dict(command="apply_to_selection", name="triangles", operation=op, output_prefix=prefix)], prefix)

    def trace(self, params):
        before = self.mesh()
        result = self.call("character_surface", expected_revision=self.revision,
                           request=dict(kind="inspect_surface_trace", selection="triangles", params=params))
        assert result["revision"] == self.revision and result["executor"] == "cpu-derived-surface"
        assert self.mesh() == before
        return result["result"]["report"]

    def load(self, path):
        self.call("load", expected_revision=self.revision, path=str(path))
        self.revision = self.call("inspect")["revision"]

    def rejected(self, operation):
        before = self.mesh()
        self.serial += 1
        failure = self.client.call(dict(command="apply", request_id=f"reject-{self.serial}", expected_revision=self.revision,
                                        commands=[dict(command="operation", operation=self.direct(operation))]), ok=False)
        assert self.mesh() == before
        return failure.get("diagnostic")

    def snapshot(self, stem):
        mesh = self.mesh()
        save(self.directory / f"{stem}.mesh.json", mesh)
        for command, suffix in [("save", "native.json"), ("export_glb", "glb"), ("view", "html")]:
            self.call(command, path=str(self.directory / f"{stem}.{suffix}"))
        write_obj(self.directory / f"{stem}.obj",mesh)
        data = (self.directory / f"{stem}.glb").read_bytes()
        assert data[:4] == b"glTF" and struct.unpack_from("<II", data, 4) == (2, len(data))
        return mesh

    def close(self):
        self.client.close()


def path(spans, closed=False):
    return dict(spans=spans, closed=closed, mark_seam=True)


def span(route, start, end):
    return dict(route=[f"route.{f}" for f in route], start=start, end=end)


def direct_path(params):
    params = copy.deepcopy(params)
    for s in params["spans"]:
        s["route"] = [int(name.split(".")[-1]) for name in s["route"]]
    return params


def attributes(session, faces):
    for channel in [1]:
        session.operation(dict(kind="game", parameters=dict(kind="edit", faces=faces,
            edit=dict(kind="project_uv", channel=channel, projection=dict(kind="planar", origin=[0, 0, 0], u=[1, 0, 0], v=[0, 1, 0])))), f"uv{channel}")
    for i, f in enumerate(faces):
        session.operation(dict(kind="game", parameters=dict(kind="edit", faces=[f], edit=dict(kind="set_colors", rgba=[0.25+0.2*i, 0.4, 0.6, 1]))), "colors")


def folded_obj(directory, symmetric=False):
    ps = [[-1, 0, 0], [0, 0, 0], [0, 1, 0], [1, 0, 0 if symmetric else 1]]
    if not symmetric:
        ps = [[0.8*x-0.36*y+0.48*z, 0.6*x+0.48*y-0.64*z, 0.8*y+0.6*z] for x, y, z in ps]
    filename = directory / "folded.obj"
    rows = ["v " + " ".join(map(str, p)) for p in ps]
    for face, indices in enumerate([[0, 1, 2], [1, 3, 2]]):
        rows += ["vt " + " ".join(map(str, [ps[i][0]+10*face, ps[i][1]-10*face])) for i in indices]
    rows += ["usemtl left", "f 1/1 2/2 3/3", "usemtl right", "f 2/4 4/5 3/6"]
    filename.write_text("\n".join(rows)+"\n")
    return filename


def cut_cycle(mesh, ids):
    degree = {}
    adjacency = {}
    for edge in ids:
        e = mesh["edges"][str(edge)]
        assert e["seam"]
        a,b=e["vertices"]
        adjacency.setdefault(a,set()).add(b)
        adjacency.setdefault(b,set()).add(a)
        for v in e["vertices"]:
            degree[v] = degree.get(v, 0)+1
    assert degree and all(n == 2 for n in degree.values()), degree
    reached=set()
    queue=[next(iter(degree))]
    while queue:
        v=queue.pop()
        if v not in reached:
            reached.add(v)
            queue.extend(adjacency[v]-reached)
    assert reached == set(degree), "cut output must be one connected closed seam cycle"
    return len(degree)


def output_ids(session, name):
    result = session.call("resolve", name=name)
    entities = result.get("selection", result).get("entities")
    if entities is None:
        entities = [v.get("entity", v) for v in result.get("references", [])]
    assert entities, result
    return [int(e["id"]) for e in entities]


def independent_fixture(binary, directory, reference):
    s = Session(binary, directory, reference)
    try:
        obj = folded_obj(directory)
        s.call("import_obj", expected_revision=0, path=str(obj))
        s.revision = s.call("inspect")["revision"]
        faces = sorted(map(int, s.mesh()["faces"]))
        a, b = faces
        attributes(s, faces)
        mesh = s.mesh()
        vertices = mesh["faces"][str(a)]["vertices"]
        s.selections(faces, [("pins", [vertices[0]]), ("mask", [vertices[1]])])
        across = path([span(faces, [.5, 0, .5], [0, .5, .5])])
        trace = s.trace(across)
        assert len(trace["pieces"]) == 2
        expected = .5+.5*math.sqrt(2)
        assert abs(trace["length"]-expected) < 3e-7
        checkpoint = directory / "source.native.json"
        s.call("save", path=str(checkpoint))
        source = s.mesh()
        brush_checks = {}
        for brush in ["clay", "pinch", "flatten"]:
            s.load(checkpoint)
            # Source-space expected positions are independent of GPU construction.
            params = dict(path=path([span([a], [.6, .3, .1], [.1, .3, .6])]), samples=[dict(width=2, depth=.2)]*2,
                          brush=brush, falloff="constant", symmetry=None)
            # Only the owning triangle is editable for this analytic test.
            s.selections([a], [("pins", [vertices[0]]), ("mask", [vertices[1]])])
            s.sculpt(params, pins="pins", masks=[dict(selection="mask", weight=.5)])
            out = s.mesh()
            assert out["faces"] == source["faces"] and out["edges"] == source["edges"] and out["game_attributes"] == source["game_attributes"]
            assert out["vertices"][str(vertices[0])] == source["vertices"][str(vertices[0])]
            if brush in ["clay", "flatten"]:
                n = normal(source, a)
                for v, distance in [(vertices[1], .1), (vertices[2], .2)]:
                    expected_p = [source["vertices"][str(v)][k]+n[k]*distance for k in range(3)]
                    assert math.dist(expected_p, out["vertices"][str(v)]) < 2e-6
            else:
                assert out["vertices"][str(vertices[1])] != source["vertices"][str(vertices[1])]
            brush_checks[brush] = True
        s.load(checkpoint)
        bad = dict(kind="surface_trace", faces=faces, params=direct_path(path([span([a, a], [.5, 0, .5], [0, .5, .5])])))
        rejection = s.rejected(bad)
        # Actual curved, closed nonconvex panel, independently authored in the
        # original two half-sheet coordinates; no global projection assumption.
        anchors = [(-.2, .1), (.3, .1), (.3, .25), (.1, .25), (.1, .4), (-.2, .4)]
        def anchor(p):
            x, y = p
            return (a, [-x, 1+x-y, y]) if x < 0 else (b, [1-x-y, x, y])
        spans = []
        for i, p in enumerate(anchors):
            f, w = anchor(p)
            g, q = anchor(anchors[(i+1) % len(anchors)])
            spans.append(span([f] if f == g else [f, g], w, q))
        params = path(spans, closed=True)
        report = s.trace(params)
        assert len(report["pieces"]) == 8
        direct = s.direct(dict(kind="surface_trace", faces=faces, params=direct_path(params)))
        prepared = s.call("prepare", request_id="panel-preview", expected_revision=s.revision,
                          commands=[dict(command="operation", operation=direct, output_prefix="panel")])
        assert s.mesh() == source
        s.call("discard", token=prepared["token"])
        s.operation(dict(kind="surface_trace", faces=faces, params=direct_path(params)), "panel", replay=True)
        out = s.mesh()
        seam = output_ids(s, "panel.edges.cut")
        assert len(seam) == 8
        cut_cycle(out, seam)
        parents={source["faces"][str(f)]["material"]:(i,f) for i,f in enumerate(faces)}
        for f,face in out["faces"].items():
            chart,parent=parents[face["material"]]
            color=source["game_attributes"]["colors"][str(parent)][0]
            for i,v in enumerate(face["vertices"]):
                xyz=out["vertices"][str(v)]
                assert math.dist(face["corner_uvs"][i],[xyz[0]+10*chart,xyz[1]-10*chart])<4e-6
                assert math.dist(out["game_attributes"]["uv1"][f][i],xyz[:2])<2e-6
                assert math.dist(out["game_attributes"]["colors"][f][i],color)<1e-6
        assert all(out["vertices"][v] == p for v, p in source["vertices"].items())
        captured = s.snapshot("folded-nonconvex-panel")
        s.call("undo", expected_revision=s.revision)
        s.revision = s.call("inspect")["revision"]
        assert s.mesh() == source
        s.call("redo", expected_revision=s.revision)
        s.revision = s.call("inspect")["revision"]
        assert s.mesh() == captured
        s.load(directory / "folded-nonconvex-panel.native.json")
        assert s.mesh() == captured
        return captured, dict(backend=s.caps["backend"], adapter=s.caps.get("adapter"), brushes=brush_checks,
                              independent_unfolded_length_error=abs(trace["length"]-expected), nonconvex_intervals=8,
                              closed_cut_edges=len(seam), rejected_route=rejection, replay=True, undo_redo_native=True,
                              independent_uv0_uv1_colors_materials=True, preview_discard=True)
    finally:
        s.close()



def symmetry_fixture(binary, directory, reference):
    s = Session(binary, directory, reference)
    try:
        obj = folded_obj(directory, symmetric=True)
        s.call("import_obj", expected_revision=0, path=str(obj))
        s.revision = s.call("inspect")["revision"]
        source = s.mesh()
        faces = sorted(map(int, source["faces"]))
        a = faces[0]
        left = next(int(v) for v,p in source["vertices"].items() if p[0] == -1)
        right = next(int(v) for v,p in source["vertices"].items() if p[0] == 1)
        s.selections(faces)
        params = dict(path=path([span([a], [.6,.3,.1], [.1,.3,.6])]),
                      samples=[dict(width=.5,depth=.1)]*2, brush="clay",falloff="constant",
                      symmetry=dict(plane=dict(origin=[0,0,0], normal=[1,0,0]), tolerance=1e-6))
        bad = dict(kind="curve_sculpt",faces=faces,pins=[left],masks=[],
                   params=dict(params,path=direct_path(params["path"])))
        s.rejected(bad)
        s.sculpt(params, prefix="symmetric_curve")
        mesh = s.mesh()
        assert abs(mesh["vertices"][str(left)][2]-.1)<1e-6
        assert mesh["vertices"][str(left)][2] == mesh["vertices"][str(right)][2]
        for p in mesh["vertices"].values():
            reflected=[-p[0],p[1],p[2]]
            assert sum(math.dist(reflected,q)<1e-6 for q in mesh["vertices"].values())==1
        s.snapshot("symmetric-crease")
        return mesh,dict(matching_symmetry=True,mismatched_pins_rejected=True,
                         mirrored_influence=True,backend=s.caps["backend"],adapter=s.caps.get("adapter"))
    finally:
        s.close()


def glove(binary, directory, reference, checkpoint):
    s = Session(binary, directory, reference)
    try:
        s.load(checkpoint)
        original = s.mesh()
        quads = sorted(int(f) for f, value in original["faces"].items() if len(value["vertices"]) == 4)
        assert 1 <= len(quads) <= 256
        s.operation(dict(kind="triangulate_faces", faces=quads), "glove_triangles")
        triangulated = s.mesh()
        crease_reports = []
        for i, x in enumerate([.5, 2.5, 4.5, 6.5]):
            current = s.mesh()
            region = sorted(int(f) for f in current["faces"] if abs(centroid(current, f)[0]-x) < 1.1 and 1.8 < centroid(current, f)[1] < 3.7)
            assert 1 <= len(region) <= 128
            center = min(region, key=lambda f: math.dist(centroid(current, f), [x, 2.8, .36]))
            s.selections(region)
            params = dict(path=path([span([center], [.6, .3, .1], [.1, .3, .6])]),
                          samples=[dict(width=.75, depth=-.012), dict(width=.55, depth=-.025)],
                          brush="clay", falloff="smooth", symmetry=None)
            s.trace(params["path"])
            s.sculpt(params, prefix=f"knuckle{i}")
            moved = output_ids(s, f"knuckle{i}.vertices.moved")
            assert moved
            crease_reports.append(dict(index=i, authored_center_x=x, moved_vertices=len(moved)))
        sculpted = s.mesh()
        assert sculpted["faces"] == triangulated["faces"] and sculpted["game_attributes"] == triangulated["game_attributes"]
        # Pick an actual curved hinge from the current revision, inside the dorsal
        # panel. Authored anchors and route then drive the intrinsic cut.
        incidence = {}
        for f, face in sculpted["faces"].items():
            for j, v in enumerate(face["vertices"]):
                incidence.setdefault(tuple(sorted([v, face["vertices"][(j+1) % 3]])), []).append(int(f))
        candidates = []
        for edge, fs in incidence.items():
            if len(fs) != 2:
                continue
            c = centroid(sculpted, fs[0])
            angle = 1-dot(normal(sculpted, fs[0]), normal(sculpted, fs[1]))
            all_ids=set(sculpted["faces"][str(fs[0])]["vertices"]+sculpted["faces"][str(fs[1])]["vertices"])
            points=[sculpted["vertices"][str(v)] for v in all_ids]
            width=max(p[0] for p in points)-min(p[0] for p in points)
            height=max(p[1] for p in points)-min(p[1] for p in points)
            if .1 < c[0] < 1.1 and 2.0 < c[1] < 2.8 and width>.8 and height>.4 and 1e-8 < angle < .2:
                candidates.append((angle, edge, fs))
        assert candidates, "glove crease field did not create a usable curved panel corridor"
        angle, shared, (a, b) = max(candidates)
        def anchor(f, t):
            ids = sculpted["faces"][str(f)]["vertices"]
            return [.4 if v not in shared else .6*(t if v == shared[0] else 1-t) for v in ids]
        a0, a1, b0, b1 = anchor(a, .2), anchor(a, .8), anchor(b, .2), anchor(b, .8)
        params = path([span([a], a0, a1), span([a, b], a1, b1), span([b], b1, b0), span([b, a], b0, a0)], True)
        s.selections([a, b])
        report = s.trace(params)
        assert len(report["pieces"]) == 6
        s.operation(dict(kind="surface_trace", faces=[a, b], params=direct_path(params)), "glove_panel", replay=True)
        final = s.mesh()
        seam = output_ids(s, "glove_panel.edges.cut")
        cut_cycle(final, seam)
        assert len(seam) == 6 and all(final["vertices"][v] == p for v, p in sculpted["vertices"].items())
        snapshot = s.snapshot("patterned-glove")
        s.load(directory / "patterned-glove.native.json")
        assert s.mesh() == snapshot
        return snapshot, dict(backend=s.caps["backend"], adapter=s.caps.get("adapter"), source=str(checkpoint),
                              source_sha256=hashlib.sha256(checkpoint.read_bytes()).hexdigest(), source_quads=len(quads),
                              creases=crease_reports, hinge_normal_dot=1-angle, panel_intervals=6, cut_edges=len(seam),
                              original_positions_preserved_by_cut=True, read_only_trace=True, native_roundtrip=True)
    finally:
        s.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--glove-reference", type=Path)
    parser.add_argument("--glove-gpu", type=Path)
    parser.add_argument("--reference-only", action="store_true", help="Preflight only; never reports GPU validation")
    args = parser.parse_args()
    args.binary = args.binary.resolve()
    out = args.out.resolve()
    if out.exists():
        parser.error("--out must be fresh; retained evidence is never overwritten")
    out.mkdir(parents=True)
    digest = hashlib.sha256(args.binary.read_bytes()).hexdigest()
    report = dict(status="running", binary=str(args.binary), sha256=digest,
                  driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(), optimization="paused", checks={})
    save(out / "report.json", report)
    try:
        ref_mesh, ref = independent_fixture(args.binary, out / "reference-fixture", True)
        report["checks"]["reference_fixture"] = ref
        ref_symmetry, ref_report = symmetry_fixture(args.binary, out / "reference-symmetry", True)
        report["checks"]["reference_symmetry"] = ref_report
        if not args.reference_only:
            gpu_mesh, gpu = independent_fixture(args.binary, out / "gpu-fixture", False)
            assert gpu_mesh == ref_mesh
            report["checks"].update(gpu_fixture=gpu, fixture_gpu_reference_exact=True)
            gpu_symmetry, gpu_report = symmetry_fixture(args.binary, out / "gpu-symmetry", False)
            assert gpu_symmetry == ref_symmetry
            assert (out/"reference-fixture/folded-nonconvex-panel.glb").read_bytes() == (out/"gpu-fixture/folded-nonconvex-panel.glb").read_bytes()
            report["checks"].update(gpu_symmetry=gpu_report,symmetry_gpu_reference_exact=True,fixture_glb_exact=True)
        if args.glove_reference:
            reference_glove = args.glove_reference.resolve()
            ref_mesh, ref = glove(args.binary, out / "reference-glove", True, reference_glove)
            report["checks"]["reference_glove"] = ref
            if not args.reference_only:
                if not args.glove_gpu:
                    parser.error("--glove-gpu is required for full GPU glove continuation")
                gpu_mesh, gpu = glove(args.binary, out / "gpu-glove", False, args.glove_gpu.resolve())
                assert gpu_mesh == ref_mesh
                assert (out/"reference-glove/patterned-glove.glb").read_bytes() == (out/"gpu-glove/patterned-glove.glb").read_bytes()
                report["checks"].update(gpu_glove=gpu, glove_gpu_reference_exact=True,glove_glb_exact=True)
        assert hashlib.sha256(args.binary.read_bytes()).hexdigest() == digest, "frozen binary changed during acceptance"
        for protocol in out.rglob("protocol.json"):
            protocol.with_suffix(".json.gz").write_bytes(gzip.compress(protocol.read_bytes(), mtime=0))
            protocol.unlink()
        report["status"] = "pass"
    except BaseException as error:
        report.update(status="fail", error=str(error))
        raise
    finally:
        save(out / "report.json", report)


if __name__ == "__main__":
    main()
