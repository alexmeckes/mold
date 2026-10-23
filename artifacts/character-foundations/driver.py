#!/usr/bin/env python3
"""Character foundation acceptance. Uses a frozen release CLI and fresh outputs.

Default runs explicit CPU reference and actual GPU recipe execution separately;
never substitutes reference results after a GPU failure. No retained evidence is
rewritten. Generated IDs are read only from revision-scoped responses; programs
and edits use semantic, count-checked targets or named outputs.
"""
import argparse
import hashlib
import gzip
import importlib.util
import json
import math
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("geometry_check", ROOT / "scripts/check.py")
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)


def save(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n")


def bounds(lo, hi, kind="vertex_bounds"):
    q = dict(kind=kind, min=lo, max=hi)
    if kind in ("face_bounds", "edge_bounds"):
        q["mode"] = "contained"
    return q


def target(query, count, kind="vertex"):
    return dict(source=dict(kind="query", query=query), entity_kind=kind,
                min_count=count, max_count=count)


def edit(name, selected, operation):
    return dict(name=name, action=dict(kind="edit", target=selected, operation=operation))


IDENTITY = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
SYM = dict(plane=dict(origin=[0, 0, 0], normal=[1, 0, 0]), tolerance=0.0001)
ALL = bounds([-20] * 3, [20] * 3)
N = 16
SECTIONS = [(-2, 1.8, .55), (-1.45, 2.15, .7), (-.95, 2.6, .78),
            (-.45, .6, .5), (-.1, .45, .43), (.08, .65, .55),
            (.45, .8, .65), (.9, .91, .75), (1.35, .86, .72),
            (1.8, .73, .66), (2.12, .42, .39), (2.28, .16, .16)]


def ellipse_points(rx, ry):
    def clean(v):
        return 0 if abs(v) < 1e-12 else round(v, 9)
    return [[clean(rx * math.cos(math.tau * j / N)),
             clean(ry * math.sin(math.tau * j / N))] for j in range(N)]


def bust_program(volume=False):
    sections = [dict(outer=dict(kind="polygon", points=ellipse_points(rx, ry)), holes=[],
                     origin=[0, 0, z], axis_u=[1, 0, 0], axis_v=[0, 1, 0])
                for z, rx, ry in SECTIONS]
    head = target(bounds([-2, -2, .079], [2, 2, 3]), 7 * N)
    neck = target(bounds([-2, -2, .079], [2, 2, .081]), N)
    jaw = target(bounds([-2, -2, .449], [2, 2, .451]), N)
    nose = target(bounds([-.00001, -.75001, .89999], [.00001, -.74999, .90001]), 1)
    steps = [dict(name="bust", action=dict(kind="loft", sections=sections, material=0)),
             edit("nose", head, dict(kind="character_shape", seeds=nose, pins=neck,
                  masks=[dict(target=jaw, weight=.2)], params=dict(kind="sculpt",
                  strokes=[dict(seed_index=0, radius=1.15, strength={"parameter":"nose_strength"},
                                falloff="smooth", brush=dict(kind="grab", offset=[0, -.2, .025]))],
                  symmetry=SYM)))]
    if volume:
        # Fixed end-cap rings preserve ordinary polygon planarity and reflection
        # topology while the free component vertices solve the volume constraint.
        masks=[dict(target=target(bounds([-3,-3,z-.001],[3,3,z+.001]),N),weight=0)
               for z in [SECTIONS[0][0],SECTIONS[-1][0]]]
        steps.append(edit("volume", target(ALL, N * len(SECTIONS)),
            dict(kind="character_shape", masks=masks, params=dict(kind="volume_relax", iterations=1,
                 strength=.025, symmetry=SYM))))
    return dict(version=1, parameters=dict(nose_strength=dict(value=.75, min=.25, max=1.0)), steps=steps)


class Session:
    def __init__(self, binary, output, reference):
        output.mkdir()
        self.out = output
        self.client = check.Client(binary, output, reference, response_timeout=180)
        self.rev = 0
        self.serial = 0
        self.evidence = {}
        self.caps = self.call(dict(command="capabilities"))
        if reference:
            assert self.caps["backend"] == "explicit-reference"
        else:
            assert self.caps["backend"] != "explicit-reference" and self.caps.get("adapter")

    def call(self, request, ok=True):
        response = self.client.call(request, ok=ok)
        if ok and isinstance(response, dict):
            self.rev = response.get("current_revision", response.get("revision", self.rev))
        return response

    def apply(self, label, commands, ok=True):
        self.serial += 1
        return self.call(dict(command="apply", request_id=f"character-{self.serial}-{label}",
                             expected_revision=self.rev, commands=commands), ok)

    def select(self, name, query, count):
        self.apply(name, [dict(command="select_query", name=name, query=query)])
        selection = self.call(dict(command="resolve", name=name))
        assert len(selection["references"]) == count, selection
        return name

    def mesh(self):
        return self.call(dict(command="get_mesh"))["mesh"]

    def snapshot(self, label, mesh=None):
        mesh=self.mesh() if mesh is None else mesh
        save(self.out / (label+"-mesh.json"),mesh)
        return mesh

    def surface(self, request, ok=True):
        return self.call(dict(command="character_surface", expected_revision=self.rev, request=request), ok)

    def export(self, label):
        for command, suffix in [("save", "native.json"), ("export_obj", "obj"), ("view", "html"), ("export_glb", "glb")]:
            self.call(dict(command=command, path=str(self.out / f"{label}.{suffix}")))

    def finish(self):
        active_error=sys.exc_info()[0] is not None
        shutdown_error=None
        try:
            self.client.close()
        except Exception as error:
            shutdown_error=error
            self.evidence["shutdown_error"]=str(error)
        protocol=self.out / "protocol.json"
        digest=hashlib.sha256(protocol.read_bytes()).hexdigest()
        with protocol.open("rb") as source, (self.out/"protocol.json.gz").open("wb") as raw:
            with gzip.GzipFile(filename="",mode="wb",fileobj=raw,mtime=0) as compressed:
                while block:=source.read(1024*1024): compressed.write(block)
        protocol.unlink()
        self.evidence["mesh_snapshots"]=len(list(self.out.glob("*-mesh.json")))
        self.evidence["artifact_sha256"]={path.name:hashlib.sha256(path.read_bytes()).hexdigest()
            for pattern in ("*.native.json","*.glb","*-program.json") for path in self.out.glob(pattern)}
        save(self.out / "evidence.json", dict(backend=self.caps["backend"], adapter=self.caps.get("adapter"), protocol_sha256=digest, checks=self.evidence))
        if shutdown_error is not None and not active_error:
            raise shutdown_error


def volume(mesh):
    # Independent signed tetrahedron sum; all loft caps are convex and its side
    # quads use the deterministic 0-2 diagonal. No shared kernel volume query.
    total = 0.0
    for f in mesh["faces"].values():
        ids = f["vertices"]
        xyz = [mesh["vertices"][str(v)] for v in ids]
        for i in range(1, len(xyz) - 1):
            a, b, c = xyz[0], xyz[i], xyz[i + 1]
            cross = [b[1]*c[2]-b[2]*c[1], b[2]*c[0]-b[0]*c[2], b[0]*c[1]-b[1]*c[0]]
            total += sum(a[k]*cross[k] for k in range(3)) / 6
    return total


def verify_symmetry(mesh):
    pts = list(mesh["vertices"].values())
    error = max(min(math.dist([-p[0], p[1], p[2]], q) for q in pts) for p in pts)
    assert error < 0.0001, error
    return error


def exact_volume_expectation():
    # Piecewise loft rings are sampled ellipses; the cross-section radii vary
    # linearly. Their product integrates exactly using Simpson's rule.
    factor = N * math.sin(math.tau / N) / 2
    return sum(factor * (z1-z0) / 6 * (rx0*ry0 + 4*((rx0+rx1)/2)*((ry0+ry1)/2) + rx1*ry1)
               for (z0,rx0,ry0),(z1,rx1,ry1) in zip(SECTIONS,SECTIONS[1:]))


def run_bust(binary, out, reference):
    s = Session(binary, out, reference)
    try:
        base = bust_program()
        loft = dict(base, steps=base["steps"][:1])
        s.apply("loft", [dict(command="define_program", program=loft)])
        raw = s.snapshot("authored")
        actual, expected = volume(raw), exact_volume_expectation()
        # For evenly sampled concentric ellipses, summing both side triangles
        # cancels angular cross terms and equals this closed section integral.
        assert actual > 0 and abs(actual-expected)/expected < 3e-6, (actual, expected)
        s.evidence["authored_bust"] = dict(vertices=len(raw["vertices"]), faces=len(raw["faces"]), volume=actual, section_integral=expected)
        s.apply("sculpt", [dict(command="replace_program", program=base)])
        before = s.snapshot("sculpted")
        assert before != raw
        assert len(before["vertices"]) == N * len(SECTIONS)
        unchanged = lambda m: sorted(tuple(p) for p in m["vertices"].values() if p[2] < .081)
        assert unchanged(before) == unchanged(raw)
        s.evidence["head_sculpt"] = dict(symmetry_error=verify_symmetry(before))
        old_ref = s.call(dict(command="resolve", name="nose.vertices.influenced"))["references"][0]
        s.apply("volume", [dict(command="replace_program", program=bust_program(True))])
        relaxed = s.snapshot("volume-relaxed")
        a, b = volume(before), volume(relaxed)
        assert abs(a-b)/a <= 2e-6, (a,b)
        s.evidence["volume_preserved"] = dict(before=a, after=b, relative_error=abs(a-b)/a,symmetry_error=verify_symmetry(relaxed))
        s.call(dict(command="check_ref", reference=old_ref), ok=False)
        s.apply("parameter", [dict(command="set_parameters", values=dict(nose_strength=.65))])
        stable = s.snapshot("regenerated")
        s.apply("bad_parameter", [dict(command="set_parameters", values=dict(nose_strength=2))], ok=False)
        assert s.mesh() == stable
        s.export("stylized-bust")
        s.call(dict(command="load", expected_revision=s.rev, path=str(out / "stylized-bust.native.json")))
        assert s.mesh() == stable
        s.evidence["native_replay"] = True
        s.apply("bake", [dict(command="bake_program")])
        cage = s.mesh()
        evaluation = s.surface(dict(kind="subdivision", levels=1))["result"]["evaluation"]
        assert s.mesh() == cage and evaluation["cage"] == cage
        save(out / "subdivision-preview.json", evaluation)
        hierarchy = s.surface(dict(kind="new_multires", levels=2))["result"]["hierarchy"]
        level1 = evaluation["mesh"]
        seed = min(level1["vertices"], key=lambda v:math.dist(level1["vertices"][v], [0,-.85,.95]))
        hierarchy = s.surface(dict(kind="set_detail", hierarchy=hierarchy, level=1, vertex=int(seed), displacement=[0,-.015,0]))["result"]["hierarchy"]
        hierarchy = s.surface(dict(kind="sculpt_multires", hierarchy=hierarchy, level=1,
            vertices=[int(v) for v in level1["vertices"]], seeds=[int(seed)], pins=[], masks=[],
            params=dict(kind="sculpt",strokes=[dict(seed_index=0,radius=.45,strength=.1,
                falloff="constant",brush=dict(kind="grab",offset=[0,-.03,0]))],symmetry=None)))["result"]["hierarchy"]
        detailed = s.surface(dict(kind="evaluate_multires", hierarchy=hierarchy))["result"]["evaluation"]
        assert detailed["cage"] == cage and s.mesh() == cage
        s.surface(dict(kind="save_multires", hierarchy=hierarchy, path=str(out / "bust-multires.json")))
        loaded = s.surface(dict(kind="load_multires", path=str(out / "bust-multires.json")))["result"]["hierarchy"]
        assert loaded == hierarchy
        save(out / "multires-preview.json", detailed)
        s.evidence["multires_cage_unchanged"] = True
        return cage
    finally:
        s.finish()


def face_reference(mesh, zmin=.05):
    selected = [int(fid) for fid,f in mesh["faces"].items()
                if all(mesh["vertices"][str(v)][2] >= zmin for v in f["vertices"])]
    assert selected
    return dict(mesh=mesh, faces=selected, max_distance=.6)


def retopo_program(reference):
    steps = []
    for name,x,z,rx,rz,material in [("eye_left",-.34,1.13,.27,.15,1),
                                   ("eye_right",.34,1.13,.27,.15,2),
                                   ("mouth",0,.51,.34,.13,3)]:
        steps.append(dict(name=name, action=dict(kind="game_surface", surface=dict(kind="ring", outer_radius=1,inner_radius=.62,segments=N), origin=[0,0,0],material=material)))
        selected=dict(source=dict(kind="face_vertices",query=dict(kind="material",material=material)),entity_kind="vertex",min_count=2*N,max_count=2*N)
        steps.append(edit(name+"_orient",selected,dict(kind="transform",matrix=[[1,0,0],[0,0,-1],[0,1,0]],offset=[0,0,0])))
        steps.append(edit(name+"_place",selected,dict(kind="character_shape",seeds=selected,
            params=dict(kind="masked_transform",center=[0,0,0],matrix=[[rx,0,0],[0,1,0],[0,0,rz]],
                offset=[x,-.75,z],radius=3,falloff="constant",symmetry=None))))
        steps.append(edit(name+"_project",selected,dict(kind="retopo_relax",reference=reference,factor=.001,iterations=1)))
    return dict(version=1,parameters={},steps=steps)


def run_retopo(binary,out,reference_mode,cage):
    s=Session(binary,out,reference_mode)
    try:
        reference=face_reference(cage)
        program=retopo_program(reference)
        save(out/"eye-mouth-program.json",program)
        s.apply("retopo_rings",[dict(command="define_program",program=program)])
        mesh=s.snapshot("retopology")
        assert len(mesh["faces"])==3*N
        assert all(len(f["vertices"])==4 for f in mesh["faces"].values())
        loops=s.call(dict(command="query",query=dict(kind="boundary_loops")))["selection"]["boundary_loops"]
        assert len(loops)==6 and all(len(loop)==N for loop in loops)
        report=s.surface(dict(kind="inspect_projection",reference=reference,points=list(mesh["vertices"].values())))["result"]["projection"]
        assert all(h["face"] in reference["faces"] for h in report["samples"])
        assert max(math.dist(p,h["point"]) for p,h in zip(mesh["vertices"].values(),report["samples"]))<3e-6
        s.evidence["retopo_loops"]=dict(rings=3,quads=3*N,boundary_loops=6,selected_reference_faces=len(reference["faces"]))
        s.export("eye-mouth-rings")
        s.apply("bake",[dict(command="bake_program")])
        stable=s.mesh()
        bad=dict(reference,faces=[])
        s.apply("bad_surface",[dict(command="operation",operation=dict(kind="retopo_draw_quad",parameters=dict(points=[[0,-.7,1.6],[.1,-.7,1.6],[.1,-.7,1.7],[0,-.7,1.7]],reference=bad,material=4)))],ok=False)
        assert s.mesh()==stable
    finally:
        s.finish()


def run_draw(binary,out,reference_mode,cage):
    s=Session(binary,out,reference_mode)
    try:
        reference=face_reference(cage)
        s.apply("forehead_quad",[dict(command="operation",operation=dict(kind="retopo_draw_quad",parameters=dict(
            points=[[-.18,-.72,1.55],[.18,-.72,1.55],[.18,-.72,1.7],[-.18,-.72,1.7]],reference=reference,material=4)),output_prefix="draw")])
        drawn=s.snapshot("drawn")
        # Pick the frontier by represented geometry, then create a semantic
        # count-checked edge selection instead of saving its generated ID.
        frontier=max(drawn["edges"].values(),key=lambda e:sum(drawn["vertices"][str(v)][2] for v in e["vertices"]))
        old=[drawn["vertices"][str(v)] for v in frontier["vertices"]]
        lo=[min(p[k] for p in old)-1e-6 for k in range(3)]
        hi=[max(p[k] for p in old)+1e-6 for k in range(3)]
        s.select("forehead_frontier",bounds(lo,hi,"edge_bounds"),1)
        owner=next(iter(drawn["faces"].values()))["vertices"]
        a,b=next((a,b) for a,b in zip(owner,owner[1:]+owner[:1]) if set([a,b])==set(frontier["vertices"]))
        points=[[drawn["vertices"][str(v)][0],drawn["vertices"][str(v)][1]-.02,drawn["vertices"][str(v)][2]+.14] for v in [a,b]]
        s.apply("forehead_extend",[dict(command="apply_to_selection",name="$forehead_frontier",operation=dict(kind="retopo_extrude_quad",points=points,reference=reference),output_prefix="extended")])
        mesh=s.snapshot("extruded")
        assert len(mesh["faces"])==2 and len(mesh["vertices"])==6
        assert len(s.call(dict(command="resolve",name="extended.edges.frontier"))["references"])==1
        s.evidence["surface_draw_extend"]=dict(quads=2,vertices=6)
        s.export("forehead-strip")
    finally:
        s.finish()


def run_density(binary,out,reference_mode):
    s=Session(binary,out,reference_mode)
    try:
        s.apply("plane",[dict(command="operation",operation=dict(kind="primitive",parameters=dict(kind="plane",size=[2,2])))])
        s.select("density",dict(kind="material",material=0),1)
        s.apply("density",[dict(command="apply_to_selection",name="$density",operation=dict(kind="subdivide_faces",segments=3),output_prefix="density")])
        mesh=s.snapshot("density")
        assert len(mesh["faces"])==9 and len(mesh["vertices"])==16
        assert all(len(f["vertices"])==4 for f in mesh["faces"].values())
        xyz=list(mesh["vertices"].values())
        assert all(p[2]==0 for p in xyz)
        assert min(p[0] for p in xyz)==-1 and max(p[0] for p in xyz)==1
        s.evidence["local_density"]=dict(quads=9,vertices=16,planar_area=4)
        s.export("density-grid")
    finally:
        s.finish()


def run_flow(binary,out,reference_mode):
    # Upper-arm tangent cage: an authored curved six-corner disk, with two quad
    # alternatives that move the trivalent endpoints. The fixture keeps exact
    # source samples; a rotate operation does not claim surface preservation.
    path=out.parent/(out.name+"-arm.obj")
    pts=[[-1,0,.1],[-.5,-.8660254,.025],[.5,-.8660254,.025],[1,0,.1],[.5,.8660254,.025],[-.5,.8660254,.025]]
    path.write_text("".join("v %s %s %s\n"%tuple(p) for p in pts)+"f 1 2 3 4\nf 4 5 6 1\n")
    s=Session(binary,out,reference_mode)
    try:
        s.call(dict(command="import_obj",expected_revision=s.rev,path=str(path)))
        query=bounds([-1.001,-.00001,.09999],[1.001,.00001,.10001],"edge_bounds")
        s.select("arm_flow",query,1)
        result=s.apply("rotate",[dict(command="apply_to_selection",name="$arm_flow",operation=dict(kind="quad_rotate_edge",rotation=1),output_prefix="flow")])
        mesh=s.snapshot("rotated")
        assert len(mesh["vertices"])==6 and len(mesh["faces"])==2
        edge=s.call(dict(command="resolve",name="flow.edges.rotated"))["references"]
        assert len(edge)==1
        s.export("upper-arm-flow")
        # Density on planar reference keeps exact independently known area;
        # the curved rotation output instead uses derived Catmull-Clark.
        evaluation=s.surface(dict(kind="subdivision",levels=2))["result"]["evaluation"]
        assert evaluation["cage"]==mesh and len(evaluation["mesh"]["faces"])==32
        save(out/"arm-subdivision-preview.json",evaluation)
        s.evidence["flow_rewrite"]=dict(vertices=6,quads=2,derived_quads=32,changed_edge=edge)
        # The immutable request is replayed verbatim, including the old revision.
        request=next(r["request"] for r in s.client.records if r["request"].get("request_id","").endswith("-rotate"))
        replay=s.call(request)
        assert replay["receipt"]["replayed"] and s.mesh()==mesh
        s.evidence["request_replay"]=True
    finally:
        s.finish()


def mesh_signature(mesh):
    positions=mesh["vertices"]
    attributes=mesh.get("game_attributes",{})
    faces=[]
    for fid,face in mesh["faces"].items():
        corners=list(zip([positions[str(v)] for v in face["vertices"]],face["corner_uvs"]))
        # Rotationally canonical face record retains winding and corner samples.
        turns=[corners[i:]+corners[:i] for i in range(len(corners))]
        faces.append(dict(corners=min(turns,key=lambda x:json.dumps(x)),material=face["material"],
            shading=face.get("shading","flat"),diagonal=face.get("quad_diagonal"),
            uv1=attributes.get("uv1",{}).get(fid),colors=attributes.get("colors",{}).get(fid)))
    edges=[dict(points=sorted([positions[str(v)] for v in edge["vertices"]]),seam=edge["seam"],crease=edge["crease"]) for edge in mesh["edges"].values()]
    return dict(vertices=sorted(positions.values()),faces=sorted(faces,key=lambda x:json.dumps(x,sort_keys=True)),edges=sorted(edges,key=lambda x:json.dumps(x,sort_keys=True)))


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary",type=Path,required=True)
    parser.add_argument("--out",type=Path,required=True)
    parser.add_argument("--reference-only",action="store_true")
    args=parser.parse_args()
    binary=args.binary.resolve()
    output=args.out.resolve()
    if output.exists():
        parser.error("--out must be a fresh directory; retained evidence is never overwritten")
    output.mkdir(parents=True)
    digest=hashlib.sha256(binary.read_bytes()).hexdigest()
    report=dict(status="running",binary=str(binary),sha256=digest,
        driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        program_sha256=hashlib.sha256(json.dumps(bust_program(True),sort_keys=True).encode()).hexdigest(),executors=[])
    save(output/"report.json",report)
    try:
        reference_signature=None
        for reference_mode in ([True] if args.reference_only else [True,False]):
            label="reference" if reference_mode else "gpu"
            root=output/label
            root.mkdir()
            cage=run_bust(binary,root/"bust",reference_mode)
            signature=mesh_signature(cage)
            if reference_mode:
                reference_signature=signature
            else:
                assert signature==reference_signature,"GPU/reference bust geometry or corner fields differ"
                report["gpu_reference_bust_equal"]=True
            run_retopo(binary,root/"retopo",reference_mode,cage)
            run_draw(binary,root/"draw",reference_mode,cage)
            run_density(binary,root/"density",reference_mode)
            run_flow(binary,root/"flow",reference_mode)
            report["executors"].append(label)
        if not args.reference_only:
            snapshots=sorted((output/"reference").rglob("*-mesh.json"))
            assert snapshots
            for path in snapshots:
                other=output/"gpu"/path.relative_to(output/"reference")
                assert json.loads(path.read_text())==json.loads(other.read_text()),str(path)+" differs across executors"
            previews=[]
            for name in ("subdivision-preview.json","multires-preview.json","arm-subdivision-preview.json"):
                for path in (output/"reference").rglob(name):
                    assert json.loads(path.read_text())==json.loads((output/"gpu"/path.relative_to(output/"reference")).read_text()),str(path)+" derived preview differs"
                    previews.append(path)
            report["equal_derived_previews"]=len(previews)
            glbs=sorted((output/"reference").rglob("*.glb"))
            for path in glbs:
                assert path.read_bytes()==(output/"gpu"/path.relative_to(output/"reference")).read_bytes(),str(path)+" GLB differs"
            actual=json.loads((output/"gpu/bust/evidence.json").read_text())
            assert actual["backend"]!="explicit-reference" and actual["adapter"],actual
            report.update(actual_gpu=True,adapter=actual["adapter"],equal_mesh_snapshots=len(snapshots),byte_identical_glbs=len(glbs))
        else:
            report["actual_gpu"]=False
        assert hashlib.sha256(binary.read_bytes()).hexdigest()==digest,"binary changed during acceptance"
        report["status"]="pass"
    except Exception as error:
        report.update(status="fail",error=str(error))
        raise
    finally:
        save(output/"report.json",report)

if __name__=="__main__":
    main()
