#!/usr/bin/env python3
"""Self-contained unit tests for `benchmarks/blind_novel_briefs/grade_glb.py`.

Generates synthetic valid & intentionally defective binary glTF 2.0 (.glb) assets in-memory
and verifies that `grade_glb.py` passes valid assets for all 6 briefs and catches every
defect class (bad container, bad bounds, NaN/non-unit normals, non-manifold/open edges,
out-of-tile/overlapping UVs, missing textures/extensions, blocked doorway corridors,
unnormalized skin weights, bad joint indices, missing clips, and cross-limb bleed).
"""
from __future__ import annotations

import json
import math
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
from typing import Any

BENCH_DIR = Path(__file__).resolve().parent
if str(BENCH_DIR) not in sys.path:
    sys.path.insert(0, str(BENCH_DIR))

import grade_glb  # noqa: E402


# ---------------------------------------------------------------------------
# Minimal Synthetic Binary GLB Builder
# ---------------------------------------------------------------------------


def _pad4(data: bytes, pad_byte: bytes = b"\x00") -> bytes:
    rem = len(data) % 4
    return data if rem == 0 else data + pad_byte * (4 - rem)


def _make_subdivided_box(
    x0: float,
    x1: float,
    y0: float,
    y1: float,
    z0: float,
    z1: float,
    div: int = 3,
    uv_offset: tuple[float, float] = (0.0, 0.0),
    uv_scale: float = 0.25,
    overlap_uv: bool = False,
) -> tuple[list[tuple[float, float, float]], list[tuple[float, float, float]], list[tuple[float, float]], list[int]]:
    """Build a watertight subdivided box with non-overlapping per-face tile UVs in [0, 1]."""
    positions: list[tuple[float, float, float]] = []
    normals: list[tuple[float, float, float]] = []
    uvs: list[tuple[float, float]] = []
    indices: list[int] = []

    # 6 faces arranged in a 3x2 non-overlapping grid inside [uv_offset, uv_offset + uv_scale]
    faces = [
        # (origin, u_vec, v_vec, normal, tile_col, tile_row)
        ((x0, y0, z1), (x1 - x0, 0.0, 0.0), (0.0, y1 - y0, 0.0), (0.0, 0.0, 1.0), 0, 0),
        ((x1, y0, z0), (x0 - x1, 0.0, 0.0), (0.0, y1 - y0, 0.0), (0.0, 0.0, -1.0), 1, 0),
        ((x1, y0, z1), (0.0, 0.0, z0 - z1), (0.0, y1 - y0, 0.0), (1.0, 0.0, 0.0), 2, 0),
        ((x0, y0, z0), (0.0, 0.0, z1 - z0), (0.0, y1 - y0, 0.0), (-1.0, 0.0, 0.0), 0, 1),
        ((x0, y1, z1), (x1 - x0, 0.0, 0.0), (0.0, 0.0, z0 - z1), (0.0, 1.0, 0.0), 1, 1),
        ((x0, y0, z0), (x1 - x0, 0.0, 0.0), (0.0, 0.0, z1 - z0), (0.0, -1.0, 0.0), 2, 1),
    ]
    tw = uv_scale / 3.0
    th = uv_scale / 2.0
    margin = 0.04

    for orig, uvec, vvec, norm, col, row in faces:
        base = len(positions)
        for iy in range(div + 1):
            tv = iy / div
            for ix in range(div + 1):
                tu = ix / div
                px = orig[0] + uvec[0] * tu + vvec[0] * tv
                py = orig[1] + uvec[1] * tu + vvec[1] * tv
                pz = orig[2] + uvec[2] * tu + vvec[2] * tv
                positions.append((px, py, pz))
                normals.append(norm)
                if overlap_uv:
                    uvs.append((0.1 + 0.8 * tu, 0.1 + 0.8 * tv))
                else:
                    u = uv_offset[0] + (col + margin + (1.0 - 2.0 * margin) * tu) * tw
                    v = uv_offset[1] + (row + margin + (1.0 - 2.0 * margin) * tv) * th
                    uvs.append((u, v))
        stride = div + 1
        for iy in range(div):
            for ix in range(div):
                i0 = base + iy * stride + ix
                i1 = i0 + 1
                i2 = i0 + stride
                i3 = i2 + 1
                indices.extend([i0, i1, i3, i0, i3, i2])
    return positions, normals, uvs, indices


