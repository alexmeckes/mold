"""Review editable game guideway sections against an independent arc-length power series."""
import argparse
from collections import defaultdict
from decimal import Decimal, localcontext
import math
from pathlib import Path
import tempfile

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from mesh_kernel import Client
from mesh_program import Parameter, Program, ProgramDocument

SEGMENTS = 48
WIDTH, HEIGHT = 0.14, 0.10
START = [-1, 0, 0]
POSES = [(2.0, 0.0, 1/3), (2.3, 0.0, 1/3.5), (2.0, -0.35, 0.28)]


def fixture(analytic_frames=False):
    p = Program()
    p.add("route", "define_clothoid", start=START, normal=[0, 0, 1], start_direction=[1, 0, 0],
          length=Parameter("length", 2, 1.5, 3),
          start_curvature=Parameter("entry", 0, -0.5, 0.5),
          end_curvature=Parameter("exit", 1/3, -0.5, 0.5), segments=SEGMENTS)
    p.add("section", "define_profile", outer={"kind": "rectangle", "center": [0, 0],
          "size": [WIDTH, HEIGHT]}, holes=[])
    p.add("rail", "sweep_path_resources", path="route", profile="section",
          up=[0, 0, 1], capped=True, material=1,
          **({"station_frames": "analytic_clothoid"} if analytic_frames else {}))
    return p


def stations(length, k0, k1):
    """Independently integrate exp(i*(a*t+b*t²)) by its differential equation."""
    with localcontext() as ctx:
        ctx.prec = 65
        length, k0, k1 = map(Decimal.from_float, (length, k0, k1))
        a, b = length*k0, length*(k1-k0)/2
        # On |t|=4 the magnitude is < exp(32). The Cauchy coefficient
        # bound gives a tail below 2e-34 for |t|<=1 after degree 80.
        assert abs(a) + abs(b) < 2
        coeff = [(Decimal(1), Decimal(0))]
        for n in range(1, 81):
            r, i = coeff[-1]
            pr, pi = coeff[-2] if n > 1 else (0, 0)
            coeff.append(((-a*i-2*b*pi)/n, (a*r+2*b*pr)/n))
        result = []
        for j in range(SEGMENTS+1):
            t = Decimal(j)/SEGMENTS
            pos = []
            for axis in (0, 1):
                acc = Decimal(0)
                for n in reversed(range(len(coeff))):
                    acc = coeff[n][axis]/(n+1) + t*acc
                pos.append(float(START[axis] + length*t*acc))
            result.append([*pos, 0.0])
        return result


def section_errors(state, mesh, ideal, pose):
    def faces(role):
        return [mesh["faces"][str(e["id"])] for e in state["outputs"]["rail."+role]["entities"]]

    start, = faces("start_cap")
    end, = faces("end_cap")
    walls = faces("outer_walls")
    assert len(walls) == SEGMENTS*8
    adjacent = defaultdict(set)
    for face in walls:
        vs = face["vertices"]
        assert face["material"] == 1 and len(face["corner_uvs"]) == len(vs)
        for a, b in zip(vs, vs[1:]+vs[:1]):
            adjacent[a].add(b)
            adjacent[b].add(a)
    ring, seen = set(start["vertices"]), set()
    errors = dict(center_m=0., width_m=0., height_m=0., corner_m=0., analytic_section_angle_rad=0.)
    headings = []
    length, k0, k1 = pose
    for i, center in enumerate(ideal):
        assert len(ring) == 4 and not ring & seen
        points = [mesh["vertices"][str(v)] for v in ring]
        centroid = [sum(x)/4 for x in zip(*points)]
        errors["center_m"] = max(errors["center_m"], math.dist(center, centroid))
        t = i/SEGMENTS
        angle = length*(k0*t + (k1-k0)*t*t/2)
        left = [-math.sin(angle), math.cos(angle), 0.]
        by_height = sorted(points, key=lambda p: p[2])
        ring_headings = []
        for edge in (by_height[:2], by_height[2:]):
            a, b = sorted(edge, key=lambda p: sum(x*y for x, y in zip(p, left)))
            lateral = [y-x for x, y in zip(a, b)]
            ring_headings.append(math.atan2(-lateral[0], lateral[1]))
            errors["width_m"] = max(errors["width_m"], abs(math.hypot(*lateral)-WIDTH))
        headings.append(ring_headings)
        plane_error = max(abs(math.remainder(h-angle, math.tau)) for h in ring_headings)
        height = by_height[-1][2] - by_height[0][2]
        errors["height_m"] = max(errors["height_m"], abs(height-HEIGHT))
        # Match all four ideal corners bijectively on this topology-derived ring.
        remaining = points.copy()
        for width in (-WIDTH/2, WIDTH/2):
            for z in (-HEIGHT/2, HEIGHT/2):
                expected = [center[0]+width*left[0], center[1]+width*left[1], center[2]+z]
                closest = min(remaining, key=lambda p: math.dist(p, expected))
                errors["corner_m"] = max(errors["corner_m"], math.dist(closest, expected))
                remaining.remove(closest)
        errors["analytic_section_angle_rad"] = max(plane_error, errors["analytic_section_angle_rad"])
        if i == 0:
            errors["inlet_angle_rad"] = plane_error
        if i == SEGMENTS:
            assert ring == set(end["vertices"])
            errors["outlet_angle_rad"] = plane_error
        seen.update(ring)
        ring = {v for u in ring for v in adjacent[u] if v not in seen}
    ds = length/SEGMENTS
    errors["curvature_error_per_m"] = 0.
    for h in zip(*headings):
        rates = [(-3*h[0]+4*h[1]-h[2])/(2*ds)]
        rates.extend((hi-lo)/(2*ds) for lo, hi in zip(h, h[2:]))
        rates.append((3*h[-1]-4*h[-2]+h[-3])/(2*ds))
        worst = max(abs(rate-(k0+(k1-k0)*i/SEGMENTS)) for i, rate in enumerate(rates))
        errors["curvature_error_per_m"] = max(errors["curvature_error_per_m"], worst)
    assert not ring and len(seen) == len(mesh["vertices"])
    assert max(errors[k] for k in ("center_m", "width_m", "height_m")) <= 2e-6
    assert state["mesh"]["components"] == 1 and state["mesh"]["boundary_edges"] == 0
    assert state["mesh"]["signed_volume"] > 0
    return errors


