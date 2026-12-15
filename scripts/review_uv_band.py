"""Prepare, verify and reopen a three-row cuff, then try a curved shoulder."""
import argparse
import copy
import math
import struct
import tempfile
from pathlib import Path

from review_unfold_uv_strip import (
    DENSITY, POLICY, ROOT, TEXTURE, assert_polymesh_f32_exact, cuff, represented, write_json,
)
from mesh import assess_uv_quality, require_uv_quality
from mesh_kernel import Client, KernelError

HEIGHTS = [0., 0.125, 0.25, 0.375]
CUFF = [0.5] * 4
SHOULDER = [0.5, 0.484375, 0.4375, 0.34375]
# Repeat twice around the regular dodecagon. Offsetting the stripe phase by a
# full turn leaves the sampled diagonal pattern continuous across the period.
U_PERIOD = 12 * math.sin(math.pi / 12) * DENSITY / TEXTURE[0]
V_PERIOD = 0.0625


def build(client, radii):
    commands = cuff()
    params = commands[0]["operation"]["parameters"]
    template = params["sections"][0]
    sections = []
    for z, radius in zip(HEIGHTS, radii):
        section = copy.deepcopy(template)
        section["origin"][2] = z
        section["profile"]["outer"]["radius"] = radius
        section["profile"]["holes"][0]["shape"]["radius"] = radius - 0.125
        sections.append(section)
    params["sections"] = sections
    # The loft starts with a cut at each panel. Author one continuous outer
    # band before unfolding it, keeping both perimeter rims and the bore intact.
    def target(entity_kind, count, **source):
        return {"source": source, "entity_kind": entity_kind, "min_count": count, "max_count": count}

    band = target("face", 36, kind="named", name="band")
    all_edges = target("edge", 84, kind="edges", target=band)
    rims = target("edge", 24, kind="boundary_edges", target=band)
    interior = target("edge", 60, kind="difference", target=all_edges, exclude=rims)
    commands.append({"command": "apply_to_target", "target": interior,
                     "operation": {"kind": "set_edge_attributes", "crease": 0, "seam": False}})
    client.apply(commands)
    region = client.call({"command": "extract_region", "selection": "band", "cap": "open"})["mesh"]
    assert len(region["faces"]) == 36
    rim = sorted((represented(v) for v in region["vertices"].values() if v[2] == 0),
                 key=lambda p: math.atan2(p[1], p[0]) % math.tau)
    seam = [[r, 0, z] for r, z in zip(radii, HEIGHTS)]
    assert rim[0] == seam[0]
    edit = {"kind": "unfold_uv_strip", "channel": 0, "texture_size": TEXTURE,
            "pixels_per_unit": DENSITY, "start_edge": rim[:2], "anchor": rim[0],
            "rows": 3, "seam_path": seam}
    return rim, {"command": "apply_to_selection", "name": "band",
                 "operation": {"kind": "game", "edit": edit}}


