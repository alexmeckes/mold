"""Transfer endpoint-frame support to a keyed socket with an off-center bore.

The oracle constructs socket frames from the authored circle and compares named
profile corners, rather than reusing the sweep's transported frames. All output
is written into a fresh directory under artifacts/local.
"""
import argparse
import math
from pathlib import Path
import tempfile

from review_attribute_quality import ROOT, digest, write_json, assert_polymesh_f32_exact
from mesh_kernel import Client
from mesh_program import Parameter, Program, ProgramDocument
from verify_connected_bevels import canonical_mesh
from verify_environment_cottage import segment_hits
from verify_local_parts import snapshot_from_html

RADIUS = 0.75
OUTER = [(-0.10, -0.06), (0.10, -0.06), (0.10, 0.02),
         (0.04, 0.02), (0.04, 0.09), (-0.10, 0.09)]
BORE = [(-0.05, -0.015), (-0.01, -0.015), (-0.01, 0.015), (-0.05, 0.015)]
TOLERANCE = 3e-7


class SocketCornerMismatch(AssertionError):
    """A corner of the represented socket missed its authored mating position."""


def program():
    p = Program()
    p.add("bend", "define_arc", center=[0, 0, 0], normal=[0, 0, 1],
          start_direction=[1, 0, 0], radius=RADIUS,
          sweep_degrees=Parameter("angle", 90, 90, 135), segments_per_quarter=12)
    p.add("key", "define_profile", outer={"kind": "polygon", "points": OUTER},
          holes=[{"name": "service_bore", "shape": {"kind": "polygon", "points": BORE}}])
    p.add("socket", "sweep_path_resources", path="bend", profile="key",
          up=[Parameter("clock_x", 0, 0, 1), 0, 1],
          start_tangent=[0, 1, 0],
          end_tangent=[Parameter("out_x", -1, -1, 0), Parameter("out_y", 0, -1, 0), 0],
          capped=True, material=0)
    return p


def values(angle):
    # The authored cardinal endpoint uses its exact axis, not a trig residual.
    if angle == 90:
        return dict(angle=90, out_x=-1, out_y=0)
    theta = math.radians(angle)
    return dict(angle=angle, out_x=-math.sin(theta), out_y=math.cos(theta))


def frame_point(theta, local):
    # Y is authored up (+Z); X=Y cross analytic tangent points radially inward.
    u, v = local
    return [(RADIUS-u)*math.cos(theta), (RADIUS-u)*math.sin(theta), v]


def assert_named_ring(actual, local, theta, prefix):
    remaining = list(actual)
    errors = {}
    for index, corner in enumerate(local):
        expected = frame_point(theta, corner)
        error, match = min((math.dist(point, expected), slot)
                           for slot, point in enumerate(remaining))
        if error > TOLERANCE:
            raise SocketCornerMismatch(prefix, index, error, expected, remaining)
        errors[f"{prefix}_{index}"] = error
        remaining.pop(match)
    assert not remaining
    return errors


def inspect_socket(client, angle):
    inspected = client.inspect()
    mesh = client.call({"command": "get_mesh"})["mesh"]
    stats = inspected["mesh"]
    assert stats["components"] == 1 and stats["boundary_edges"] == 0
    assert stats["signed_volume"] > 0 and stats["euler_characteristic"] == 0
    reports = []
    for role, theta, normal_sign in [("start_cap", 0.0, -1),
                                      ("end_cap", math.radians(angle), 1)]:
        ref, = inspected["outputs"]["socket."+role]["entities"]
        face = mesh["faces"][str(ref["id"])]
        assert face["hole_names"] == ["service_bore"] and face["hole_starts"] == [len(OUTER)]
        points = [mesh["vertices"][str(vertex)] for vertex in face["vertices"]]
        assert len(points) == len(OUTER)+len(BORE)
        errors = assert_named_ring(points[:len(OUTER)], OUTER, theta, "key")
        errors.update(assert_named_ring(points[len(OUTER):], BORE, theta, "bore"))
        center = frame_point(theta, (0.0, 0.0))
        tangent = (-math.sin(theta), math.cos(theta), 0.0)
        plane_error = max(abs(sum((p[k]-center[k])*tangent[k] for k in range(3))) for p in points)
        assert plane_error <= TOLERANCE
        ring = points[:len(OUTER)]
        area = [sum(a[(k+1)%3]*b[(k+2)%3]-a[(k+2)%3]*b[(k+1)%3]
                    for a, b in zip(ring, ring[1:]+ring[:1])) for k in range(3)]
        alignment = normal_sign*sum(a*b for a, b in zip(area, tangent))/math.sqrt(sum(a*a for a in area))
        assert alignment > 1-1e-10
        reports.append(dict(role=role, maximum_plane_distance=plane_error,
                            outward_normal_dot=alignment, named_corner_errors=errors))
    return mesh, reports


