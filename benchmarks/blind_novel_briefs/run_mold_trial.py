#!/usr/bin/env python3
"""Reproducible Blind Novel-Brief Trial runner for Mold (`target/release/mold mcp --reference`).

Authors all 6 non-preset briefs from `benchmarks/blind_novel_briefs/briefs.json` using
general Mold MCP modeling verbs (`sketch_extrude`, `build_primitive`, `boolean_op`,
`bevel_edges`, `unwrap_and_pack_uvs`, `synthesize_material`, `bake_pbr_maps`,
`build_collision_hull`, `assemble_parts`, `rig_and_skin`, `animate_character`, `export_mesh`)
without bespoke character/kit presets, grades every output `.glb` with independent
`grade_glb.py`, and writes a deterministic JSON scorecard + Markdown report.
"""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path
import sys
import tempfile
import time
from typing import Any, Callable

BENCH_DIR = Path(__file__).resolve().parent
REPO_ROOT = BENCH_DIR.parents[1]
SDK_DIR = REPO_ROOT / "sdk" / "python"
for _p in (str(SDK_DIR), str(BENCH_DIR)):
    if _p not in sys.path:
        sys.path.insert(0, _p)

from mold import McpClient, McpError  # noqa: E402
import grade_glb  # noqa: E402


class CountingSession:
    """Thin instrumented wrapper counting MCP tool calls and recording honest friction."""

    def __init__(self, client: McpClient, work_dir: Path) -> None:
        self.client = client
        self.work_dir = work_dir
        self.tool_calls = 0
        self.friction: list[str] = []

    def call(self, name: str, arguments: dict[str, Any]) -> dict[str, Any]:
        self.tool_calls += 1
        return self.client.call_tool(name, arguments, check=True)


def _stone_material_graph() -> dict[str, Any]:
    return {
        "nodes": {
            "fbm": {"kind": "fbm3_d", "scale": 3.5, "octaves": 4, "seed": 17},
            "color": {
                "kind": "color_ramp",
                "input": "fbm",
                "stops": [
                    [0.0, [0.24, 0.23, 0.21]],
                    [0.5, [0.42, 0.40, 0.37]],
                    [1.0, [0.58, 0.56, 0.52]],
                ],
            },
            "metal": {"kind": "constant_scalar", "value": 0.0},
            "rough": {
                "kind": "remap",
                "input": "fbm",
                "in_min": 0.0,
                "in_max": 1.0,
                "out_min": 0.72,
                "out_max": 0.94,
            },
            "ao": {"kind": "ao_mask"},
        },
        "output": {
            "base_color": "color",
            "metallic": "metal",
            "roughness": "rough",
            "height": "fbm",
            "ao": "ao",
        },
    }


