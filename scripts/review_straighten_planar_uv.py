"""Exercise an anchored UV repair on the end cap of a rotated mounting plate."""
import argparse
import copy
from pathlib import Path
import tempfile

from review_attribute_quality import ROOT, write_json, assert_polymesh_f32_exact
from mesh import assess_uv_quality, require_uv_quality
from mesh_kernel import Client

ANCHOR = [1, 0, 0]
DIRECTION_EDGE = [ANCHOR, [1, 4, 0]]
POLICY = {"channel": 0, "texture_size": [2048, 2048], "limits": {
    "maximum_anisotropy": 1.00001, "minimum_texels_per_unit": 511.99,
    "maximum_texels_per_unit": 512.01, "maximum_overlap_pairs": 0,
    "maximum_out_of_tile_charts": 0, "maximum_mirrored_triangles": 0,
    "maximum_degenerate_triangles": 0}}


def edit(parameters):
    return {"command": "apply_to_selection", "name": "panel",
            "operation": {"kind": "game", "edit": parameters}}


def plate():
    profile = {"outer": {"kind": "rectangle", "center": [2, 1], "size": [4, 2]},
               "holes": [{"name": "mount", "shape": {"kind": "rectangle",
                         "center": [2, 1], "size": [1, 0.5]}}]}
    sections = [{"origin": [x, 0, 0], "axis_u": [0, 1, 0], "axis_v": [0, 0, 1],
                 "profile": profile} for x in (0, 1)]
    return [{"command": "operation", "output_prefix": "plate",
             "operation": {"kind": "loft", "parameters": {"sections": sections, "material": 0}}},
            {"command": "select_output", "name": "panel", "role": "plate.end_cap"},
            edit({"kind": "project_uv", "channel": 0, "projection": {
                "kind": "planar", "origin": ANCHOR, "u": [0, 0.5, 0], "v": [0, 0, 0.125]}})]


def review(binary, out, reference=True):
    with Client(binary, reference=reference) as c:
        c.inspect()
        c.apply(plate())
        source = c.call({"command": "get_mesh"})["mesh"]
        before = assess_uv_quality(c, "panel", POLICY, expected_revision=c.revision)["report"]
        assert not before["passed"] and abs(before["anisotropy_max"] - 4) < 0.00001
        command = edit({"kind": "straighten_planar_uv", "channel": 0,
                        "texture_size": POLICY["texture_size"], "pixels_per_unit": 512,
                        "anchor": ANCHOR, "direction_edge": DIRECTION_EDGE})
        with c.prepare([command]) as preview:
            checked = require_uv_quality(c, "panel", POLICY, token=preview.token,
                                         expected_revision=preview.result["base_revision"])["report"]
            receipt = preview.commit()["receipt"]
        after = assess_uv_quality(c, "panel", POLICY, expected_revision=c.revision)["report"]
        assert after == checked
        repaired = c.call({"command": "get_mesh"})["mesh"]
        # Identify the authored cap from its plane and hole ring, independent of IDs.
        caps = [key for key, f in source["faces"].items() if f.get("hole_starts")
                and all(source["vertices"][str(v)][0] == 1 for v in f["vertices"])]
        assert len(caps) == 1
        cap = caps[0]
        original = source["faces"][cap]
        repaired_uvs = repaired["faces"][cap]["corner_uvs"]
        positions = [source["vertices"][str(v)] for v in original["vertices"]]
        anchor_i, end_i = (positions.index(p) for p in DIRECTION_EDGE)
        assert original["corner_uvs"][anchor_i] == repaired_uvs[anchor_i]
        assert repaired_uvs[end_i] == [repaired_uvs[anchor_i][0] + 1, repaired_uvs[anchor_i][1]]
        # Restore only the edited corner field for an exact comparison of every other field.
        comparable = copy.deepcopy(repaired)
        comparable["faces"][cap]["corner_uvs"] = original["corner_uvs"]
        assert_polymesh_f32_exact(source, comparable)
        path = out / "plate.mesh.json"
        c.save_current(path)
        c.call({"command": "load", "path": str(path), "expected_revision": c.revision})
        assert_polymesh_f32_exact(repaired, c.call({"command": "get_mesh"})["mesh"])
        assert after == assess_uv_quality(c, "panel", POLICY, expected_revision=c.revision)["report"]
        write_json(out / "review.json", {"executor": receipt["backend"], "edit": command,
                   "before": before, "after": after, "unchanged_other_fields": True,
                   "fixed_anchor": True, "native_roundtrip_exact": True})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--gpu", action="store_true", help="use the ordinary GPU executor")
    args = parser.parse_args()
    local = ROOT / "artifacts/local"
    local.mkdir(exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix="straightened-plate-", dir=local))
    print(out, flush=True)
    review(ROOT / "target/release/mesh-cli", out, reference=not args.gpu)
