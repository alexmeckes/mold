#!/usr/bin/env python3
"""A service-panel pocket with independently authored stock/cutter lightmap charts."""

import argparse, copy, json, struct
from fractions import Fraction as F
from pathlib import Path
from review_attribute_quality import ROOT, assert_polymesh_f32_exact, write_json
from review_edge_path_sweep import TrackedClient
from mesh_kernel import Client, KernelError

FOLDER = ROOT / "docs/examples/attributed-boolean-solid"


def program():
    return json.loads((FOLDER / "program.json").read_text())


def f32(x):
    return struct.unpack(">f", struct.pack(">f", x))[0]


def point(m, v):
    return tuple(F(f32(x)) for x in m["vertices"][str(v)])


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def volume(m):
    total = F(0)
    for face in m["faces"].values():
        ring = face["vertices"]
        bounds = [0, *face.get("hole_starts", []), len(ring)]
        for start, end in zip(bounds, bounds[1:]):
            a = point(m, ring[start])
            total += sum(
                dot(a, cross(point(m, ring[i]), point(m, ring[i + 1])))
                for i in range(start + 1, end - 1)
            )
    return total / 6


def charts(m):
    out = {}
    for k, face in m["faces"].items():
        p = [point(m, v) for v in face["vertices"]]
        uv = [tuple(F(f32(x)) for x in q) for q in m["game_attributes"]["uv1"][k]]
        axes = [a for a in range(3) if all(q[a] == p[0][a] for q in p)]
        assert len(axes) == 1
        axis = axes[0]
        i, j = [q for q in range(3) if q != axis]
        a, b, c = p[:3]
        xi, xj = b[i] - a[i], b[j] - a[j]
        yi, yj = c[i] - a[i], c[j] - a[j]
        det = xi * yj - xj * yi
        assert det
        coefficients = []
        for h in range(2):
            s, t = uv[1][h] - uv[0][h], uv[2][h] - uv[0][h]
            u, v = (s * yj - t * xj) / det, (t * xi - s * yi) / det
            coefficients.append((uv[0][h] - u * a[i] - v * a[j], u, v))

        def evaluate(q, coefficients=coefficients, i=i, j=j):
            return tuple(o + u * q[i] + v * q[j] for o, u, v in coefficients)

        assert all(evaluate(q) == q_uv for q, q_uv in zip(p, uv))
        out[axis, p[0][axis]] = evaluate
    assert len(out) == 6
    return out


def calibrate(binary, reference):
    p = program()
    bodies = [p["steps"][:3], p["steps"][3]["action"]["steps"]]
    out = []
    for steps in bodies:
        with Client(binary, reference=reference) as c:
            c.apply(
                [
                    dict(
                        command="define_program",
                        program=dict(version=1, parameters={}, steps=steps),
                    )
                ],
                request_id="source-chart",
            )
            out.append(charts(c.call(dict(command="get_mesh"))["mesh"]))
    return out


def paint_program(paint):
    p = program()
    if not paint[1]:
        p["steps"][3]["action"]["steps"].pop(1)
    if not paint[0]:
        p["steps"].pop(1)
    return p


def role(c, name):
    rows = c.call(dict(command="resolve", name="pocket." + name))["references"]
    assert rows and all(r["entity"]["kind"] == "face" for r in rows)
    return [r["entity"]["id"] for r in rows]


def audit_fields(m, x, calibrated, paint, roles):
    corners = 0
    for body, faces in enumerate(roles):
        for fid in faces:
            key = str(fid)
            face = m["faces"][key]
            assert face["material"] == (22 if body else 0)
            assert m["game_attributes"]["colors"][key] == [
                ([0.75, 0.25, 0.5, 1] if body else [0.25, 0.5, 0.75, 1]) for _ in face["vertices"]
            ]
            assert (key in m["game_attributes"].get("uv1", {})) == paint[body]
            if not paint[body]:
                continue
            offset = (x, 0, 1) if body else (0, 0, 0)
            p = [tuple(t - F(u) for t, u in zip(point(m, v), offset)) for v in face["vertices"]]
            candidates = [
                f for (axis, d), f in calibrated[body].items() if all(q[axis] == d for q in p)
            ]
            assert len(candidates) == 1
            expected = [candidates[0](q) for q in p]
            actual = [tuple(F(f32(v)) for v in uv) for uv in m["game_attributes"]["uv1"][key]]
            assert expected == actual, (body, fid, expected, actual)
            corners += len(p)
    return corners