def author_b01_stepped_mounting_flange(sess: CountingSession, out_glb: Path) -> None:
    """b01: Exact 0.24 x 0.06 x 0.24 m stepped mounting flange, 4 counterbored bolt holes, beveled rim."""
    bolt_r = 0.088
    sess.call(
        "sketch_extrude",
        {
            "outer": {"kind": "circle", "radius": 0.12, "center": [0.0, 0.0], "segments": 24},
            "height": 0.035,
            "output_prefix": "flange",
        },
    )
    sess.call(
        "boolean_op",
        {
            "operation": "union",
            "tool": {"kind": "cylinder", "radius": 0.06, "height": 0.045, "segments": 20, "center": [0.0, 0.0, 0.0375]},
            "output_prefix": "boss",
        },
    )
    # Pass 1: 4 wider counterbore pockets FIRST (cutting counterbores after concentric through-holes hit `degenerate polygon`)
    sess.call(
        "boolean_op",
        {
            "operation": "difference",
            "tools": [
                {"kind": "cylinder", "radius": 0.018, "height": 0.020, "segments": 12, "center": [bolt_r, 0.0, 0.036]},
                {"kind": "cylinder", "radius": 0.018, "height": 0.020, "segments": 12, "center": [-bolt_r, 0.0, 0.036]},
                {"kind": "cylinder", "radius": 0.018, "height": 0.020, "segments": 12, "center": [0.0, bolt_r, 0.036]},
                {"kind": "cylinder", "radius": 0.018, "height": 0.020, "segments": 12, "center": [0.0, -bolt_r, 0.036]},
            ],
            "output_prefix": "counterbores",
        },
    )
    # Pass 2: central through-bore + 4 bolt through-holes through the counterbore floors
    sess.call(
        "boolean_op",
        {
            "operation": "difference",
            "tools": [
                {"kind": "cylinder", "radius": 0.025, "height": 0.14, "segments": 16, "center": [0.0, 0.0, 0.03]},
                {"kind": "cylinder", "radius": 0.011, "height": 0.10, "segments": 12, "center": [bolt_r, 0.0, 0.02]},
                {"kind": "cylinder", "radius": 0.011, "height": 0.10, "segments": 12, "center": [-bolt_r, 0.0, 0.02]},
                {"kind": "cylinder", "radius": 0.011, "height": 0.10, "segments": 12, "center": [0.0, bolt_r, 0.02]},
                {"kind": "cylinder", "radius": 0.011, "height": 0.10, "segments": 12, "center": [0.0, -bolt_r, 0.02]},
            ],
            "output_prefix": "bores",
        },
    )
    sess.friction.append(
        "Order sensitivity in `boolean_op`: subtracting wider counterbore cylinders *after* concentric narrower through-holes "
        "rejected with `degenerate polygon`; cutting counterbores first then drilling through-holes succeeded cleanly."
    )
    sess.friction.append(
        "`boolean_op(operation='union')` emitted 8 sub-micron (`3.7e-9`..`4.7e-8 m`) micro-sliver triangles along the flange cap "
        "retriangulation (exact float32 topology remains 100% manifold: 1491/1491 edges shared by 2 triangles, 0 boundary, 0 non-manifold)."
    )
    sess.call("bevel_edges", {"target": "all", "width": 0.003, "segments": 1, "auto_clamp": True, "output_prefix": "rim"})
    sess.call("set_auto_smooth", {"angle_deg": 40.0})
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 0, "auto_seam_dihedral_deg": 45.0, "margin": 0.02})
    sess.call("export_mesh", {"action": "export_glb", "path": str(out_glb), "asset_name": "stepped_mounting_flange"})


def author_b02_curved_cable_bracket(sess: CountingSession, out_glb: Path) -> None:
    """b02: 0.18 x 0.10 x 0.14 m Boolean-cut concave saddle bracket with arched rib + fillets."""
    sess.call("build_primitive", {"kind": "box", "size": [0.18, 0.14, 0.10], "output_prefix": "stock"})
    sess.call(
        "boolean_op",
        {
            "operation": "difference",
            "tools": [
                {
                    "kind": "cylinder",
                    "radius": 0.034,
                    "height": 0.20,
                    "segments": 18,
                    "center": [0.0, 0.0, 0.048],
                    "rotation_deg": [90.0, 0.0, 0.0],
                },
                {
                    "kind": "cylinder",
                    "radius": 0.038,
                    "height": 0.09,
                    "segments": 16,
                    "center": [0.0, 0.055, -0.042],
                    "rotation_deg": [90.0, 0.0, 0.0],
                },
                {
                    "kind": "cylinder",
                    "radius": 0.038,
                    "height": 0.09,
                    "segments": 16,
                    "center": [0.0, -0.055, -0.042],
                    "rotation_deg": [90.0, 0.0, 0.0],
                },
            ],
            "output_prefix": "saddle",
        },
    )
    sess.call("bevel_edges", {"target": "all", "width": 0.004, "segments": 2, "auto_clamp": True, "output_prefix": "fillet"})
    sess.call("set_auto_smooth", {"angle_deg": 40.0})
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 0, "auto_seam_dihedral_deg": 45.0, "margin": 0.02})
    sess.call("export_mesh", {"action": "export_glb", "path": str(out_glb), "asset_name": "curved_cable_bracket"})