def probe_bore_and_walls(client, angle, viewer):
    client.call({"command": "view", "path": str(viewer)})
    snapshot = snapshot_from_html(viewer.read_text())
    count = round(angle/7.5)
    thetas = [math.radians(i*7.5) for i in range(count+1)]
    bore = [frame_point(theta, (-0.03, 0.0)) for theta in thetas]
    def shifted(point, theta, amount):
        tangent = (-math.sin(theta), math.cos(theta), 0.0)
        return [v+amount*t for v, t in zip(point, tangent)]
    route = [shifted(bore[0], 0.0, -0.02), *bore,
             shifted(bore[-1], thetas[-1], 0.02)]
    assert all(not segment_hits(snapshot, a, b, prefix="") for a, b in zip(route, route[1:]))
    for theta in (0.0, thetas[-1]):
        wall = frame_point(theta, (-0.08, -0.03))
        assert segment_hits(snapshot, shifted(wall, theta, -0.02), shifted(wall, theta, 0.02), prefix="")
    return dict(sampled_bore_segments_clear=len(route)-1, positive_socket_wall_probes=2)


def review(binary, reference, folder):
    with Client(binary, reference=reference) as client:
        doc = ProgramDocument(client)
        built = doc.build(program())
        baseline, reports = inspect_socket(client, 90)
        cases = {"90": dict(caps=reports, probes=probe_bore_and_walls(client, 90, folder/"keyed-90.html"))}
        doc.set_parameters(**values(135))
        edited, reports = inspect_socket(client, 135)
        cases["135"] = dict(caps=reports, probes=probe_bore_and_walls(client, 135, folder/"keyed-135.html"))
        # Positive geometry remains a closed valid tube, but a rolled socket must fail the keyed oracle.
        doc.set_parameters(clock_x=1)
        wrong = client.inspect()["mesh"]
        assert wrong["components"] == 1 and wrong["boundary_edges"] == 0 and wrong["signed_volume"] > 0
        try:
            inspect_socket(client, 135)
        except SocketCornerMismatch:
            wrong_clocking_rejected = True
        else:
            raise AssertionError("the independent keyed-corner oracle accepted wrong clocking")
        doc.set_parameters(clock_x=0)
        restored, restored_report = inspect_socket(client, 135)
        assert canonical_mesh(restored) == canonical_mesh(edited)
        native = folder/"keyed.native.json"
        doc.save(native)
        doc.load(native)
        reopened, reopened_report = inspect_socket(client, 135)
        assert_polymesh_f32_exact(restored, reopened)
        assert reopened_report == restored_report
        doc.set_parameters(**values(90))
        reset, _ = inspect_socket(client, 90)
        assert canonical_mesh(reset) == canonical_mesh(baseline)
        return dict(executor=built["receipt"]["backend"], cases=cases,
                    wrong_clocking_control_rejected=wrong_clocking_rejected,
                    clocking_reset_exact=True, native_roundtrip_exact=True,
                    reedit_baseline_exact=True,
                    scope="Named keyed outer and off-center bore vertices, exact authored cap planes/clocking within stated represented tolerance, sampled bore/wall probes; no analytic wall-surface or global self-intersection proof.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT/"target/release/mesh-cli")
    parser.add_argument("--executor", choices=("reference", "gpu", "both"), default="reference")
    args = parser.parse_args()
    local = ROOT/"artifacts/local"
    local.mkdir(exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix="keyed-sweep-socket-", dir=local))
    print(out, flush=True)
    results = {}
    for name in (("reference", "gpu") if args.executor == "both" else (args.executor,)):
        folder = out/name
        folder.mkdir()
        results[name] = review(args.binary, name == "reference", folder)
    write_json(out/"summary.json", dict(driver="scripts/review_keyed_sweep_socket.py",
               cli_sha256=digest(args.binary), tolerance=TOLERANCE, results=results))
    print(out/"summary.json", flush=True)


if __name__ == "__main__":
    main()