def check(c, x, calibrated, paint):
    m = c.call(dict(command="get_mesh"))["mesh"]
    s = c.inspect()["mesh"]
    assert volume(m) == 44
    assert [s[k] for k in ["components", "boundary_edges", "euler_characteristic"]] == [1, 0, 2]
    assert c.call(dict(command="ray_cast", origin=[x, 0, 3], direction=[0, 0, -1]))["hit"][
        "point"
    ] == [x, 0, 0]
    assert c.call(dict(command="ray_cast", origin=[-2.5, 0, 3], direction=[0, 0, -1]))["hit"][
        "point"
    ] == [-2.5, 0, 1]
    roles = [role(c, "source_surfaces"), role(c, "cut_surfaces")]
    assert role(c, "operand.tool_shell") == roles[1]
    assert set(roles[0]).isdisjoint(roles[1]) and set(roles[0] + roles[1]) == set(
        map(int, m["faces"])
    )
    corners = audit_fields(m, x, calibrated, paint, roles)
    assert not c.call(dict(command="intersections"))["intersections"]
    return m, dict(
        volume=44,
        pocket_depth=1,
        source_faces=len(roles[0]),
        cut_faces=len(roles[1]),
        uv1_corners_checked=corners,
        both_bodies_rgba=True,
    )


def reject(c, q, contains=None):
    m = c.call(dict(command="get_mesh"))["mesh"]
    rev = c.revision
    try:
        c.call(q)
    except KernelError as e:
        assert c.revision == rev
        assert_polymesh_f32_exact(m, c.call(dict(command="get_mesh"))["mesh"])
        if contains:
            assert contains in str(e), e
        return e.response
    raise AssertionError("invalid Boolean accepted")


def old_reader(binary, path, command):
    if binary is None:
        return None
    with Client(binary, reference=True) as c:
        try:
            c.call(dict(command=command, expected_revision=0, path=str(path), detail="compact"))
        except KernelError as e:
            assert any(
                tag in str(e) for tag in ["attributed_boolean_solid", "attributed_boolean_body"]
            ), e
            return dict(rejected=True, diagnostic=e.response)
    raise AssertionError("old reader accepted attributed Boolean")


def run(binary, out, reference, old, reader_reference):
    out.mkdir()
    calibrated = calibrate(binary, reference)
    rows = []
    meshes = []
    for paint in [(False, False), (True, False), (False, True), (True, True)]:
        folder = out / ("charts-" + "".join(str(int(x)) for x in paint))
        folder.mkdir()
        c = TrackedClient(binary, folder, reference)
        try:
            caps = c.call(dict(command="capabilities"))
            assert (caps["backend"] == "explicit-reference") == reference
            if not reference:
                assert caps.get("adapter") is not None
            for name in ["attributed_boolean_solid", "attributed_boolean_body"]:
                for detail in ["compact", "full"]:
                    c.describe_operation(name, detail=detail)
            p = paint_program(paint)
            c.apply([dict(command="define_program", program=p)], request_id="pocket")
            m, initial = check(c, 0, calibrated, paint)
            meshes.append(m)
            edit = [dict(command="set_parameters", values=dict(tool_x=1))]
            with c.prepare(edit, request_id="move", detail="compact") as pending:
                assert_polymesh_f32_exact(m, c.call(dict(command="get_mesh"))["mesh"])
                pending.commit()
            assert c.call(
                dict(
                    command="apply",
                    expected_revision=pending.result["base_revision"],
                    request_id="move",
                    commands=edit,
                )
            )["receipt"]["replayed"]
            moved, relocated = check(c, 1, calibrated, paint)
            meshes.append(moved)
            c.call(dict(command="undo", expected_revision=c.revision))
            assert_polymesh_f32_exact(m, c.call(dict(command="get_mesh"))["mesh"])
            c.call(dict(command="redo", expected_revision=c.revision))
            assert_polymesh_f32_exact(moved, c.call(dict(command="get_mesh"))["mesh"])
            bad = copy.deepcopy(p)
            bad["steps"][-1]["action"]["body"] = "missing"
            invalid = reject(
                c,
                dict(
                    command="apply",
                    expected_revision=c.revision,
                    request_id="missing-body",
                    commands=[dict(command="replace_program", program=bad)],
                ),
            )
            legacy = copy.deepcopy(p)
            legacy["steps"][-1]["action"]["kind"] = "boolean_body"
            if any(paint):
                legacy_error = reject(
                    c,
                    dict(
                        command="apply",
                        expected_revision=c.revision,
                        request_id="legacy",
                        commands=[dict(command="replace_program", program=legacy)],
                    ),
                    "constant channel per originating face",
                )
            else:
                legacy_error = None
            path = folder / "pocket.native.json"
            c.call(dict(command="save_compact", path=str(path)))
            row = dict(
                backend=caps["backend"],
                adapter=caps.get("adapter"),
                paint=paint,
                initial=initial,
                relocated=relocated,
                rollback=invalid,
                legacy=legacy_error,
                old_reader=old_reader(old, path, "load"),
            )
        finally:
            (folder / "stderr.log").write_text(c.stderr_tail())
            c.close()
            c.trace.close()
        with Client(binary, reference=reader_reference) as reader:
            reader_caps = reader.call(dict(command="capabilities"))
            assert (reader_caps["backend"] == "explicit-reference") == reader_reference
            if not reader_reference:
                assert reader_caps.get("adapter") is not None
            reader.call(dict(command="load", expected_revision=0, path=str(path), detail="compact"))
            assert_polymesh_f32_exact(moved, reader.call(dict(command="get_mesh"))["mesh"])
            replay = reader.call(
                dict(command="apply", expected_revision=1, request_id="move", commands=edit)
            )
            assert replay["receipt"]["replayed"] is True
            assert_polymesh_f32_exact(moved, reader.call(dict(command="get_mesh"))["mesh"])
            reader.apply(
                [dict(command="set_parameters", values=dict(tool_x=0))], request_id="resume"
            )
            resumed, resume_row = check(reader, 0, calibrated, paint)
            meshes.append(resumed)
            row.update(
                native_reopen_exact=True,
                reader_backend=reader.call(dict(command="capabilities"))["backend"],
                replayed_after_load=True,
                resumed=resume_row,
            )
        rows.append(row)
    return rows, meshes