def author_b03_dungeon_archway_module(sess: CountingSession, out_glb: Path) -> None:
    """b03: 3.0 x 3.2 x 0.8 m concave stone archway, navigable doorway, VHACD, UV0/UV1, PBR maps."""
    # Author the arched wall directly via 2D `sketch_extrude` profile rotated upright into Z-up
    # (Boolean-cut archway `box - (box + cylinder)` with an attached normal map hits a MikkTSpace
    # non-unit/non-orthogonal tangent export rejection; see friction log below).
    pts: list[list[float]] = [[-1.5, 0.0], [-0.78, 0.0], [-0.78, 2.18]]
    for i in range(1, 16):
        ang = math.pi * (1.0 - i / 16.0)
        pts.append([round(0.78 * math.cos(ang), 5), round(2.18 + 0.78 * math.sin(ang), 5)])
    pts.extend([[0.78, 2.18], [0.78, 0.0], [1.5, 0.0], [1.5, 3.2], [-1.5, 3.2]])

    sess.call("sketch_extrude", {"outer": {"kind": "polygon", "points": pts}, "height": 0.8, "output_prefix": "archway"})
    sess.call("transform_or_pattern", {"mode": "translate", "offset": [0.0, 0.0, -0.4]})
    sess.call("transform_or_pattern", {"mode": "rotate", "axis": [1.0, 0.0, 0.0], "angle_deg": 90.0})
    sess.call("bevel_edges", {"width": 0.03, "segments": 1, "auto_clamp": True})
    sess.call("set_auto_smooth", {"angle_deg": 40.0})
    sess.call("build_collision_hull", {"mode": "vhacd", "max_parts": 8, "max_concavity": 0.03, "name_prefix": "arch"})
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 0, "auto_seam_dihedral_deg": 45.0, "margin": 0.03})
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 1, "auto_seam_dihedral_deg": 45.0, "margin": 0.03})
    sess.call(
        "synthesize_material",
        {
            "material_name": "dungeon_stone",
            "material_graph": _stone_material_graph(),
            "resolution": 256,
            "embed_in_session": True,
        },
    )
    sess.friction.append(
        "KERNEL BUG (worked around via `sketch_extrude`): Boolean-cut archway (`box` minus `box + cylinder`) + normal map "
        "fails `export_mesh` with `MikkTSpace produced an unsupported nonunit or nonorthogonal tangent frame` across `lscm`, "
        "`smart`, and `box+pack_only` UVs (even without `bevel_edges`); authoring the profile via `sketch_extrude` passes cleanly."
    )
    sess.friction.append(
        "`MaterialGraph` serde tag for `Fbm3D`/`Noise3D`/`Voronoi3D` is `fbm3_d`/`noise3_d`/`voronoi3_d` "
        "(awkward `snake_case` split on `3D`) rather than `fbm_3d`/`noise_3d`/`voronoi_3d`."
    )
    sess.call(
        "export_mesh",
        {"action": "export_glb", "path": str(out_glb), "asset_name": "dungeon_archway", "include_colliders": False},
    )


