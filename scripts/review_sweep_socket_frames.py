"""Measure annular elbow cap planes against the authored circular centerline."""
import argparse
import math
from pathlib import Path
import tempfile

from review_coolant_elbow import (
    BINARY, ROOT, Client, ProgramDocument, check_bore, elbow_program, inspect_elbow,
    assert_polymesh_f32_exact, digest, write_json,
)
from mesh_program import output_target


def socket_program():
    program = elbow_program().program()
    tube = next(step["action"] for step in program["steps"] if step["name"] == "tube")
    tube["start_tangent"] = [0, 1, 0]
    tube["end_tangent"] = [{"parameter": "out_x"}, {"parameter": "out_y"}, 0]
    for name, initial in (("out_x", -1), ("out_y", 0)):
        program["parameters"][name] = {"value": initial, "min": -1, "max": 1}
    return program


def cap_measurements(client, mesh, angle, points):
    outputs = client.inspect()["outputs"]
    reports = []
    for role, theta, center, sign in (("start_cap", 0, points[0], -1),
                                       ("end_cap", math.radians(angle), points[-1], 1)):
        ref, = outputs["tube." + role]["entities"]
        face = mesh["faces"][str(ref["id"])]
        assert face["hole_names"] == ["bore"] and face["hole_starts"] == [16]
        offsets = [tuple(q-c for q, c in zip(mesh["vertices"][str(v)], center))
                   for v in face["vertices"]]
        tangent = (-math.sin(theta), math.cos(theta), 0)
        error = max(abs(sum(a*b for a, b in zip(p, tangent))) for p in offsets)
        outer = offsets[:16]
        area = [sum(a[(k+1)%3]*b[(k+2)%3] - a[(k+2)%3]*b[(k+1)%3]
                    for a, b in zip(outer, outer[1:]+outer[:1])) for k in range(3)]
        length = math.sqrt(sum(v*v for v in area))
        outward_dot = sign * sum(a*b for a, b in zip(area, tangent)) / length
        reports.append(dict(role=role, measured_corners=len(offsets),
                            max_plane_distance=error, outward_normal_dot=outward_dot))
    return reports


def review(binary, reference, controlled, folder):
    results, meshes = [], []
    with Client(binary, reference=reference) as c:
        doc = ProgramDocument(c)
        initial = doc.build(socket_program() if controlled else elbow_program())
        for angle in (90, 135):
            if angle == 135:
                values = {"angle": angle}
                if controlled:
                    values.update(out_x=-math.sqrt(0.5), out_y=-math.sqrt(0.5))
                commands = [{"command": "set_parameters", "values": values}]
                goal = {"kind": "preserve_face_boundary",
                        "target": output_target("tube", "start_cap", "face", count=1)}
                with c.prepare(commands, goals=[goal], detail="compact") as edit:
                    assert edit.result["goals"]["passed"]
                    edit.commit()
            mesh, points, sections, geometry = inspect_elbow(c, angle)
            planes = cap_measurements(c, mesh, angle, points)
            viewer = folder / "elbow.html"
            c.call({"command": "view", "path": str(viewer)})
            check_bore(viewer, points)
            for cap in planes:
                if controlled:
                    assert cap["max_plane_distance"] < 2e-7 and cap["outward_normal_dot"] > 1-1e-12, cap
                else:
                    assert 0.0065 < cap["max_plane_distance"] < 0.0066, cap
            results.append(dict(angle=angle, planes=planes, geometry=geometry, clear_bore=True))
            meshes.append(mesh)
        file = folder / "editable.native.json"
        c.save_current(file)
        doc.load(file, detail="compact")
        reopened, _, _, _ = inspect_elbow(c, 135)
        assert_polymesh_f32_exact(meshes[-1], reopened)
    return meshes, dict(executor=initial["receipt"]["backend"], cases=results, native_reopen_exact=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline-cli", type=Path, help="previous executable with the semantic boundary guard")
    args = parser.parse_args()
    folder = Path(tempfile.mkdtemp(prefix="elbow-socket-frames-", dir=ROOT/"artifacts/local"))
    print(folder, flush=True)
    reports = {}
    with tempfile.TemporaryDirectory(dir=folder) as work:
        scratch = Path(work)
        old = None
        if args.baseline_cli:
            old, _ = review(args.baseline_cli, True, False, scratch)
        for mode, controlled in (("default", False), ("socket", True)):
            cpu, reports[mode + "_reference"] = review(BINARY, True, controlled, scratch)
            gpu, reports[mode + "_wgpu"] = review(BINARY, False, controlled, scratch)
            for i in range(len(cpu)):
                assert_polymesh_f32_exact(cpu[i], gpu[i])
                if old is not None and not controlled:
                    assert_polymesh_f32_exact(old[i], cpu[i])
    write_json(folder/"summary.json", {"driver":"scripts/review_sweep_socket_frames.py",
               "cli_sha256":digest(BINARY), "baseline_sha256":digest(args.baseline_cli) if args.baseline_cli else None,
               "default_matches_baseline":old is not None, "exact_cross_executor_meshes":True, "reports":reports})


if __name__ == "__main__":
    main()
