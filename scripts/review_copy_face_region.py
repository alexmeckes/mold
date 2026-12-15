#!/usr/bin/env python3
"""Derive an attributed two-port service skin without reauthoring its source patch."""

import argparse, copy, json, struct
from pathlib import Path
from review_attribute_quality import ROOT, assert_polymesh_f32_exact, write_json
from review_edge_path_sweep import TrackedClient, refs
from mesh_kernel import Client, KernelError

FOLDER = ROOT / "docs/examples/copy-face-region"


def program():
    return json.loads((FOLDER / "program.json").read_text())


def source_program():
    p = program()
    del p["steps"][-2:]
    return p


def bits(x):
    return struct.unpack(">I", struct.pack(">f", x))[0]


def f32(x):
    return struct.unpack(">f", struct.pack(">f", x))[0]


def point(m, v):
    return tuple(m["vertices"][str(v)])


def exact(a, b):
    if isinstance(a, float):
        assert bits(a) == bits(b), (a, b)
    elif isinstance(a, dict):
        assert a.keys() == b.keys()
        for k in a:
            exact(a[k], b[k])
    elif isinstance(a, list):
        assert len(a) == len(b)
        for x, y in zip(a, b):
            exact(x, y)
    else:
        assert a == b, (a, b)


def protected(before, after):
    for kind in ["vertices", "faces", "edges"]:
        for key, row in before[kind].items():
            exact(row, after[kind][key])
    for channel, rows in before.get("game_attributes", {}).items():
        for key, row in rows.items():
            exact(row, after["game_attributes"][channel][key])


def surfaces(m, ids=None):
    result = []
    for key, face in m["faces"].items():
        if ids is not None and int(key) not in ids:
            continue
        row = []
        for i, v in enumerate(face["vertices"]):
            row.append(
                [
                    list(map(bits, point(m, v))),
                    list(map(bits, face["corner_uvs"][i])),
                    *[
                        list(map(bits, m.get("game_attributes", {}).get(c, {}).get(key, [])[i]))
                        if key in m.get("game_attributes", {}).get(c, {})
                        else None
                        for c in ["uv1", "colors"]
                    ],
                ]
            )
        # All fixture faces are simple triangles/quads, with no hole flattening.
        assert not face.get("hole_starts", [])
        corners = min([row[i:] + row[:i] for i in range(len(row))], key=repr)
        result.append(
            json.dumps(
                dict(
                    corners=corners,
                    material=face["material"],
                    shading=face.get("shading", "flat"),
                    diagonal=face.get("quad_diagonal"),
                ),
                sort_keys=True,
            )
        )
    return sorted(result)


def edges(m):
    return sorted(
        (
            tuple(sorted(tuple(map(bits, point(m, v))) for v in e["vertices"])),
            e["seam"],
            bits(e["crease"]),
        )
        for e in m["edges"].values()
    )


def target(step, role, n):
    return dict(
        source=dict(kind="output", step=step, role=role),
        entity_kind="face",
        min_count=n,
        max_count=n,
    )


def shell_command():
    return dict(
        command="apply_to_target",
        target=target("cover", "copies", 26),
        operation=dict(kind="variable_shell", thickness=0.125, placement="inward", weights=[]),
        output_prefix="skin",
    )


