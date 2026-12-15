#!/usr/bin/env python3
"""Bounded creature-head trial using the public CPU-reference JSONL API.

No build, engine edits, GPU claims, or tolerance changes. Each run needs fresh --out.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
import re
import struct
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))
from mesh_kernel import Client, KernelError

N = 16
RINGS = [(0, .2, .25), (.25, .55, .45), (.65, .85, .6),
         (1.05, 1., .7), (1.4, .9, .65), (1.7, .65, .5),
         (1.9, .3, .3), (2., .1, .1)]
BRIEF = dict(asset="Small rounded creature head", interface="ordinary Scalar program",
             units="arbitrary asset units", head_width=2., head_height=2.,
             head_depth=1.4, muzzle_grab=[0, -.25, -.05], muzzle_strength=.7,
             muzzle_radius=.85, relaxation_strength=.02,
             eyes=dict(centers=[[-.44, -.68, 1.4], [.44, -.68, 1.4]],
                       radii=[.22, .16, .22]),
             requirements=["closed head loft", "visible forward muzzle displacement >= .1",
                           "exactly pinned planar top and bottom rings", "X symmetry <= .0001",
                           "two separate raised eye shells", "native reopen equals final mesh"],
             policy="Freeze controls before requests; retain every rejection; no weakened guards.")


def save(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n")


def target(lo, hi, count):
    return dict(source=dict(kind="query", query=dict(kind="vertex_bounds", min=lo, max=hi)),
                entity_kind="vertex", min_count=count, max_count=count)


def ring(z, rx, ry, center=(0, 0, 0)):
    # Cardinal stations use exact authored zeros; other samples retain Python f64.
    points = []
    for j in range(N):
        c = 0. if j in (4, 12) else math.cos(math.tau*j/N)
        s = 0. if j in (0, 8) else math.sin(math.tau*j/N)
        points.append([rx*c, ry*s])
    return dict(outer=dict(kind="polygon", points=points), holes=[],
                origin=[center[0], center[1], z+center[2]], axis_u=[1, 0, 0], axis_v=[0, 1, 0])


def program(stage):
    selected = target([-2, -2, -.001], [2, 2, 2.001], N*len(RINGS))
    ends = [target([-2, -2, z-.00001], [2, 2, z+.00001], N) for z in (0, 2)]
    symmetry = dict(plane=dict(origin=[0, 0, 0], normal=[1, 0, 0]), tolerance=.0001)
    steps = [dict(name="head", action=dict(kind="loft", sections=[ring(*r) for r in RINGS], material=0))]
    if stage >= 2:
        steps.append(dict(name="muzzle", action=dict(kind="edit", target=selected,
            operation=dict(kind="character_shape",
                seeds=target([-.00001, -.70001, 1.04999], [.00001, -.69999, 1.05001], 1),
                masks=[dict(target=t, weight=0) for t in ends],
                params=dict(kind="sculpt", symmetry=symmetry,
                    strokes=[dict(seed_index=0, radius=.85, strength=.7, falloff="smooth",
                                  brush=dict(kind="grab", offset=[0, -.25, -.05]))])))))
    if stage >= 3:
        steps.append(dict(name="relax", action=dict(kind="edit", target=selected,
            operation=dict(kind="character_shape", masks=[dict(target=t, weight=0) for t in ends],
                           params=dict(kind="volume_relax", iterations=1, strength=.02, symmetry=symmetry)))))
    if stage >= 4:
        for name, center in zip(("eye_left", "eye_right"), BRIEF["eyes"]["centers"]):
            eye_rings = [(-.22, .025, .018), (-.15, .16, .115), (0, .22, .16),
                         (.15, .16, .115), (.22, .025, .018)]
            steps.append(dict(name=name, action=dict(kind="loft", material=1,
                sections=[ring(*r, center=center) for r in eye_rings])))
    return dict(version=1, parameters={}, steps=steps)


def volume(mesh):
    total = 0.
    for face in mesh["faces"].values():
        points = [mesh["vertices"][str(v)] for v in face["vertices"]]
        for i in range(1, len(points)-1):
            a,b,c = points[0], points[i], points[i+1]
            total += (a[0]*(b[1]*c[2]-b[2]*c[1]) + a[1]*(b[2]*c[0]-b[0]*c[2]) + a[2]*(b[0]*c[1]-b[1]*c[0]))/6
    return total


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/mesh-cli")
    parser.add_argument("--discovery-from", type=Path, help="Reuse discovery for the same frozen binary hash")
    args = parser.parse_args()
    out, binary = args.out.resolve(), args.binary.resolve()
    out.mkdir(parents=True, exist_ok=False)
    save(out / "brief.json", BRIEF)
    report = dict(status="running", binary=str(binary), binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                  executor="explicit-reference", accepted=[], rejected=[], checks={}, limitations=[])
    records = []
    client = Client(binary, reference=True, timeout=60)
    def call(request):
        try:
            result = client.call(request)
            records.append(dict(request=request, response=dict(ok=True, result=result)))
            return result
        except KernelError as error:
            records.append(dict(request=request, response=error.response))
            raise
        finally:
            save(out / "protocol.json", records)
    def discovery(filename, request):
        if args.discovery_from:
            previous = json.loads((args.discovery_from / "report.json").read_text())
            assert previous["binary_sha256"] == report["binary_sha256"]
            path = args.discovery_from / filename
            if path.exists():
                save(out / filename, json.loads(path.read_text()))
                return
        save(out / filename, call(request))
    final = None
    try:
        caps = call(dict(command="capabilities"))
        assert caps["backend"] == "explicit-reference"
        report["backend"] = caps["backend"]
        call(dict(command="inspect"))
        for operation in ("loft", "character_shape"):
            discovery(f"schema-{operation}.json", dict(command="describe_operation", operation=operation))
        for command in ("apply", "view", "save", "load", "export_glb"):
            discovery(f"schema-command-{command}.json", dict(command="describe_command", command_name=command))
        snapshots = []
        for stage, label in enumerate(("loft", "muzzle", "volume-relax", "eyes"), 1):
            p = program(stage)
            save(out / f"{stage}-{label}-program.json", p)
            before = call(dict(command="get_mesh"))["mesh"]
            request = dict(command="apply", expected_revision=client.revision, request_id=f"organic-{stage}-{label}",
                commands=[dict(command="define_program" if stage == 1 else "replace_program", program=p)])
            try:
                result = call(request)
            except KernelError as error:
                assert call(dict(command="get_mesh"))["mesh"] == before
                report["rejected"].append(dict(stage=label, error=error.response, unchanged=True))
                report["limitations"].append(f"Stopped construction at rejected {label}; no controls changed.")
                break
            report["accepted"].append(dict(stage=label, revision=client.revision, steps=len(p["steps"])))
            final = call(dict(command="get_mesh"))["mesh"]
            snapshots.append(final)
            save(out / f"{stage}-{label}-mesh.json", final)
        if final is None:
            raise RuntimeError("No accepted mesh")
        source = snapshots[0]
        pts = list(source["vertices"].values())
        report["checks"]["source_bounds"] = [[min(p[k] for p in pts), max(p[k] for p in pts)] for k in range(3)]
        f32 = lambda value: struct.unpack("f", struct.pack("f", value))[0]
        assert report["checks"]["source_bounds"] == [[-1., 1.], [f32(-.7), f32(.7)], [0., 2.]]
        if len(snapshots) >= 2:
            shaped = snapshots[1]
            # Regeneration changes entity IDs. Compare geometric landmarks, not stale IDs.
            forward = min(p[1] for p in source["vertices"].values()) - min(p[1] for p in shaped["vertices"].values())
            pins = lambda mesh: sorted(p for p in mesh["vertices"].values() if p[2] in (0.,2.))
            assert pins(source) == pins(shaped) and len(pins(source)) == 2*N
            assert forward >= .1
            report["checks"]["muzzle"] = dict(forward_silhouette_displacement=forward, pinned_vertices=2*N, exact_pins=True)
        if len(snapshots) >= 3:
            a,b = volume(snapshots[1]), volume(snapshots[2])
            assert abs(a-b)/a <= 2e-6
            pts = list(snapshots[2]["vertices"].values())
            symmetry = max(min(math.dist([-p[0],p[1],p[2]], q) for q in pts) for p in pts)
            assert symmetry <= .0001
            report["checks"]["relax"] = dict(volume_before=a, volume_after=b, relative_error=abs(a-b)/a, symmetry_error=symmetry)
        for command, suffix in (("save", "native.json"), ("view", "html"), ("export_obj", "obj"), ("export_glb", "glb")):
            request = dict(command=command, path=str(out / f"creature-head.{suffix}"))
            if command == "export_glb":
                request["options"] = dict(materials={"0": dict(base_color=[.25,.56,.32,1],metallic=0,roughness=.8,double_sided=False),
                                                    "1": dict(base_color=[.95,.75,.25,1],metallic=0,roughness=.35,double_sided=False)})
            call(request)
        call(dict(command="load", expected_revision=client.revision, path=str(out / "creature-head.native.json")))
        assert call(dict(command="get_mesh"))["mesh"] == final
        report["checks"]["native_reopen_exact"] = True
        report["final"] = dict(vertices=len(final["vertices"]), faces=len(final["faces"]))
        if report["rejected"] and report["rejected"][-1]["stage"] == "eyes":
            # Explicit alternate representation: retain the frozen eye dimensions and
            # final centers, stage a reusable eye away from the body, and instance it.
            assembly_program = program(3)
            eye_rings = [(-.22, .025, .018), (-.15, .16, .115), (0, .22, .16),
                         (.15, .16, .115), (.22, .025, .018)]
            assembly_program["steps"].append(dict(name="eye_source", action=dict(kind="loft", material=1,
                sections=[ring(*r, center=(0,0,-.5)) for r in eye_rings])))
            save(out / "assembly-program.json", assembly_program)
            for command in ("assemble", "export_assembly_glb"):
                discovery(f"schema-command-{command}.json", dict(command="describe_command", command_name=command))
            call(dict(command="apply", expected_revision=client.revision, request_id="organic-staged-eye-source",
                      commands=[dict(command="replace_program", program=assembly_program)]))
            staged = call(dict(command="get_mesh"))["mesh"]
            eye_faces = [f for f in staged["faces"].values() if f["material"] == 1]
            eye_vertices = {v for f in eye_faces for v in f["vertices"]}
            assert len(eye_vertices) == 5*N and len(eye_faces) == 4*N+2
            assembly = dict(parts=[dict(name="head", selection="relax.faces", pivot=[0,0,0]),
                                   dict(name="eye", selection="eye_source.faces", pivot=[0,0,-.5])],
                            instances=[])
            for name,part,center in [("head","head",[0,0,0]), ("eye_left","eye",BRIEF["eyes"]["centers"][0]),
                                     ("eye_right","eye",BRIEF["eyes"]["centers"][1])]:
                assembly["instances"].append(dict(name=name,part=part,
                    placement=dict(kind="frame", frame=dict(translation=center, rotation=[[1,0,0],[0,1,0],[0,0,1]]))))
            save(out / "creature.assembly.json", assembly)
            resolved = call(dict(command="assemble", assembly=assembly))["assembly"]
            save(out / "creature.assembly-resolved.json", resolved)
            call(dict(command="export_assembly_glb", assembly=assembly, options=request["options"], path=str(out / "creature-assembled.glb")))
            call(dict(command="save", path=str(out / "assembly-source.native.json")))
            call(dict(command="view", path=str(out / "assembly-source.html")))
            # Viewer composition uses the API's physical triangle snapshot and resolved
            # rigid frames; it does not generate or modify modeling geometry.
            from verify_environment_cottage import placed_snapshot, write_view
            source = json.loads(re.search(r'id="mesh-data">(.*?)</script>', (out / "assembly-source.html").read_text(), re.S).group(1))
            write_view(out / "creature-assembled.html", placed_snapshot(source, resolved), request["options"]["materials"])
            viewer = out / "creature-assembled.html"
            viewer.write_text(viewer.read_text().replace("Cottage environment", "Creature head"))
            call(dict(command="load", expected_revision=client.revision, path=str(out / "assembly-source.native.json")))
            assert call(dict(command="get_mesh"))["mesh"] == staged
            assert call(dict(command="assemble", assembly=assembly))["assembly"] == resolved
            report["assembly_alternative"] = dict(status="pass", source_vertices=len(staged["vertices"]),
                source_faces=len(staged["faces"]), eye_source_faces=len(eye_faces), instances=3,
                native_reopen_exact=True, unchanged_eye_centers=BRIEF["eyes"]["centers"],
                representation="three rigid assembly instances with intentional overlap; not a single closed union")
        report["limitations"] += ["Planned eye shells overlap the head and are not welded anatomical topology; rejected eye forms are absent from the final mesh.",
                                   "Coarse sampled polygon cage; no analytic or limit-surface quality claim.",
                                   "CPU reference only; no GPU checks or performance measurements."]
        report["status"] = "assembly-pass-single-mesh-partial" if report.get("assembly_alternative") else ("pass" if len(report["accepted"]) == 4 else "partial")
    except Exception as error:
        report.update(status="fail", error=str(error))
        raise
    finally:
        report["binary_unchanged"] = hashlib.sha256(binary.read_bytes()).hexdigest() == report["binary_sha256"]
        save(out / "report.json", report)
        (out / "stderr.log").write_text(client.stderr_tail())
        client.close()
    print(json.dumps(dict(out=str(out), **report), indent=2))


if __name__ == "__main__":
    main()