def main():
    arg = argparse.ArgumentParser(description=__doc__)
    arg.add_argument("--binary", type=Path, default=ROOT/"target/release/mesh-cli")
    arg.add_argument("--analytic-frames", action="store_true",
                     help="Use analytic clothoid station frames and require the rail fidelity gates.")
    args = arg.parse_args()
    binary = args.binary.resolve()
    parent = ROOT / "artifacts/local"
    parent.mkdir(parents=True, exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix="clothoid-guideway-", dir=parent))
    print(out, flush=True)
    report = {
        "cli_sha256": digest(binary),
        "frames": "analytic_clothoid" if args.analytic_frames else "default",
        "source_position_limit_m": 2e-12,
        "mesh_dimension_limit_m": 2e-6,
        "corner_limit_m": 2e-6,
        "section_heading_limit_rad": 5e-6,
        "section_curvature_limit_per_m": 3e-5,
        "executors": {},
    }
    meshes = []
    for reference in (True, False):
        with Client(binary, reference=reference) as client:
            doc = ProgramDocument(client)
            backend = doc.build(fixture(args.analytic_frames), detail="compact")["receipt"]["backend"]
            assert reference or "wgpu" in backend
            results = []
            for idx,pose in enumerate(POSES):
                if idx:
                    doc.set_parameters(length=pose[0],entry=pose[1],exit=pose[2])
                ideal = stations(*pose)
                state = client.inspect()
                sampled = doc.inspect_path("route",document_id=state["document_id"],revision=state["revision"])["report"]
                assert len(sampled["points"]) == len(ideal)
                err = max(map(math.dist,ideal,sampled["points"]))
                assert err < 2e-12
                mesh = client.call({"command":"get_mesh"})["mesh"]
                dims = section_errors(state, mesh, ideal, pose)
                dims["physical_gate_passed"] = (
                    dims["corner_m"] <= report["corner_limit_m"]
                    and dims["analytic_section_angle_rad"] <= report["section_heading_limit_rad"]
                    and dims["curvature_error_per_m"] <= report["section_curvature_limit_per_m"]
                )
                if reference:
                    meshes.append(mesh)
                else:
                    assert_polymesh_f32_exact(meshes[idx],mesh)
                results.append(dict(length=pose[0],start_curvature=pose[1],end_curvature=pose[2],
                                    path_station_error_m=err,polyline_length_m=sampled["length"],**dims))
            with tempfile.TemporaryDirectory(dir=out) as tmp:
                native = Path(tmp)/"track.native.json"
                client.save_current(native)
                doc.load(native,detail="compact")
                assert_polymesh_f32_exact(mesh,client.call({"command":"get_mesh"})["mesh"])
            report["executors"][backend] = dict(poses=results,native_reopen=True)
            if not reference:
                client.call({"command":"view","path":str(out/"track.html"),"compact_normals":True})
    passed = all(pose["physical_gate_passed"] for run in report["executors"].values()
                 for pose in run["poses"])
    report["all_physical_gates_passed"] = passed
    write_json(out / "summary.json", report)
    if args.analytic_frames and not passed:
        raise AssertionError(f"One or more guideway sections exceeded the physical limits. See {out}")


if __name__ == "__main__":
    main()