def _pack_glb(
    meshes_data: list[dict[str, Any]],
    *,
    materials: list[dict[str, Any]] | None = None,
    images_bytes: list[bytes] | None = None,
    extensions_used: list[str] | None = None,
    skin_joints: list[tuple[str, tuple[float, float, float]]] | None = None,
    animations_count: int = 0,
) -> bytes:
    bin_buf = bytearray()
    buffer_views: list[dict[str, Any]] = []
    accessors: list[dict[str, Any]] = []

    def add_bv(raw: bytes) -> int:
        while len(bin_buf) % 4 != 0:
            bin_buf.append(0)
        off = len(bin_buf)
        bin_buf.extend(raw)
        idx = len(buffer_views)
        buffer_views.append({"buffer": 0, "byteOffset": off, "byteLength": len(raw)})
        return idx

    def add_acc(raw: bytes, comp_type: int, acc_type: str, count: int) -> int:
        bv = add_bv(raw)
        idx = len(accessors)
        accessors.append(
            {"bufferView": bv, "componentType": comp_type, "count": count, "type": acc_type}
        )
        return idx

    gltf_meshes: list[dict[str, Any]] = []
    gltf_nodes: list[dict[str, Any]] = []

    for m_idx, md in enumerate(meshes_data):
        pos = md["positions"]
        nrm = md.get("normals")
        uv0 = md.get("uv0")
        uv1 = md.get("uv1")
        inds = md["indices"]

        attrs: dict[str, int] = {}
        pos_bytes = b"".join(struct.pack("<3f", *p) for p in pos)
        attrs["POSITION"] = add_acc(pos_bytes, 5126, "VEC3", len(pos))

        if nrm is not None:
            nrm_bytes = b"".join(struct.pack("<3f", *n) for n in nrm)
            attrs["NORMAL"] = add_acc(nrm_bytes, 5126, "VEC3", len(nrm))
        if uv0 is not None:
            uv0_bytes = b"".join(struct.pack("<2f", *u) for u in uv0)
            attrs["TEXCOORD_0"] = add_acc(uv0_bytes, 5126, "VEC2", len(uv0))
        if uv1 is not None:
            uv1_bytes = b"".join(struct.pack("<2f", *u) for u in uv1)
            attrs["TEXCOORD_1"] = add_acc(uv1_bytes, 5126, "VEC2", len(uv1))
        if "joints0" in md and "weights0" in md:
            j_bytes = b"".join(struct.pack("<4H", *j) for j in md["joints0"])
            w_bytes = b"".join(struct.pack("<4f", *w) for w in md["weights0"])
            attrs["JOINTS_0"] = add_acc(j_bytes, 5123, "VEC4", len(md["joints0"]))
            attrs["WEIGHTS_0"] = add_acc(w_bytes, 5126, "VEC4", len(md["weights0"]))

        idx_bytes = b"".join(struct.pack("<I", i) for i in inds)
        idx_acc = add_acc(idx_bytes, 5125, "SCALAR", len(inds))

        prim: dict[str, Any] = {"attributes": attrs, "indices": idx_acc, "mode": 4}
        if materials:
            prim["material"] = md.get("material", 0)
        gltf_meshes.append({"name": md.get("name", f"mesh_{m_idx}"), "primitives": [prim]})
        node: dict[str, Any] = {"name": md.get("name", f"node_{m_idx}"), "mesh": m_idx}
        if "translation" in md:
            node["translation"] = md["translation"]
        if skin_joints is not None and m_idx == 0:
            node["skin"] = 0
        gltf_nodes.append(node)

    gltf_images: list[dict[str, Any]] = []
    gltf_textures: list[dict[str, Any]] = []
    for i, img_data in enumerate(images_bytes or []):
        bv = add_bv(img_data)
        gltf_images.append({"bufferView": bv, "mimeType": "image/png"})
        gltf_textures.append({"source": i})

    gltf_skins: list[dict[str, Any]] = []
    gltf_anims: list[dict[str, Any]] = []
    if skin_joints is not None:
        joint_node_indices: list[int] = []
        ibm_bytes = bytearray()
        for jname, jpos in skin_joints:
            n_idx = len(gltf_nodes)
            gltf_nodes.append({"name": jname, "translation": list(jpos)})
            joint_node_indices.append(n_idx)
            ibm_bytes.extend(
                struct.pack(
                    "<16f",
                    1.0, 0.0, 0.0, 0.0,
                    0.0, 1.0, 0.0, 0.0,
                    0.0, 0.0, 1.0, 0.0,
                    -jpos[0], -jpos[1], -jpos[2], 1.0,
                )
            )
        ibm_acc = add_acc(bytes(ibm_bytes), 5126, "MAT4", len(skin_joints))
        gltf_skins.append({"joints": joint_node_indices, "inverseBindMatrices": ibm_acc})

        for a_idx in range(animations_count):
            t_acc = add_acc(struct.pack("<2f", 0.0, 1.0), 5126, "SCALAR", 2)
            r_acc = add_acc(
                struct.pack("<8f", 0.0, 0.0, 0.0, 1.0, 0.0, 0.1 * (a_idx + 1), 0.0, 0.99),
                5126,
                "VEC4",
                2,
            )
            gltf_anims.append(
                {
                    "name": f"clip_{a_idx}",
                    "samplers": [{"input": t_acc, "output": r_acc, "interpolation": "LINEAR"}],
                    "channels": [{"sampler": 0, "target": {"node": joint_node_indices[0], "path": "rotation"}}],
                }
            )

    bin_padded = _pad4(bytes(bin_buf), b"\x00")
    doc: dict[str, Any] = {
        "asset": {"version": "2.0"},
        "scenes": [{"nodes": list(range(len(gltf_nodes)))}],
        "scene": 0,
        "nodes": gltf_nodes,
        "meshes": gltf_meshes,
        "buffers": [{"byteLength": len(bin_padded)}],
        "bufferViews": buffer_views,
        "accessors": accessors,
    }
    if materials:
        doc["materials"] = materials
    if gltf_images:
        doc["images"] = gltf_images
        doc["textures"] = gltf_textures
    if extensions_used:
        doc["extensionsUsed"] = extensions_used
    if gltf_skins:
        doc["skins"] = gltf_skins
    if gltf_anims:
        doc["animations"] = gltf_anims

    json_bytes = _pad4(json.dumps(doc, separators=(",", ":")).encode("utf-8"), b" ")
    total_len = 12 + 8 + len(json_bytes) + 8 + len(bin_padded)
    header = struct.pack("<4sII", b"glTF", 2, total_len)
    c0 = struct.pack("<II", len(json_bytes), grade_glb.CHUNK_JSON) + json_bytes
    c1 = struct.pack("<II", len(bin_padded), grade_glb.CHUNK_BIN) + bin_padded
    return header + c0 + c1