def copy_check(c, before, selected, lift):
    m = c.call(dict(command="get_mesh"))["mesh"]
    s = c.inspect()["mesh"]
    assert [
        s[k]
        for k in [
            "vertices",
            "edges",
            "faces",
            "triangles",
            "components",
            "boundary_edges",
            "euler_characteristic",
        ]
    ] == [72, 164, 89, 126, 2, 24, -3]
    protected(before, m)
    copies = refs(c, "cover.copies", "face", 26)
    assert refs(c, "cover.source", "face", 26) == selected
    assert refs(c, "armor.group_top", "face", 26) == selected
    for role, kind, n in [
        ("untouched", "face", 37),
        ("edges.copies", "edge", 51),
        ("edges.rim", "edge", 24),
        ("vertices.copies", "vertex", 24),
        ("vertices.rim", "vertex", 24),
    ]:
        refs(c, "cover." + role, kind, n)
    old_vertices = sorted({v for f in selected for v in before["faces"][str(f)]["vertices"]})
    expected = {
        tuple(bits(q) for q in [*point(before, v)[:2], f32(point(before, v)[2] + lift)]): v
        for v in old_vertices
    }
    assert len(expected) == 24
    matched = set()
    zero_corners = 0
    for fid in copies:
        key = str(fid)
        face = copy.deepcopy(m["faces"][key])
        face["vertices"] = [expected[tuple(map(bits, point(m, v)))] for v in face["vertices"]]
        parents = [f for f in selected if before["faces"][str(f)]["vertices"] == face["vertices"]]
        assert len(parents) == 1
        parent = str(parents[0])
        assert parent not in matched
        matched.add(parent)
        exact(before["faces"][parent], face)
        for channel in ["uv1", "colors"]:
            exact(before["game_attributes"][channel][parent], m["game_attributes"][channel][key])
        zero_corners += sum(
            bits(color[2]) == 0x80000000 for color in m["game_attributes"]["colors"][key]
        )
    assert len(matched) == 26 and zero_corners == 78
    old_edges = {tuple(e["vertices"]): e for e in before["edges"].values()}
    copied_edges = refs(c, "cover.edges.copies", "edge", 51)
    used = set()
    for fid in selected:
        vs = before["faces"][str(fid)]["vertices"]
        used.update(tuple(sorted((vs[i], vs[(i + 1) % len(vs)]))) for i in range(len(vs)))
    matched_edges = set()
    for eid in copied_edges:
        e = copy.deepcopy(m["edges"][str(eid)])
        e["vertices"] = [expected[tuple(map(bits, point(m, v)))] for v in e["vertices"]]
        pair = tuple(e["vertices"])
        assert tuple(sorted(pair)) in used and pair not in matched_edges
        matched_edges.add(pair)
        exact(old_edges[pair], e)
    assert len(matched_edges) == len(used) == 51
    assert not c.call(dict(command="intersections"))["intersections"]
    return dict(
        copied_faces=26,
        copied_vertices=24,
        copied_edges=51,
        rim_edges=24,
        exact_original_records=True,
        exact_copied_corner_channels=True,
        exact_copied_edge_records=True,
        signed_zero_corners=zero_corners,
    )


def final_check(c, source):
    m = c.call(dict(command="get_mesh"))["mesh"]
    s = c.inspect()["mesh"]
    assert [
        s[k]
        for k in [
            "vertices",
            "edges",
            "faces",
            "triangles",
            "components",
            "boundary_edges",
            "euler_characteristic",
        ]
    ] == [96, 263, 163, 200, 2, 0, -4]
    for role, n in [("front", 26), ("back", 26), ("rim", 48), ("faces", 100)]:
        refs(c, "skin." + role, "face", n)
    stock = refs(c, "armor.faces", "face", 63)
    assert surfaces(m, set(stock)) == surfaces(source)
    for x in [-1, 1]:
        assert (
            c.call(dict(command="ray_cast", origin=[x, 0, 5], direction=[0, 0, -1]))["hit"] is None
        )
    assert not c.call(dict(command="intersections"))["intersections"]
    return m, dict(
        closed_components=2,
        euler=-4,
        physical_triangles=200,
        stock_fields_preserved=True,
        both_bores_open=True,
        shell_thickness="1/8 inward",
    )


def reject(c, q):
    before = c.call(dict(command="get_mesh"))["mesh"]
    rev = c.revision
    try:
        c.call(q)
    except KernelError as e:
        assert c.revision == rev
        assert_polymesh_f32_exact(before, c.call(dict(command="get_mesh"))["mesh"])
        return e.response
    raise AssertionError("invalid copy accepted")


def old_reader(binary, path, command):
    if binary is None:
        return None
    with Client(binary, reference=True) as c:
        try:
            c.call(dict(command=command, expected_revision=0, path=str(path), detail="compact"))
        except KernelError as e:
            assert "copy_face_region" in str(e), e
            return dict(rejected=True, diagnostic=e.response)
    raise AssertionError("old reader accepted copy_face_region")