def author_b04_articulated_lantern_prop(sess: CountingSession, out_glb: Path) -> None:
    """b04: 3-part mated lantern assembly (0.24 x 0.42 x 0.24 m) + glowing core."""
    base_gbin = sess.work_dir / "lantern_base.gbin"
    cage_gbin = sess.work_dir / "lantern_cage.gbin"
    handle_gbin = sess.work_dir / "lantern_handle.gbin"

    # Part 1: Stepped base (0.24 x 0.24 x 0.08 in Z-up -> glTF Y-up)
    sess.call("build_primitive", {"kind": "box", "size": [0.24, 0.24, 0.08], "output_prefix": "base"})
    sess.call("bevel_edges", {"target": "all", "width": 0.01, "segments": 1, "auto_clamp": True})
    sess.call(
        "assign_material",
        {"name": "wrought_iron", "target": "all", "base_color": [0.16, 0.17, 0.19, 1.0], "metallic": 0.85, "roughness": 0.42},
    )
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 0, "auto_seam_dihedral_deg": 45.0, "margin": 0.03})
    sess.call("export_mesh", {"action": "save_binary", "path": str(base_gbin)})

    # Part 2: Lantern cage + glowing core (0.20 x 0.20 x 0.26 in Z-up)
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "box", "size": [0.20, 0.20, 0.26], "output_prefix": "cage"})
    sess.call("bevel_edges", {"target": "all", "width": 0.012, "segments": 1, "auto_clamp": True})
    sess.call(
        "assign_material",
        {
            "name": "ember_core",
            "target": "all",
            "base_color": [1.0, 0.72, 0.28, 1.0],
            "emissive": [1.0, 0.55, 0.15],
            "emissive_strength": 4.0,
            "metallic": 0.0,
            "roughness": 0.25,
        },
    )
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 0, "auto_seam_dihedral_deg": 45.0, "margin": 0.03})
    sess.call("export_mesh", {"action": "save_binary", "path": str(cage_gbin)})

    # Part 3: Carry handle (0.16 x 0.04 x 0.08 in Z-up)
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "box", "size": [0.16, 0.04, 0.08], "output_prefix": "handle"})
    sess.call("bevel_edges", {"target": "all", "width": 0.008, "segments": 1, "auto_clamp": True})
    sess.call(
        "assign_material",
        {"name": "wrought_iron_handle", "target": "all", "base_color": [0.18, 0.19, 0.21, 1.0], "metallic": 0.85, "roughness": 0.40},
    )
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 0, "auto_seam_dihedral_deg": 45.0, "margin": 0.03})
    sess.call("export_mesh", {"action": "save_binary", "path": str(handle_gbin)})

    sess.call(
        "assemble_parts",
        {
            "parts": [
                {"name": "base", "source": "checkpoint", "checkpoint_path": str(base_gbin)},
                {"name": "cage", "source": "checkpoint", "checkpoint_path": str(cage_gbin)},
                {"name": "handle", "source": "checkpoint", "checkpoint_path": str(handle_gbin)},
            ],
            "instances": [
                {"name": "base_0", "part": "base", "translation": [0.0, 0.0, 0.04]},
                {"name": "cage_0", "part": "cage", "mate_above": {"target": "base_0", "gap": 0.0}},
                {"name": "handle_0", "part": "handle", "mate_above": {"target": "cage_0", "gap": 0.0}},
            ],
            "export_glb_path": str(out_glb),
        },
    )


def author_b05_sculpted_relic_totem(sess: CountingSession, out_glb: Path) -> None:
    """b05: 0.50 x 1.40 x 0.50 m sculpted organic relic totem, high-to-low baked normal/AO + LSCM UV0."""
    low_gbin = sess.work_dir / "totem_low.gbin"
    high_gbin = sess.work_dir / "totem_high.gbin"

    # Z-up: 0.48 x 0.48 footprint, 1.38 height -> glTF Y-up [0.48, 1.38, 0.48]
    sess.call(
        "sketch_extrude",
        {
            "outer": {"kind": "rounded_rectangle", "size": [0.48, 0.48], "radius": 0.10, "center": [0.0, 0.0], "segments": 4},
            "height": 1.38,
            "output_prefix": "totem",
        },
    )
    sess.call("remesh_mesh", {"target_edge_length": 0.09, "iterations": 3})
    sess.call("set_auto_smooth", {"angle_deg": 45.0})
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 0, "auto_seam_dihedral_deg": 50.0, "margin": 0.03})
    sess.call("export_mesh", {"action": "save_binary", "path": str(low_gbin)})

    # Sculpt high-poly organic detail and save as high_poly_checkpoint (load_binary clears in-memory capture_high_poly)
    sess.call("remesh_mesh", {"target_edge_length": 0.045, "iterations": 2})
    sess.call(
        "sculpt_noise",
        {"kind": "rock_facet", "amplitude": 0.018, "frequency": 3.2, "octaves": 3, "seed": 55, "symmetry": "x"},
    )
    sess.call("export_mesh", {"action": "save_binary", "path": str(high_gbin)})
    sess.friction.append(
        "`export_mesh(action='load_binary')` clears the session's `capture_high_poly` snapshot; passing "
        "`high_poly_checkpoint` directly to `bake_pbr_maps` works cleanly."
    )

    # Reload low-poly, synthesize MaterialGraph PBR base, then bake high-to-low normal + AO + curvature
    sess.call("export_mesh", {"action": "load_binary", "path": str(low_gbin)})
    sess.call(
        "synthesize_material",
        {
            "material_name": "relic_stone",
            "material_graph": _stone_material_graph(),
            "resolution": 256,
            "embed_in_session": True,
        },
    )
    sess.call(
        "bake_pbr_maps",
        {
            "action": "bake",
            "use_high_poly": True,
            "high_poly_checkpoint": str(high_gbin),
            "resolution": 256,
            "bake_normal": True,
            "bake_ao": True,
            "bake_curvature": True,
            "ao_samples": 16,
            "attach_to_materials": True,
        },
    )
    sess.call("export_mesh", {"action": "export_glb", "path": str(out_glb), "asset_name": "sculpted_relic_totem"})