def _fake_png() -> bytes:
    return grade_glb.PNG_MAGIC + b"\x00\x00\x00\x0dIHDR" + b"\x00" * 16


class TestBlindNovelBriefGrader(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.briefs_path = BENCH_DIR / "briefs.json"
        cls.catalog = json.loads(cls.briefs_path.read_text(encoding="utf-8"))
        cls.briefs = {b["id"]: b for b in cls.catalog["briefs"]}

    def test_briefs_catalog_has_all_twenty_novel_briefs(self) -> None:
        expected = [
            "b01_stepped_mounting_flange",
            "b02_curved_cable_bracket",
            "b03_dungeon_archway_module",
            "b04_articulated_lantern_prop",
            "b05_sculpted_relic_totem",
            "b06_biped_automaton_rig",
            "b07_armored_paladin_character",
            "b08_modular_trim_wall_corner",
            "b09_runed_broadsword_weapon",
            "b10_kite_shield_heraldic",
            "b11_stylized_dungeon_brazier",
            "b12_ancient_treasure_chest",
            "b13_oak_foliage_cluster",
            "b14_fern_groundcover_clump",
            "b15_tracked_scout_mech",
            "b16_hover_cargo_skiff",
            "b17_stone_well_courtyard_minizone",
            "b18_dungeon_shrine_alcove_minizone",
            "b19_ornate_column_capital",
            "b20_rigged_goblin_raider",
        ]
        self.assertEqual([b["id"] for b in self.catalog["briefs"]], expected)
        categories = {b["category"] for b in self.catalog["briefs"]}
        for required_cat in (
            "cad_mechanical",
            "rigged_character_armor",
            "trim_sheet_architecture",
            "weapon",
            "dungeon_prop",
            "foliage",
            "vehicle_mech",
            "mini_zone",
        ):
            self.assertIn(required_cat, categories)

    def test_valid_assets_pass_all_six_briefs(self) -> None:
        # b01: stepped mounting flange (0.24 x 0.06 x 0.24)
        p, n, u, idx = _make_subdivided_box(-0.12, 0.12, 0.0, 0.06, -0.12, 0.12, div=4)
        r1 = grade_glb.grade_glb_bytes(
            _pack_glb([{"positions": p, "normals": n, "uv0": u, "indices": idx}]),
            self.briefs["b01_stepped_mounting_flange"],
        )
        self.assertTrue(r1["passed"], r1["failures"])

        # b02: curved cable bracket (0.18 x 0.10 x 0.14)
        p, n, u, idx = _make_subdivided_box(-0.09, 0.09, 0.0, 0.10, -0.07, 0.07, div=4)
        r2 = grade_glb.grade_glb_bytes(
            _pack_glb([{"positions": p, "normals": n, "uv0": u, "indices": idx}]),
            self.briefs["b02_curved_cable_bracket"],
        )
        self.assertTrue(r2["passed"], r2["failures"])

        # b03: concave dungeon archway with clear navigable doorway [-0.70..0.70, 0.10..2.10, -0.42..0.42]
        left_p, left_n, left_u, left_i = _make_subdivided_box(-1.5, -0.85, 0.0, 2.3, -0.4, 0.4, div=3, uv_offset=(0.0, 0.0), uv_scale=0.30)
        right_p, right_n, right_u, right_i = _make_subdivided_box(0.85, 1.5, 0.0, 2.3, -0.4, 0.4, div=3, uv_offset=(0.35, 0.0), uv_scale=0.30)
        lintel_p, lintel_n, lintel_u, lintel_i = _make_subdivided_box(-1.5, 1.5, 2.3, 3.2, -0.4, 0.4, div=3, uv_offset=(0.0, 0.35), uv_scale=0.30)
        arch_mats = [{
            "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "metallicRoughnessTexture": {"index": 1}},
            "normalTexture": {"index": 2},
        }]
        r3 = grade_glb.grade_glb_bytes(
            _pack_glb(
                [
                    {"name": "jamb_l", "positions": left_p, "normals": left_n, "uv0": left_u, "uv1": left_u, "indices": left_i},
                    {"name": "jamb_r", "positions": right_p, "normals": right_n, "uv0": right_u, "uv1": right_u, "indices": right_i},
                    {"name": "lintel", "positions": lintel_p, "normals": lintel_n, "uv0": lintel_u, "uv1": lintel_u, "indices": lintel_i},
                ],
                materials=arch_mats,
                images_bytes=[_fake_png(), _fake_png(), _fake_png()],
            ),
            self.briefs["b03_dungeon_archway_module"],
        )
        self.assertTrue(r3["passed"], r3["failures"])

        # b04: multi-part mated lantern with KHR_materials_emissive_strength > 1.0
        base_p, base_n, base_u, base_i = _make_subdivided_box(-0.12, 0.12, 0.0, 0.08, -0.12, 0.12, div=3, uv_offset=(0.0, 0.0), uv_scale=0.30)
        cage_p, cage_n, cage_u, cage_i = _make_subdivided_box(-0.10, 0.10, 0.08, 0.34, -0.10, 0.10, div=3, uv_offset=(0.35, 0.0), uv_scale=0.30)
        hdl_p, hdl_n, hdl_u, hdl_i = _make_subdivided_box(-0.08, 0.08, 0.34, 0.42, -0.02, 0.02, div=3, uv_offset=(0.0, 0.35), uv_scale=0.30)
        lantern_mats = [{
            "emissiveFactor": [1.0, 0.6, 0.2],
            "extensions": {"KHR_materials_emissive_strength": {"emissiveStrength": 3.5}},
        }]
        r4 = grade_glb.grade_glb_bytes(
            _pack_glb(
                [
                    {"name": "base", "positions": base_p, "normals": base_n, "uv0": base_u, "indices": base_i},
                    {"name": "cage", "positions": cage_p, "normals": cage_n, "uv0": cage_u, "indices": cage_i},
                    {"name": "handle", "positions": hdl_p, "normals": hdl_n, "uv0": hdl_u, "indices": hdl_i},
                ],
                materials=lantern_mats,
                extensions_used=["KHR_materials_emissive_strength"],
            ),
            self.briefs["b04_articulated_lantern_prop"],
        )
        self.assertTrue(r4["passed"], r4["failures"])

        # b05: sculpted relic totem with 4 baked PBR maps + clean UVs
        p, n, u, idx = _make_subdivided_box(-0.25, 0.25, 0.0, 1.40, -0.25, 0.25, div=5, uv_scale=0.90)
        totem_mats = [{
            "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "metallicRoughnessTexture": {"index": 1}},
            "normalTexture": {"index": 2},
            "occlusionTexture": {"index": 3},
        }]
        r5 = grade_glb.grade_glb_bytes(
            _pack_glb(
                [{"positions": p, "normals": n, "uv0": u, "indices": idx}],
                materials=totem_mats,
                images_bytes=[_fake_png(), _fake_png(), _fake_png(), _fake_png()],
            ),
            self.briefs["b05_sculpted_relic_totem"],
        )
        self.assertTrue(r5["passed"], r5["failures"])

        # b06: rigged biped automaton with 12 joints, 2 clips, normalized weights, zero cross-limb bleed
        r6 = grade_glb.grade_glb_bytes(self._build_rigged_biped_glb(inject_bleed=False), self.briefs["b06_biped_automaton_rig"])
        self.assertTrue(r6["passed"], r6["failures"])

    def _build_rigged_biped_glb(
        self,
        *,
        inject_bleed: bool = False,
        bad_weight_sum: bool = False,
        bad_joint_index: bool = False,
        animations_count: int = 2,
    ) -> bytes:
        # Left leg (x in [0.10, 0.35]), right leg (x in [-0.35, -0.10]), torso+head (x in [-0.40, 0.40])
        lp, ln, lu, li = _make_subdivided_box(0.10, 0.35, 0.0, 0.90, -0.15, 0.15, div=4, uv_offset=(0.0, 0.0), uv_scale=0.30)
        rp, rn, ru, ri = _make_subdivided_box(-0.35, -0.10, 0.0, 0.90, -0.15, 0.15, div=4, uv_offset=(0.35, 0.0), uv_scale=0.30)
        tp, tn, tu, ti = _make_subdivided_box(-0.40, 0.40, 0.90, 1.80, -0.22, 0.22, div=4, uv_offset=(0.0, 0.35), uv_scale=0.30)

        off_r = len(lp)
        off_t = off_r + len(rp)
        all_p = lp + rp + tp
        all_n = ln + rn + tn
        all_u = lu + ru + tu
        all_i = li + [i + off_r for i in ri] + [i + off_t for i in ti]

        # 12 joints with L on +X and R on -X
        joints = [
            ("pelvis", (0.0, 0.90, 0.0)),
            ("spine", (0.0, 1.15, 0.0)),
            ("chest", (0.0, 1.40, 0.0)),
            ("head", (0.0, 1.65, 0.0)),
            ("leg_l", (0.20, 0.85, 0.0)),
            ("shin_l", (0.20, 0.45, 0.0)),
            ("arm_l", (0.35, 1.40, 0.0)),
            ("forearm_l", (0.35, 1.10, 0.0)),
            ("leg_r", (-0.20, 0.85, 0.0)),
            ("shin_r", (-0.20, 0.45, 0.0)),
            ("arm_r", (-0.35, 1.40, 0.0)),
            ("forearm_r", (-0.35, 1.10, 0.0)),
        ]
        j0: list[tuple[int, int, int, int]] = []
        w0: list[tuple[float, float, float, float]] = []
        for idx_v, (vx, _vy, _vz) in enumerate(all_p):
            if idx_v < off_r:
                # Left leg (+X)
                if inject_bleed and idx_v == 0:
                    j0.append((4, 8, 0, 0))  # leg_l + leg_r bleed!
                    w0.append((0.65, 0.35, 0.0, 0.0))
                else:
                    j0.append((4, 5, 0, 0))
                    w0.append((0.6, 0.4, 0.0, 0.0))
            elif idx_v < off_t:
                # Right leg (-X)
                j0.append((8, 9, 0, 0))
                w0.append((0.6, 0.4, 0.0, 0.0))
            else:
                # Torso/arms
                if vx > 0.25:
                    j0.append((6, 2, 0, 0))
                    w0.append((0.7, 0.3, 0.0, 0.0))
                elif vx < -0.25:
                    j0.append((10, 2, 0, 0))
                    w0.append((0.7, 0.3, 0.0, 0.0))
                else:
                    j0.append((1, 2, 0, 0))
                    w0.append((0.5, 0.5, 0.0, 0.0))

        if bad_weight_sum:
            w0[0] = (0.2, 0.2, 0.0, 0.0)
        if bad_joint_index:
            j0[0] = (99, 0, 0, 0)

        return _pack_glb(
            [{
                "name": "automaton",
                "positions": all_p,
                "normals": all_n,
                "uv0": all_u,
                "indices": all_i,
                "joints0": j0,
                "weights0": w0,
            }],
            skin_joints=joints,
            animations_count=animations_count,
        )

    def test_rejects_corrupt_glb_container(self) -> None:
        r = grade_glb.grade_glb_bytes(b"NOPE" + b"\x00" * 32, self.briefs["b01_stepped_mounting_flange"])
        self.assertFalse(r["passed"])
        self.assertFalse(r["checks"]["glb_container_valid"])

    def test_rejects_bad_bounding_box_extents(self) -> None:
        p, n, u, idx = _make_subdivided_box(-0.5, 0.5, 0.0, 0.5, -0.5, 0.5, div=4)
        r = grade_glb.grade_glb_bytes(
            _pack_glb([{"positions": p, "normals": n, "uv0": u, "indices": idx}]),
            self.briefs["b01_stepped_mounting_flange"],
        )
        self.assertFalse(r["passed"])
        self.assertFalse(r["checks"]["bounding_extents"])

    def test_rejects_nan_and_non_unit_normals(self) -> None:
        p, n, u, idx = _make_subdivided_box(-0.12, 0.12, 0.0, 0.06, -0.12, 0.12, div=4)
        n[0] = (math.nan, 0.0, 1.0)
        r = grade_glb.grade_glb_bytes(
            _pack_glb([{"positions": p, "normals": n, "uv0": u, "indices": idx}]),
            self.briefs["b01_stepped_mounting_flange"],
        )
        self.assertFalse(r["passed"])
        self.assertFalse(r["checks"]["valid_normals"])

        # Non-unit normal (length = 5.0)
        p2, n2, u2, idx2 = _make_subdivided_box(-0.12, 0.12, 0.0, 0.06, -0.12, 0.12, div=4)
        n2[0] = (0.0, 0.0, 5.0)
        r2 = grade_glb.grade_glb_bytes(
            _pack_glb([{"positions": p2, "normals": n2, "uv0": u2, "indices": idx2}]),
            self.briefs["b01_stepped_mounting_flange"],
        )
        self.assertFalse(r2["passed"])
        self.assertFalse(r2["checks"]["valid_normals"])

    def test_rejects_missing_emissive_extension_and_missing_uv1(self) -> None:
        # b04 without KHR_materials_emissive_strength or emissiveStrength <= 1.0
        base_p, base_n, base_u, base_i = _make_subdivided_box(-0.12, 0.12, 0.0, 0.08, -0.12, 0.12, div=3, uv_offset=(0.0, 0.0), uv_scale=0.30)
        cage_p, cage_n, cage_u, cage_i = _make_subdivided_box(-0.10, 0.10, 0.08, 0.34, -0.10, 0.10, div=3, uv_offset=(0.35, 0.0), uv_scale=0.30)
        hdl_p, hdl_n, hdl_u, hdl_i = _make_subdivided_box(-0.08, 0.08, 0.34, 0.42, -0.02, 0.02, div=3, uv_offset=(0.0, 0.35), uv_scale=0.30)
        r_ext = grade_glb.grade_glb_bytes(
            _pack_glb([
                {"name": "base", "positions": base_p, "normals": base_n, "uv0": base_u, "indices": base_i},
                {"name": "cage", "positions": cage_p, "normals": cage_n, "uv0": cage_u, "indices": cage_i},
                {"name": "handle", "positions": hdl_p, "normals": hdl_n, "uv0": hdl_u, "indices": hdl_i},
            ]),
            self.briefs["b04_articulated_lantern_prop"],
        )
        self.assertFalse(r_ext["passed"])
        self.assertFalse(r_ext["checks"]["extension_KHR_materials_emissive_strength"])
        self.assertFalse(r_ext["checks"]["emissive_strength_gt_one"])

        # b03 missing UV1 (TEXCOORD_1)
        left_p, left_n, left_u, left_i = _make_subdivided_box(-1.5, -0.85, 0.0, 2.3, -0.4, 0.4, div=3, uv_offset=(0.0, 0.0), uv_scale=0.30)
        right_p, right_n, right_u, right_i = _make_subdivided_box(0.85, 1.5, 0.0, 2.3, -0.4, 0.4, div=3, uv_offset=(0.35, 0.0), uv_scale=0.30)
        lintel_p, lintel_n, lintel_u, lintel_i = _make_subdivided_box(-1.5, 1.5, 2.3, 3.2, -0.4, 0.4, div=3, uv_offset=(0.0, 0.35), uv_scale=0.30)
        r_uv1 = grade_glb.grade_glb_bytes(
            _pack_glb(
                [
                    {"name": "jamb_l", "positions": left_p, "normals": left_n, "uv0": left_u, "indices": left_i},
                    {"name": "jamb_r", "positions": right_p, "normals": right_n, "uv0": right_u, "indices": right_i},
                    {"name": "lintel", "positions": lintel_p, "normals": lintel_n, "uv0": lintel_u, "indices": lintel_i},
                ],
                materials=[{
                    "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "metallicRoughnessTexture": {"index": 1}},
                    "normalTexture": {"index": 2},
                }],
                images_bytes=[_fake_png(), _fake_png(), _fake_png()],
            ),
            self.briefs["b03_dungeon_archway_module"],
        )
        self.assertFalse(r_uv1["passed"])
        self.assertFalse(r_uv1["checks"]["valid_uv1"])

    def test_rejects_open_boundary_and_non_manifold_edges(self) -> None:
        # Remove 1 triangle -> open boundary edges
        p, n, u, idx = _make_subdivided_box(-0.12, 0.12, 0.0, 0.06, -0.12, 0.12, div=4)
        r_open = grade_glb.grade_glb_bytes(
            _pack_glb([{"positions": p, "normals": n, "uv0": u, "indices": idx[:-3]}]),
            self.briefs["b01_stepped_mounting_flange"],
        )
        self.assertFalse(r_open["passed"])
        self.assertFalse(r_open["checks"]["watertight_manifold"])
        self.assertGreater(r_open["metrics"]["boundary_edges"], 0)

        # Duplicate 1 triangle -> non-manifold edges (count == 3)
        r_nm = grade_glb.grade_glb_bytes(
            _pack_glb([{"positions": p, "normals": n, "uv0": u, "indices": idx + idx[:3]}]),
            self.briefs["b01_stepped_mounting_flange"],
        )
        self.assertFalse(r_nm["passed"])
        self.assertFalse(r_nm["checks"]["watertight_manifold"])
        self.assertGreater(r_nm["metrics"]["non_manifold_edges"], 0)

    def test_rejects_overlapping_and_out_of_tile_uvs(self) -> None:
        p, n, u, idx = _make_subdivided_box(-0.12, 0.12, 0.0, 0.06, -0.12, 0.12, div=4, overlap_uv=True)
        r_ov = grade_glb.grade_glb_bytes(
            _pack_glb([{"positions": p, "normals": n, "uv0": u, "indices": idx}]),
            self.briefs["b01_stepped_mounting_flange"],
        )
        self.assertFalse(r_ov["passed"])
        self.assertFalse(r_ov["checks"]["valid_uv0"])
        self.assertGreater(r_ov["metrics"]["uv0_overlap_ratio"], 0.5)

        p2, n2, u2, idx2 = _make_subdivided_box(-0.12, 0.12, 0.0, 0.06, -0.12, 0.12, div=4)
        u2[0] = (1.5, 0.5)
        r_tile = grade_glb.grade_glb_bytes(
            _pack_glb([{"positions": p2, "normals": n2, "uv0": u2, "indices": idx2}]),
            self.briefs["b01_stepped_mounting_flange"],
        )
        self.assertFalse(r_tile["passed"])
        self.assertFalse(r_tile["checks"]["valid_uv0"])

    def test_rejects_blocked_archway_doorway_and_missing_textures(self) -> None:
        # Solid block spanning the whole archway seals the navigable doorway!
        p, n, u, idx = _make_subdivided_box(-1.5, 1.5, 0.0, 3.2, -0.4, 0.4, div=4, uv_scale=0.9)
        r = grade_glb.grade_glb_bytes(
            _pack_glb([{"positions": p, "normals": n, "uv0": u, "uv1": u, "indices": idx}]),
            self.briefs["b03_dungeon_archway_module"],
        )
        self.assertFalse(r["passed"])
        self.assertFalse(r["checks"]["clearance_navigable_doorway"])
        self.assertFalse(r["checks"]["embedded_images"])
        self.assertFalse(r["checks"]["material_texture_baseColorTexture"])

    def test_rejects_skinning_defects_and_cross_limb_bleed(self) -> None:
        brief = self.briefs["b06_biped_automaton_rig"]

        r_bleed = grade_glb.grade_glb_bytes(self._build_rigged_biped_glb(inject_bleed=True), brief)
        self.assertFalse(r_bleed["passed"])
        self.assertFalse(r_bleed["checks"]["zero_cross_limb_bleed"])
        self.assertAlmostEqual(r_bleed["metrics"]["max_cross_limb_weight"], 0.35, places=3)

        r_unnorm = grade_glb.grade_glb_bytes(self._build_rigged_biped_glb(bad_weight_sum=True), brief)
        self.assertFalse(r_unnorm["passed"])
        self.assertFalse(r_unnorm["checks"]["normalized_skin_weights"])

        r_joint = grade_glb.grade_glb_bytes(self._build_rigged_biped_glb(bad_joint_index=True), brief)
        self.assertFalse(r_joint["passed"])
        self.assertFalse(r_joint["checks"]["valid_skin"])

        r_clips = grade_glb.grade_glb_bytes(self._build_rigged_biped_glb(animations_count=1), brief)
        self.assertFalse(r_clips["passed"])
        self.assertFalse(r_clips["checks"]["animation_clips"])

    def test_cli_outputs_deterministic_json_scorecard(self) -> None:
        p, n, u, idx = _make_subdivided_box(-0.12, 0.12, 0.0, 0.06, -0.12, 0.12, div=4)
        glb_bytes = _pack_glb([{"positions": p, "normals": n, "uv0": u, "indices": idx}])
        with tempfile.TemporaryDirectory() as tmp:
            glb_path = Path(tmp) / "flange.glb"
            out_a = Path(tmp) / "score_a.json"
            out_b = Path(tmp) / "score_b.json"
            glb_path.write_bytes(glb_bytes)
            for out_p in (out_a, out_b):
                proc = subprocess.run(
                    [
                        sys.executable,
                        str(BENCH_DIR / "grade_glb.py"),
                        "--brief",
                        "b01_stepped_mounting_flange",
                        "--glb",
                        str(glb_path),
                        "--out",
                        str(out_p),
                    ],
                    capture_output=True,
                    text=True,
                    check=False,
                )
                self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertEqual(out_a.read_bytes(), out_b.read_bytes())
            parsed = json.loads(out_a.read_text(encoding="utf-8"))
            self.assertTrue(parsed["passed"])

    def test_quantized_micro_sliver_does_not_false_positive_non_manifold(self) -> None:
        """A watertight manifold mesh with a sub-0.1 mm sliver triangle must not double-count its edge."""
        p, n, u, idx = _make_subdivided_box(-0.12, 0.12, 0.0, 0.06, -0.12, 0.12, div=4)
        # Split the first triangle (a, b, c) along a 1e-6 m sliver near vertex a while preserving manifoldness
        a, b, c = idx[0], idx[1], idx[2]
        pa, pb = p[a], p[b]
        p_sliver = (pa[0] + (pb[0] - pa[0]) * 1e-6, pa[1] + (pb[1] - pa[1]) * 1e-6, pa[2] + (pb[2] - pa[2]) * 1e-6)
        s_idx = len(p)
        p.append(p_sliver)
        n.append(n[a])
        u.append(u[a])
        # Replace (a, b, c) with (a, s_idx, c) + (s_idx, b, c) and split the adjacent triangle sharing (a, b)
        idx[0:3] = [a, s_idx, c, s_idx, b, c]
        for t in range(6, len(idx), 3):
            tri = idx[t : t + 3]
            if {a, b}.issubset(tri):
                other = next(v for v in tri if v not in (a, b))
                idx[t : t + 3] = [b, s_idx, other, s_idx, a, other]
                break
        glb_bytes = _pack_glb([{"positions": p, "normals": n, "uv0": u, "indices": idx}])
        res = grade_glb.grade_glb_bytes(glb_bytes, self.briefs["b01_stepped_mounting_flange"])
        self.assertTrue(res["checks"]["watertight_manifold"], res["failures"])
        self.assertEqual(res["metrics"]["non_manifold_edges"], 0)

    def test_perceptual_silhouette_contrast_and_proportion_checks(self) -> None:
        """Perceptual grading passes a distinct crossguard broadsword and rejects a plain box decoy."""
        brief = self.briefs["b09_runed_broadsword_weapon"]
        # Distinct sword: narrow blade + wide crossguard + pommel + 2 high-contrast materials
        blade_p, blade_n, blade_u, blade_i = _make_subdivided_box(
            -0.035, 0.035, 0.25, 1.15, -0.02, 0.02, div=3, uv_offset=(0.0, 0.0), uv_scale=0.30
        )
        guard_p, guard_n, guard_u, guard_i = _make_subdivided_box(
            -0.14, 0.14, 0.20, 0.25, -0.03, 0.03, div=3, uv_offset=(0.35, 0.0), uv_scale=0.30
        )
        grip_p, grip_n, grip_u, grip_i = _make_subdivided_box(
            -0.022, 0.022, 0.0, 0.20, -0.022, 0.022, div=3, uv_offset=(0.0, 0.35), uv_scale=0.30
        )
        sword_mats = [
            {"pbrMetallicRoughness": {"baseColorFactor": [0.88, 0.90, 0.94, 1.0]}},
            {"pbrMetallicRoughness": {"baseColorFactor": [0.18, 0.12, 0.08, 1.0]}},
        ]
        sword_glb = _pack_glb(
            [
                {"name": "blade", "positions": blade_p, "normals": blade_n, "uv0": blade_u, "indices": blade_i, "material": 0},
                {"name": "guard", "positions": guard_p, "normals": guard_n, "uv0": guard_u, "indices": guard_i, "material": 0},
                {"name": "grip", "positions": grip_p, "normals": grip_n, "uv0": grip_u, "indices": grip_i, "material": 1},
            ],
            materials=sword_mats,
        )
        good_res = grade_glb.grade_glb_bytes(sword_glb, brief)
        self.assertTrue(good_res["passed"], good_res["failures"])
        self.assertGreater(good_res["metrics"]["perceptual"]["silhouette_complexity"], 1.65)

        # Plain rectangular box with matching extents lacks sword silhouette complexity & material variety
        box_p, box_n, box_u, box_i = _make_subdivided_box(-0.14, 0.14, 0.0, 1.15, -0.03, 0.03, div=4)
        box_glb = _pack_glb(
            [{"positions": box_p, "normals": box_n, "uv0": box_u, "indices": box_i}],
            materials=[sword_mats[0]],
        )
        bad_res = grade_glb.grade_glb_bytes(box_glb, brief)
        self.assertFalse(bad_res["passed"])
        self.assertFalse(bad_res["checks"]["perceptual_silhouette_complexity"])
        self.assertFalse(bad_res["checks"]["min_materials"])
        self.assertLess(
            bad_res["metrics"]["perceptual"]["silhouette_complexity"],
            good_res["metrics"]["perceptual"]["silhouette_complexity"],
        )


if __name__ == "__main__":
    unittest.main()