def baked(binary, reference, manual=False):
    with Client(binary, reference=reference) as c:
        c.apply(
            [
                dict(command="define_program", program=source_program()),
                dict(command="bake_program"),
            ],
            request_id="source",
        )
        before = c.call(dict(command="get_mesh"))["mesh"]
        selected = refs(c, "armor.group_top", "face", 26)
        if manual:
            vs = sorted({v for f in selected for v in before["faces"][str(f)]["vertices"]})
            mapping = {v: i for i, v in enumerate(vs)}
            positions = [[*point(before, v)[:2], f32(point(before, v)[2] + 0.5)] for v in vs]
            faces = [[mapping[v] for v in before["faces"][str(f)]["vertices"]] for f in selected]
            c.apply(
                [
                    dict(
                        command="operation",
                        operation=dict(
                            kind="indexed_surface",
                            parameters=dict(
                                params=dict(
                                    positions=positions,
                                    faces=faces,
                                    coordinate_bound=8,
                                    max_rounding_error=0,
                                    material=13,
                                )
                            ),
                        ),
                        output_prefix="manual",
                    )
                ],
                request_id="manual-copy",
            )
            plane = dict(kind="planar", origin=[0, 0, 0], u=[1, 0, 0], v=[0, 1, 0])
            for channel in [0, 1]:
                c.apply(
                    [
                        dict(
                            command="apply_to_target",
                            target=target("manual", "faces", 26),
                            operation=dict(
                                kind="game",
                                edit=dict(kind="project_uv", projection=plane, channel=channel),
                            ),
                        )
                    ],
                    request_id="uv" + str(channel),
                )
            c.apply(
                [
                    dict(
                        command="apply_to_target",
                        target=target("manual", "faces", 26),
                        operation=dict(
                            kind="game", edit=dict(kind="set_colors", rgba=[0.25, 0.5, -0.0, 1.0])
                        ),
                    )
                ],
                request_id="paint",
            )
            q = shell_command()
            q["target"] = target("manual", "faces", 26)
            c.apply([q], request_id="shell")
            row = dict(explicit_published_coordinate_control=True)
        else:
            c.apply(
                [
                    dict(
                        command="apply_to_target",
                        target=target("armor", "group_top", 26),
                        operation=dict(kind="copy_face_region", offset=[0, 0, 0.5]),
                        output_prefix="cover",
                    )
                ],
                request_id="copy",
            )
            row = copy_check(c, before, selected, 0.5)
            c.apply([shell_command()], request_id="shell")
        final, final_row = final_check(c, before)
        protected(before, final)
        return before, final, dict(copy=row, final=final_row)


def run(binary, out, reference, old, reader_reference):
    out.mkdir()
    source, derived, proof = baked(binary, reference)
    _, manual, manual_row = baked(binary, reference, True)
    assert surfaces(derived) == surfaces(manual) and edges(derived) == edges(manual)
    c = TrackedClient(binary, out, reference)
    meshes = [derived]
    try:
        caps = c.call(dict(command="capabilities"))
        assert (caps["backend"] == "explicit-reference") == reference
        if not reference:
            assert caps.get("adapter") is not None
        for detail in ["compact", "full"]:
            c.describe_operation("copy_face_region", detail=detail)
        c.apply([dict(command="define_program", program=program())], request_id="skin")
        initial, row = final_check(c, source)
        meshes.append(initial)
        edit = [dict(command="set_parameters", values=dict(lift=0.75))]
        with c.prepare(edit, request_id="lift", detail="compact") as pending:
            assert pending.result["preview"] == dict(vertices=96, edges=263, faces=163)
            assert_polymesh_f32_exact(initial, c.call(dict(command="get_mesh"))["mesh"])
            pending.commit()
        assert c.call(
            dict(
                command="apply",
                expected_revision=pending.result["base_revision"],
                request_id="lift",
                commands=edit,
            )
        )["receipt"]["replayed"]
        moved, moved_row = final_check(c, source)
        meshes.append(moved)
        c.call(dict(command="undo", expected_revision=c.revision))
        assert_polymesh_f32_exact(initial, c.call(dict(command="get_mesh"))["mesh"])
        c.call(dict(command="redo", expected_revision=c.revision))
        assert_polymesh_f32_exact(moved, c.call(dict(command="get_mesh"))["mesh"])
        failures = []
        for mode in ["zero", "underflow", "count", "kind", "legacy"]:
            p = program()
            a = p["steps"][-2]["action"]
            if mode == "zero":
                a["operation"]["offset"] = [0, 0, 0]
            elif mode == "underflow":
                a["operation"]["offset"] = [0, 0, 1e-50]
            elif mode == "count":
                a["target"]["max_count"] = 1025
            elif mode == "kind":
                a["target"]["entity_kind"] = "edge"
            else:
                a["operation"]["kind"] = "linear_array"
                a["operation"]["count"] = 2
            failures.append(
                reject(
                    c,
                    dict(
                        command="apply",
                        expected_revision=c.revision,
                        request_id=mode,
                        commands=[dict(command="replace_program", program=p)],
                    ),
                )
            )
        path = out / "cover.native.json"
        c.call(dict(command="save_compact", path=str(path)))
        result = dict(
            backend=caps["backend"],
            adapter=caps.get("adapter"),
            baked=proof,
            manual=manual_row,
            manual_surface_field_and_edge_match=True,
            initial=row,
            moved=moved_row,
            rollback=failures,
            old_reader=old_reader(old, path, "load"),
        )
    finally:
        (out / "stderr.log").write_text(c.stderr_tail())
        c.close()
        c.trace.close()
    with Client(binary, reference=reader_reference) as r:
        rc = r.call(dict(command="capabilities"))
        assert (rc["backend"] == "explicit-reference") == reader_reference
        if not reader_reference:
            assert rc.get("adapter") is not None
        r.call(dict(command="load", expected_revision=0, path=str(path), detail="compact"))
        assert_polymesh_f32_exact(moved, r.call(dict(command="get_mesh"))["mesh"])
        assert r.call(dict(command="apply", expected_revision=1, request_id="lift", commands=edit))[
            "receipt"
        ]["replayed"]
        assert_polymesh_f32_exact(moved, r.call(dict(command="get_mesh"))["mesh"])
        r.apply([dict(command="set_parameters", values=dict(lift=0.5))], request_id="resume")
        resumed, resume_row = final_check(r, source)
        meshes.append(resumed)
        result.update(
            reader_backend=rc["backend"],
            native_reopen_exact=True,
            replayed_after_load=True,
            resumed=resume_row,
        )
    return result, meshes, source