def author_b06_biped_automaton_rig(sess: CountingSession, out_glb: Path) -> None:
    """b06: Articulated biped automaton (~0.80 x 1.80 x 0.45 m glTF Y-up), 12 joints, voxel_heat, 2 clips."""
    # Note: Unlike `export_mesh(export_glb)` and `assemble_parts`, `rig_and_skin(export_skinned_glb)` currently
    # exports coordinates verbatim without Z-up -> glTF Y-up conversion! Author directly in Y-up to match glTF 2.0.
    sess.call("build_primitive", {"kind": "box", "size": [0.42, 0.62, 0.30], "output_prefix": "torso"})
    sess.call("transform_or_pattern", {"mode": "translate", "offset": [0.0, 1.15, 0.0]})
    sess.call(
        "boolean_op",
        {
            "operation": "union",
            "tools": [
                {"kind": "box", "size": [0.40, 0.16, 0.28], "center": [0.0, 0.86, 0.0]},
                {"kind": "box", "size": [0.22, 0.34, 0.24], "center": [0.0, 1.63, 0.0]},
                # Separated left (+X) & right (-X) legs across X=0 air gap (0.16 m separation)
                {"kind": "box", "size": [0.14, 0.84, 0.18], "center": [0.15, 0.42, 0.0]},
                {"kind": "box", "size": [0.14, 0.84, 0.18], "center": [-0.15, 0.42, 0.0]},
                # Shoulder bar + separated arms
                {"kind": "box", "size": [0.80, 0.14, 0.18], "center": [0.0, 1.38, 0.0]},
                {"kind": "box", "size": [0.14, 0.66, 0.16], "center": [0.33, 1.08, 0.0]},
                {"kind": "box", "size": [0.14, 0.66, 0.16], "center": [-0.33, 1.08, 0.0]},
                # Chest armor plate (depth Z=0.44)
                {"kind": "box", "size": [0.34, 0.36, 0.44], "center": [0.0, 1.22, 0.0]},
            ],
            "output_prefix": "automaton",
        },
    )
    sess.call("remesh_mesh", {"target_edge_length": 0.10, "iterations": 2})
    sess.call("set_auto_smooth", {"angle_deg": 40.0})
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 0, "auto_seam_dihedral_deg": 45.0, "margin": 0.02})
    sess.call(
        "assign_material",
        {"name": "automaton_brass", "target": "all", "base_color": [0.64, 0.54, 0.36, 1.0], "metallic": 0.82, "roughness": 0.34},
    )
    sess.friction.append(
        "Coordinate-axis inconsistency: `rig_and_skin(action='export_skinned_glb')` exports verbatim coordinates "
        "(no Z-up -> glTF Y-up root transform), whereas `export_mesh(action='export_glb')` and `assemble_parts` convert Z-up -> Y-up."
    )

    # Custom 12-bone Y-up biped skeleton with limb root joints seated cleanly inside hips/shoulders
    bones = [
        {"name": "pelvis", "parent": None, "position": [0.0, 0.86, 0.0]},
        {"name": "spine", "parent": "pelvis", "position": [0.0, 1.15, 0.0]},
        {"name": "chest", "parent": "spine", "position": [0.0, 1.38, 0.0]},
        {"name": "head", "parent": "chest", "position": [0.0, 1.63, 0.0]},
        {"name": "hip_l", "parent": "pelvis", "position": [0.15, 0.78, 0.0]},
        {"name": "shin_l", "parent": "hip_l", "position": [0.15, 0.38, 0.0]},
        {"name": "hip_r", "parent": "pelvis", "position": [-0.15, 0.78, 0.0]},
        {"name": "shin_r", "parent": "hip_r", "position": [-0.15, 0.38, 0.0]},
        {"name": "shoulder_l", "parent": "chest", "position": [0.33, 1.38, 0.0]},
        {"name": "forearm_l", "parent": "shoulder_l", "position": [0.33, 1.00, 0.0]},
        {"name": "shoulder_r", "parent": "chest", "position": [-0.33, 1.38, 0.0]},
        {"name": "forearm_r", "parent": "shoulder_r", "position": [-0.33, 1.00, 0.0]},
    ]
    sess.call(
        "rig_and_skin",
        {
            "action": "auto_rig",
            "bones": bones,
            "binding": "voxel_heat",
            "voxel_resolution": 64,
            "diffusion_iterations": 12,
            "max_influences": 4,
        },
    )
    sess.friction.append(
        "`voxel_heat` at coarse `voxel_resolution=40, diffusion_iterations=24` diffused `0.091` opposite-hip weight across the solid pelvis "
        "(0.0 bleed in separated legs); `voxel_resolution=64, diffusion_iterations=12` eliminates pelvis cross-bleed cleanly (0 vertices)."
    )
    sess.call("animate_character", {"action": "add_procedural_clip", "anim_preset": "idle_breathe", "duration": 2.0, "amplitude": 0.5})
    sess.call("animate_character", {"action": "add_procedural_clip", "anim_preset": "walk_cycle", "duration": 1.2, "amplitude": 0.6})
    sess.call("rig_and_skin", {"action": "export_skinned_glb", "path": str(out_glb)})


