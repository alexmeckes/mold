"""Unfold the outside of a hollow 12-sided cuff through the ordinary modeling API."""
import argparse
import copy
from pathlib import Path
import struct
import tempfile

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, write_json
from mesh import assess_uv_quality, require_uv_quality
from mesh_kernel import Client

TEXTURE = [2048, 2048]
DENSITY = 512
POLICY = {"channel": 0, "texture_size": TEXTURE, "limits": {
    "maximum_anisotropy": 1.00001, "minimum_texels_per_unit": 511.99,
    "maximum_texels_per_unit": 512.01, "maximum_overlap_pairs": 0,
    "maximum_mirrored_triangles": 0, "maximum_degenerate_triangles": 0}}


def cuff():
    def polygon(radius):
        return {"kind": "regular_polygon", "center": [0, 0], "radius": radius,
                "sides": 12, "rotation_degrees": 0}
    profile = {"outer": polygon(0.5), "holes": [{"name": "wrist", "shape": polygon(0.375)}]}
    sections = [{"origin": [0, 0, z], "axis_u": [1, 0, 0], "axis_v": [0, 1, 0],
                 "profile": profile} for z in (0, 0.25)]
    return [{"command": "operation", "output_prefix": "cuff", "operation": {
        "kind": "loft", "parameters": {"sections": sections, "material": 0}}},
        {"command": "select_output", "name": "band", "role": "cuff.outer_walls"},
        {"command": "apply_to_selection", "name": "band",
         "operation": {"kind": "set_material", "material": 1}}]


def represented(point):
    return list(struct.unpack('3f', struct.pack('3f', *point)))


def review(out, reference):
    with Client(ROOT / 'target/release/mesh-cli', reference=reference) as client:
        client.inspect()
        client.apply(cuff())
        source = client.call({"command": "get_mesh"})["mesh"]
        ring = client.call({"command": "extract_region", "selection": "band", "cap": "open"})["mesh"]
        assert len(ring["faces"]) == 12
        # The first quarter's lower rim starts on +X; use the represented neighbor
        # with the smallest positive Y, rather than computing its coordinates again.
        start = [0.5, 0., 0.]
        end = min((represented(p) for p in ring["vertices"].values()
                   if p[2] == 0 and p[0] > 0 and p[1] > 0), key=lambda p: p[1])
        top = [0.5, 0., 0.25]
        edit = {"kind": "unfold_uv_strip", "channel": 0, "texture_size": TEXTURE,
                "pixels_per_unit": DENSITY, "start_edge": [start, end],
                "anchor": start, "seam_edge": [start, top]}
        before = assess_uv_quality(client, "band", POLICY, expected_revision=client.revision)["report"]
        assert not before["passed"]
        with client.prepare([{"command": "apply_to_selection", "name": "band",
                              "operation": {"kind": "game", "edit": edit}}]) as preview:
            report = require_uv_quality(client, "band", POLICY, token=preview.token,
                                        expected_revision=preview.result["base_revision"])["report"]
            receipt = preview.commit()["receipt"]
        assert report["triangle_count"] == 24
        assert report == assess_uv_quality(client, "band", POLICY, expected_revision=client.revision)["report"]
        final = client.call({"command": "get_mesh"})["mesh"]
        comparable = copy.deepcopy(final)
        corners = {}
        seed_anchor = None
        selected = 0
        for key, face in source['faces'].items():
            points = [represented(source['vertices'][str(v)]) for v in face['vertices']]
            if len(points) != 4 or any(x*x + y*y < 0.24 for x, y, _ in points):
                continue
            selected += 1
            uvs = final['faces'][key]['corner_uvs']
            comparable['faces'][key]['corner_uvs'] = face['corner_uvs']
            if start in points and end in points:
                seed_anchor = face['corner_uvs'][points.index(start)]
                assert uvs[points.index(start)] == seed_anchor
                assert uvs[points.index(end)][0] > seed_anchor[0]
            for position, uv in zip(points, uvs):
                corners.setdefault(tuple(position), []).append(uv)
        assert selected == 12 and seed_anchor is not None and len(corners) == 24
        max_stripe_drift = 0.0
        for position, pair in corners.items():
            expected_v = seed_anchor[1] + position[2] * DENSITY / TEXTURE[1]
            max_stripe_drift = max(max_stripe_drift, *(abs(uv[1] - expected_v) * TEXTURE[1] for uv in pair))
            assert len(pair) == 2
            if list(position) in (start, top):
                assert abs(pair[0][0] - pair[1][0]) > 0.7
                assert abs(pair[0][1] - pair[1][1]) < 0.000001
            else:
                assert pair[0] == pair[1]
        assert max_stripe_drift < 0.001
        seam = next(k for k, edge in source['edges'].items() if
                    {tuple(represented(source['vertices'][str(i)])) for i in edge['vertices']}
                    == {tuple(start),tuple(top)})
        assert final['edges'][seam]['seam']
        comparable['edges'][seam]['seam'] = source['edges'][seam]['seam']
        assert_polymesh_f32_exact(source, comparable)
        checkpoint = out / 'cuff.mesh.json'
        client.save_current(checkpoint)
        client.call({"command": "load", "path": str(checkpoint), "expected_revision": client.revision})
        assert_polymesh_f32_exact(final, client.call({"command": "get_mesh"})["mesh"])
        assert report == assess_uv_quality(client, "band", POLICY, expected_revision=client.revision)["report"]
        texture = ROOT / 'artifacts/uv-strip-cuff/stripe.png'
        client.call({"command": "view", "path": str(out / "cuff.html"), "materials": {
            "0": {"base_color": [0.2, 0.24, 0.28], "metallic": 0.65, "roughness": 0.45},
            "1": {"base_color": [1, 1, 1], "base_color_texture": {"path": str(texture)},
                  "metallic": 0.35, "roughness": 0.45}}})
        write_json(out / "review.json", {"executor": receipt["backend"], "edit": edit,
                   "before": before, "after": report, "seam_bottom_uvs": corners[tuple(start)],
                   "seam_top_uvs": corners[tuple(top)], "continuous_other_hinges": 11, "max_stripe_drift_pixels": max_stripe_drift,
                   "native_roundtrip_exact": True, "fixed_seed_anchor": seed_anchor})


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--gpu', action='store_true')
    args = parser.parse_args()
    local = ROOT / 'artifacts/local'
    local.mkdir(exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix='unfolded-cuff-', dir=local))
    print(out, flush=True)
    review(out, reference=not args.gpu)