def asset(binary, out, reference, reader_reference, old, source):
    edit = [
        dict(
            command="edit_part",
            part="panel",
            commands=[dict(command="set_parameters", values=dict(lift=0.75))],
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
        c.call(dict(command="asset_apply", expected_revision=1, request_id="lift", commands=edit))
        m = c.call(dict(command="asset_get_mesh", part="panel"))["mesh"]
        path = out / "cover.asset.native.json"
        c.call(dict(command="asset_save_compact", path=str(path)))
    with Client(binary, reference=reader_reference) as r:
        rc = r.call(dict(command="capabilities"))
        assert (rc["backend"] == "explicit-reference") == reader_reference
        if not reader_reference:
            assert rc.get("adapter") is not None
        r.call(dict(command="asset_load", expected_revision=0, path=str(path), detail="compact"))
        assert_polymesh_f32_exact(m, r.call(dict(command="asset_get_mesh", part="panel"))["mesh"])
        assert r.call(
            dict(command="asset_apply", expected_revision=1, request_id="lift", commands=edit)
        )["receipt"]["replayed"]
        assert_polymesh_f32_exact(m, r.call(dict(command="asset_get_mesh", part="panel"))["mesh"])
        r.call(
            dict(
                command="asset_apply",
                expected_revision=2,
                request_id="resume",
                commands=[
                    dict(
                        command="edit_part",
                        part="panel",
                        commands=[dict(command="set_parameters", values=dict(lift=0.5))],
                    )
                ],
            )
        )
        resumed = r.call(dict(command="asset_get_mesh", part="panel"))["mesh"]
        assert len(resumed["faces"]) == 163
        # Source faces are identified independently by their frozen world surface records.
        known = set(surfaces(source))
        assert len([f for f in surfaces(resumed) if f in known]) == 63
    return dict(
        native_reopen_exact=True,
        replayed_after_load=True,
        resumed_source_fields=True,
        reader_backend=rc["backend"],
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
    all_meshes = {}
    for mode, reference in [("reference", True), ("gpu", False)]:
        if a.mode not in ("both", mode):
            continue
        reader_reference = not reference if a.mode == "both" else reference
        row, meshes, source = run(
            a.binary.resolve(), a.out / mode, reference, a.old_reader, reader_reference
        )
        row["asset"], am = asset(
            a.binary.resolve(), a.out / mode, reference, reader_reference, a.old_reader, source
        )
        meshes.append(am)
        report[mode] = row
        all_meshes[mode] = meshes
    if a.mode == "both":
        assert len(all_meshes["reference"]) == len(all_meshes["gpu"]) == 5
        report["cpu_gpu_pairs"] = [
            assert_polymesh_f32_exact(x, y)
            for x, y in zip(all_meshes["reference"], all_meshes["gpu"])
        ]
    write_json(a.out / "report.json", report)


if __name__ == "__main__":
    main()