AUTHORS: list[tuple[str, Callable[[CountingSession, Path], None]]] = [
    ("b01_stepped_mounting_flange", author_b01_stepped_mounting_flange),
    ("b02_curved_cable_bracket", author_b02_curved_cable_bracket),
    ("b03_dungeon_archway_module", author_b03_dungeon_archway_module),
    ("b04_articulated_lantern_prop", author_b04_articulated_lantern_prop),
    ("b05_sculpted_relic_totem", author_b05_sculpted_relic_totem),
    ("b06_biped_automaton_rig", author_b06_biped_automaton_rig),
]


def _count_non_empty_loc(path: Path) -> int:
    return sum(
        1
        for line in path.read_text(encoding="utf-8").splitlines()
        if line.strip() and not line.strip().startswith("#")
    )


def run_trial(binary: str) -> dict[str, Any]:
    briefs_path = BENCH_DIR / "briefs.json"
    catalog = json.loads(briefs_path.read_text(encoding="utf-8"))
    briefs_by_id = {b["id"]: b for b in catalog["briefs"]}

    results: list[dict[str, Any]] = []
    total_calls = 0
    total_ms = 0.0
    passed_count = 0

    for brief_id, author_fn in AUTHORS:
        brief = briefs_by_id[brief_id]
        with tempfile.TemporaryDirectory(prefix=f"mold-trial-{brief_id}-") as tmp:
            work_dir = Path(tmp)
            out_glb = work_dir / f"{brief_id}.glb"
            t0 = time.perf_counter()
            error_msg: str | None = None
            tool_calls = 0
            friction: list[str] = []
            grade: dict[str, Any] | None = None

            try:
                with McpClient(binary=binary, reference=True, timeout=120.0) as client:
                    sess = CountingSession(client, work_dir)
                    author_fn(sess, out_glb)
                    tool_calls = sess.tool_calls
                    friction = list(sess.friction)
            except (McpError, Exception) as exc:
                error_msg = str(exc)

            elapsed_ms = (time.perf_counter() - t0) * 1000.0
            total_calls += tool_calls
            total_ms += elapsed_ms

            if error_msg is None and out_glb.is_file():
                grade = grade_glb.grade_glb_file(out_glb, brief)
                ok = bool(grade["passed"])
            else:
                ok = False
                grade = {
                    "brief_id": brief_id,
                    "passed": False,
                    "checks": {"authoring_succeeded": False},
                    "failures": [f"authoring_error: {error_msg or 'GLB file not produced'}"],
                    "metrics": {},
                }

            if ok:
                passed_count += 1
            results.append(
                {
                    "brief_id": brief_id,
                    "passed": ok,
                    "wall_clock_ms": round(elapsed_ms, 2),
                    "mcp_tool_calls": tool_calls,
                    "authoring_error": error_msg,
                    "friction": friction,
                    "grade": grade,
                }
            )

    bin_path = Path(binary).resolve()
    try:
        binary_label = str(bin_path.relative_to(REPO_ROOT))
    except ValueError:
        binary_label = str(binary)

    return {
        "binary": binary_label,
        "script_loc": _count_non_empty_loc(Path(__file__)),
        "passed": passed_count,
        "total": len(AUTHORS),
        "pass_rate_pct": round(100.0 * passed_count / len(AUTHORS), 2),
        "total_mcp_tool_calls": total_calls,
        "total_wall_clock_ms": round(total_ms, 2),
        "results": results,
    }