def check_layout(source, final, rim):
    comparable = copy.deepcopy(final)
    groups = {}
    anchor = None
    for key, face in final["faces"].items():
        if face["material"] != 1:
            continue
        original = source["faces"][key]
        comparable["faces"][key]["corner_uvs"] = original["corner_uvs"]
        positions = [represented(source["vertices"][str(v)]) for v in face["vertices"]]
        if rim[0] in positions and rim[1] in positions:
            i = positions.index(rim[0])
            anchor = original["corner_uvs"][i]
            assert face["corner_uvs"][i] == anchor
        for p, uv in zip(positions, face["corner_uvs"]):
            groups.setdefault(tuple(p), []).append(struct.unpack("2f", struct.pack("2f", *uv)))
    assert anchor is not None and len(groups) == 48
    anchor = struct.unpack("2f", struct.pack("2f", *anchor))
    # Corner phase errors bound the linearly interpolated stripe phase inside each triangle.
    max_drift = 0.
    for i, (x, y, _) in enumerate(rim):
        for z in HEIGHTS:
            choices = groups[(x, y, z)]
            assert len(choices) == (2 if z in (HEIGHTS[0], HEIGHTS[-1]) else 4)
            copies = sorted({tuple(uv) for uv in choices})
            stations = [i] if i else [0, 12]
            assert len(copies) == len(stations)
            for (u, v), station in zip(copies, stations):
                ideal_u = anchor[0] + station / 12 * U_PERIOD
                ideal_v = anchor[1] + z * DENSITY / TEXTURE[1]
                assert abs(u - ideal_u) * TEXTURE[0] < 0.001
                assert abs(v - ideal_v) * TEXTURE[1] < 0.001
                phase_error_v = (v - ideal_v) - (u - ideal_u) * 2 * V_PERIOD / U_PERIOD
                max_drift = max(max_drift, abs(phase_error_v) * TEXTURE[1])
    assert max_drift < 0.001
    seam_edges = 0
    for key, e in final["edges"].items():
        points = [represented(final["vertices"][str(v)]) for v in e["vertices"]]
        if all(p[:2] == rim[0][:2] for p in points):
            seam_edges += 1
            assert e["seam"]
            comparable["edges"][key]["seam"] = source["edges"][key]["seam"]
    assert seam_edges == 3
    assert_polymesh_f32_exact(source, comparable)
    return max_drift


def review(out, reference):
    binary = ROOT / "target/release/mesh-cli"
    with Client(binary, reference=reference) as c:
        c.inspect()
        rim, command = build(c, CUFF)
        source = c.call({"command": "get_mesh"})["mesh"]
        before = assess_uv_quality(c, "band", POLICY, expected_revision=c.revision)["report"]
        assert not before["passed"]
        with c.prepare([command]) as preview:
            report = require_uv_quality(c, "band", POLICY, expected_revision=preview.result["base_revision"],
                                        token=preview.token)["report"]
            receipt = preview.commit()["receipt"]
        final = c.call({"command": "get_mesh"})["mesh"]
        drift = check_layout(source, final, rim)
        assert report["triangle_count"] == 72 and report["chart_count"] == 1
        assert report == assess_uv_quality(c, "band", POLICY, expected_revision=c.revision)["report"]
        path = out / "cuff.mesh.json"
        c.save_current(path)
        c.call({"command": "load", "path": str(path), "expected_revision": c.revision})
        assert_polymesh_f32_exact(final, c.call({"command": "get_mesh"})["mesh"])
        assert report == assess_uv_quality(c, "band", POLICY, expected_revision=c.revision)["report"]
        texture = ROOT / 'artifacts/uv-multi-row-cuff/diagonal.png'
        c.call({"command": "view", "path": str(out / "cuff.html"), "materials": {
            "0": {"base_color": [0.2, 0.24, 0.28], "metallic": 0.65, "roughness": 0.45},
            "1": {"base_color": [1, 1, 1], "base_color_texture": {"path": str(texture)},
                  "metallic": 0.35, "roughness": 0.45}}})
    with Client(binary, reference=reference) as c:
        c.inspect()
        _, shoulder = build(c, SHOULDER)
        state = c.inspect()
        history = c.call({"command": "history"})
        original = c.call({"command": "get_mesh"})
        try:
            with c.prepare([shoulder]):
                raise AssertionError("Non-developable shoulder accepted")
        except KernelError as error:
            assert "UV path conflict" in str(error), error
            rejection = error.response
        assert state == c.inspect() and history == c.call({"command": "history"})
        assert original == c.call({"command": "get_mesh"})
    write_json(out / "review.json", {"executor": receipt["backend"], "edit": command,
               "before": before, "after": report, "max_diagonal_stripe_error_px": drift,
               "native_roundtrip_exact": True, "shoulder_rejection": rejection})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--gpu", action="store_true")
    args = parser.parse_args()
    local = ROOT / "artifacts/local"
    local.mkdir(exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix="multi-row-cuff-", dir=local))
    print(out, flush=True)
    review(out, reference=not args.gpu)