def asset(binary, out, reference, old, reader_reference):
    edit = [
        dict(
            command="edit_part",
            part="panel",
            commands=[dict(command="set_parameters", values=dict(tool_x=1))],
        )
    ]
    with Client(binary, reference=reference) as c:
        c.call(dict(command="asset_begin", expected_revision=0))
        c.call(
            dict(
                command="asset_apply",
                expected_revision=0,
                request_id="panel",
                commands=[dict(command="define_part", name="panel", program=program())],
            )
        )
        c.call(dict(command="asset_apply", expected_revision=1, request_id="move", commands=edit))
        m = c.call(dict(command="asset_get_mesh", part="panel"))["mesh"]
        assert volume(m) == 44
        path = out / "pocket.asset.native.json"
        c.call(dict(command="asset_save_compact", path=str(path)))
    calibrated = calibrate(binary, reader_reference)
    with Client(binary, reference=reader_reference) as reader:
        reader_caps = reader.call(dict(command="capabilities"))
        assert (reader_caps["backend"] == "explicit-reference") == reader_reference
        if not reader_reference:
            assert reader_caps.get("adapter") is not None
        reader.call(
            dict(command="asset_load", expected_revision=0, path=str(path), detail="compact")
        )
        assert_polymesh_f32_exact(
            m, reader.call(dict(command="asset_get_mesh", part="panel"))["mesh"]
        )
        replay = reader.call(
            dict(command="asset_apply", expected_revision=1, request_id="move", commands=edit)
        )
        assert replay["receipt"]["replayed"] is True
        assert_polymesh_f32_exact(
            m, reader.call(dict(command="asset_get_mesh", part="panel"))["mesh"]
        )
        reader.call(
            dict(
                command="asset_apply",
                expected_revision=2,
                request_id="resume",
                commands=[
                    dict(
                        command="edit_part",
                        part="panel",
                        commands=[dict(command="set_parameters", values=dict(tool_x=0))],
                    )
                ],
            )
        )
        resumed = reader.call(dict(command="asset_get_mesh", part="panel"))["mesh"]
        assert volume(resumed) == 44
        roles = [
            [int(fid) for fid, f in resumed["faces"].items() if f["material"] == material]
            for material in [0, 22]
        ]
        assert list(map(len, roles)) == [17, 5] and set(roles[0] + roles[1]) == set(
            map(int, resumed["faces"])
        )
        corners = audit_fields(resumed, 0, calibrated, [True, True], roles)
        backend = reader.call(dict(command="capabilities"))["backend"]
    return dict(
        volume=44,
        native_reopen_exact=True,
        reader_backend=backend,
        replayed_after_load=True,
        resumed_uv1_corners=corners,
        old_reader=old_reader(old, path, "asset_load"),
    ), resumed


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", type=Path, default=ROOT / "target/release/mesh-cli")
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--mode", choices=["reference", "gpu", "both"], default="both")
    p.add_argument("--old-reader", type=Path)
    a = p.parse_args()
    a.out.mkdir(parents=True)
    report = {}
    meshes = {}
    for mode, reference in [("reference", True), ("gpu", False)]:
        if a.mode not in ("both", mode):
            continue
        reader_reference = not reference if a.mode == "both" else reference
        rows, meshes[mode] = run(
            a.binary.resolve(), a.out / mode, reference, a.old_reader, reader_reference
        )
        asset_row, asset_mesh = asset(
            a.binary.resolve(), a.out / mode, reference, a.old_reader, reader_reference
        )
        meshes[mode].append(asset_mesh)
        report[mode] = dict(poses=rows, asset=asset_row)
    if a.mode == "both":
        assert len(meshes["reference"]) == len(meshes["gpu"]) == 13
        report["cpu_gpu_pairs"] = [
            assert_polymesh_f32_exact(x, y) for x, y in zip(meshes["reference"], meshes["gpu"])
        ]
    write_json(a.out / "report.json", report)


if __name__ == "__main__":
    main()