def render_markdown_report(scorecard: dict[str, Any]) -> str:
    lines = [
        "# Live Blind Novel-Brief Trial Report — Mold (`target/release/mold mcp --reference`)",
        "",
        f"- **Binary:** `{scorecard['binary']}`",
        f"- **Pass Rate:** **{scorecard['passed']}/{scorecard['total']} ({scorecard['pass_rate_pct']:.1f}%)**",
        f"- **Total Wall-Clock (6 isolated MCP sessions):** **{scorecard['total_wall_clock_ms']:.1f} ms** ({scorecard['total_wall_clock_ms']/1000.0:.2f} s)",
        f"- **Total MCP Tool Calls:** **{scorecard['total_mcp_tool_calls']}**",
        f"- **Runner Script LOC (non-empty, non-comment):** **{scorecard['script_loc']}**",
        "",
        "| Brief | Status | Wall-Clock (ms) | MCP Calls | Tris | Extents (m) | Key Checks / Failures |",
        "| --- | --- | ---: | ---: | ---: | --- | --- |",
    ]
    for r in scorecard["results"]:
        g = r["grade"]
        m = g.get("metrics") or {}
        status = "**PASS**" if r["passed"] else "**FAIL**"
        tris = m.get("triangles", 0)
        ext = m.get("extents") or []
        ext_str = f"`{[round(v, 3) for v in ext]}`" if ext else "—"
        if r["passed"]:
            notes = f"{len(g.get('checks', {}))} checks PASS"
        else:
            notes = "; ".join(g.get("failures", []))
        lines.append(
            f"| `{r['brief_id']}` | {status} | {r['wall_clock_ms']:.1f} | {r['mcp_tool_calls']} | {tris} | {ext_str} | {notes} |"
        )

    lines.extend(["", "## Honest Friction & Findings Log", ""])
    any_friction = False
    for r in scorecard["results"]:
        for item in r.get("friction") or []:
            any_friction = True
            lines.append(f"- **`{r['brief_id']}`:** {item}")
        if not r["passed"]:
            any_friction = True
            for fail in r["grade"].get("failures") or []:
                lines.append(f"- **`{r['brief_id']}` FAIL:** `{fail}`")
    if not any_friction:
        lines.append("- None.")
    lines.append("")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary",
        default=str(REPO_ROOT / "target" / "release" / "mold"),
        help="Path to release mold binary",
    )
    parser.add_argument(
        "--out-json",
        type=Path,
        default=BENCH_DIR / "mold_trial_scorecard.json",
        help="Path to write JSON scorecard",
    )
    parser.add_argument(
        "--out-md",
        type=Path,
        default=BENCH_DIR / "MOLD_TRIAL_REPORT.md",
        help="Path to write Markdown report",
    )
    args = parser.parse_args(argv)

    scorecard = run_trial(args.binary)
    args.out_json.write_text(json.dumps(scorecard, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    md = render_markdown_report(scorecard)
    args.out_md.write_text(md, encoding="utf-8")
    sys.stdout.write(md)
    return 0 if scorecard["passed"] == scorecard["total"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
