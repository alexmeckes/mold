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


def _save_part_checkpoint(
    sess: CountingSession,
    path: Path,
    mat_name: str,
    base_color: list[float],
    *,
    metallic: float = 0.2,
    roughness: float = 0.6,
    emissive: list[float] | None = None,
    emissive_strength: float | None = None,
    synth_preset: str | None = None,
    uv_mode: str = "lscm",
) -> None:
    """Unwrap UV0, assign PBR material (or synthesize PBR maps), and save a GEOMBIN1 checkpoint."""
    sess.call("set_auto_smooth", {"angle_deg": 40.0})
    sess.call("unwrap_and_pack_uvs", {"mode": uv_mode, "channel": 0, "auto_seam_dihedral_deg": 45.0, "margin": 0.03})
    if synth_preset is not None:
        sess.call(
            "synthesize_material",
            {
                "preset": synth_preset,
                "material_name": mat_name,
                "resolution": 128,
                "auto_unwrap": False,
                "embed_in_session": True,
            },
        )
    else:
        mat_args: dict[str, Any] = {
            "name": mat_name,
            "target": "all",
            "base_color": base_color,
            "metallic": metallic,
            "roughness": roughness,
        }
        if emissive is not None:
            mat_args["emissive"] = emissive
        if emissive_strength is not None:
            mat_args["emissive_strength"] = emissive_strength
        sess.call("assign_material", mat_args)
    sess.call("export_mesh", {"action": "save_binary", "path": str(path)})


def author_b07_armored_paladin_character(sess: CountingSession, out_glb: Path) -> None:
    """b07: Rigged armored paladin (~0.95 x 1.90 x 0.55 m Y-up), 17 joints, 2 materials, PBR maps, 2 clips."""
    sess.call("build_primitive", {"kind": "box", "size": [0.44, 0.56, 0.34], "output_prefix": "torso"})
    sess.call("transform_or_pattern", {"mode": "translate", "offset": [0.0, 1.18, 0.0]})
    sess.call(
        "boolean_op",
        {
            "operation": "union",
            "tools": [
                {"kind": "box", "size": [0.42, 0.18, 0.30], "center": [0.0, 0.88, 0.0]},
                {"kind": "box", "size": [0.24, 0.34, 0.26], "center": [0.0, 1.72, 0.0]},
                # Sculpted breastplate bulge (depth Z=0.52)
                {"kind": "box", "size": [0.38, 0.38, 0.52], "center": [0.0, 1.24, 0.0]},
                # Layered wide shoulder pauldrons (X span = 0.96 m)
                {"kind": "box", "size": [0.96, 0.16, 0.28], "center": [0.0, 1.44, 0.0]},
                {"kind": "box", "size": [0.28, 0.20, 0.34], "center": [0.34, 1.48, 0.0]},
                {"kind": "box", "size": [0.28, 0.20, 0.34], "center": [-0.34, 1.48, 0.0]},
                # Separated armored arms
                {"kind": "box", "size": [0.15, 0.68, 0.18], "center": [0.37, 1.08, 0.0]},
                {"kind": "box", "size": [0.15, 0.68, 0.18], "center": [-0.37, 1.08, 0.0]},
                # Separated armored greaves/legs across clean X=0 sagittal gap
                {"kind": "box", "size": [0.16, 0.86, 0.22], "center": [0.16, 0.43, 0.0]},
                {"kind": "box", "size": [0.16, 0.86, 0.22], "center": [-0.16, 0.43, 0.0]},
            ],
            "output_prefix": "paladin",
        },
    )
    sess.call("remesh_mesh", {"target_edge_length": 0.09, "iterations": 2})
    sess.call("set_auto_smooth", {"angle_deg": 40.0})
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 0, "auto_seam_dihedral_deg": 45.0, "margin": 0.02})
    sess.call(
        "synthesize_material",
        {
            "preset": "brushed_metal",
            "material_name": "paladin_steel",
            "resolution": 128,
            "auto_unwrap": False,
            "embed_in_session": True,
        },
    )
    # Assign dark contrast under-tunic material on front-facing/vertical subset for 2-material value contrast
    sess.call("select_geometry", {"name": "armor_trim", "normal": [0.0, 1.0, 0.0], "min_dot": 0.6})
    sess.call(
        "assign_material",
        {
            "target": "$armor_trim",
            "name": "gilded_crest",
            "base_color": [0.90, 0.76, 0.34, 1.0],
            "metallic": 0.90,
            "roughness": 0.25,
        },
    )
    bones = [
        {"name": "pelvis", "parent": None, "position": [0.0, 0.88, 0.0]},
        {"name": "spine", "parent": "pelvis", "position": [0.0, 1.12, 0.0]},
        {"name": "chest", "parent": "spine", "position": [0.0, 1.38, 0.0]},
        {"name": "neck", "parent": "chest", "position": [0.0, 1.54, 0.0]},
        {"name": "head", "parent": "neck", "position": [0.0, 1.72, 0.0]},
        {"name": "clavicle_l", "parent": "chest", "position": [0.16, 1.44, 0.0]},
        {"name": "arm_l", "parent": "clavicle_l", "position": [0.35, 1.42, 0.0]},
        {"name": "forearm_l", "parent": "arm_l", "position": [0.37, 1.12, 0.0]},
        {"name": "hand_l", "parent": "forearm_l", "position": [0.37, 0.80, 0.0]},
        {"name": "clavicle_r", "parent": "chest", "position": [-0.16, 1.44, 0.0]},
        {"name": "arm_r", "parent": "clavicle_r", "position": [-0.35, 1.42, 0.0]},
        {"name": "forearm_r", "parent": "arm_r", "position": [-0.37, 1.12, 0.0]},
        {"name": "hand_r", "parent": "forearm_r", "position": [-0.37, 0.80, 0.0]},
        {"name": "leg_l", "parent": "pelvis", "position": [0.16, 0.78, 0.0]},
        {"name": "shin_l", "parent": "leg_l", "position": [0.16, 0.38, 0.0]},
        {"name": "leg_r", "parent": "pelvis", "position": [-0.16, 0.78, 0.0]},
        {"name": "shin_r", "parent": "leg_r", "position": [-0.16, 0.38, 0.0]},
    ]
    sess.call(
        "rig_and_skin",
        {
            "action": "auto_rig",
            "bones": bones,
            "binding": "voxel_heat",
            "voxel_resolution": 64,
            "diffusion_iterations": 10,
            "max_influences": 4,
        },
    )
    sess.call("animate_character", {"action": "add_procedural_clip", "anim_preset": "idle_breathe", "duration": 2.0, "amplitude": 0.5})
    sess.call("animate_character", {"action": "add_procedural_clip", "anim_preset": "walk_cycle", "duration": 1.2, "amplitude": 0.6})
    sess.call("rig_and_skin", {"action": "export_skinned_glb", "path": str(out_glb)})


def author_b08_modular_trim_wall_corner(sess: CountingSession, out_glb: Path) -> None:
    """b08: 3.0 x 3.0 x 3.0 m L-corner stone fortification wall with plinth, cornice, merlons, UV0/UV1, PBR."""
    l_pts = [[0.0, 0.0], [3.0, 0.0], [3.0, 0.60], [0.60, 0.60], [0.60, 3.0], [0.0, 3.0]]
    sess.call("sketch_extrude", {"outer": {"kind": "polygon", "points": l_pts}, "height": 2.55, "output_prefix": "wall"})
    # Overlap plinth, cornice, and merlons cleanly inside the wall core (no coplanar Boolean grazing)
    sess.call(
        "boolean_op",
        {
            "operation": "union",
            "tools": [
                {"kind": "box", "size": [2.88, 0.72, 0.30], "center": [1.50, 0.32, 0.18]},
                {"kind": "box", "size": [0.72, 2.88, 0.30], "center": [0.32, 1.50, 0.18]},
                {"kind": "box", "size": [2.88, 0.70, 0.18], "center": [1.50, 0.32, 2.40]},
                {"kind": "box", "size": [0.70, 2.88, 0.18], "center": [0.32, 1.50, 2.40]},
                # Parapet crenellation merlons reaching Z=3.0
                {"kind": "box", "size": [0.54, 0.54, 0.54], "center": [0.30, 0.30, 2.73]},
                {"kind": "box", "size": [0.58, 0.50, 0.54], "center": [1.45, 0.30, 2.73]},
                {"kind": "box", "size": [0.58, 0.50, 0.54], "center": [2.62, 0.30, 2.73]},
                {"kind": "box", "size": [0.50, 0.58, 0.54], "center": [0.30, 1.45, 2.73]},
                {"kind": "box", "size": [0.50, 0.58, 0.54], "center": [0.30, 2.62, 2.73]},
            ],
            "output_prefix": "fortress_corner",
        },
    )
    sess.call("set_auto_smooth", {"angle_deg": 40.0})
    sess.call("unwrap_and_pack_uvs", {"mode": "smart", "channel": 0, "margin": 0.025})
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 1, "auto_seam_dihedral_deg": 45.0, "margin": 0.025})
    sess.call(
        "synthesize_material",
        {
            "material_name": "castle_ashlar",
            "material_graph": _stone_material_graph(),
            "resolution": 256,
            "embed_in_session": True,
        },
    )
    sess.call("export_mesh", {"action": "export_glb", "path": str(out_glb), "asset_name": "modular_trim_wall_corner"})


def author_b09_runed_broadsword_weapon(sess: CountingSession, out_glb: Path) -> None:
    """b09: 0.28 x 1.15 x 0.06 m broadsword with tapered blade, crossguard, grip, pommel & stamped runes."""
    # Mold Z-up: X width=0.28, Z height=1.15, Y thickness=0.06 -> glTF Y-up [0.28, 1.15, 0.06]
    sess.call(
        "loft_sections",
        {
            "sections": [
                {
                    "outer": {"kind": "polygon", "points": [[-0.038, 0.0], [0.0, -0.018], [0.038, 0.0], [0.0, 0.018]]},
                    "origin": [0.0, 0.0, 0.22],
                },
                {
                    "outer": {"kind": "polygon", "points": [[-0.034, 0.0], [0.0, -0.016], [0.034, 0.0], [0.0, 0.016]]},
                    "origin": [0.0, 0.0, 0.88],
                },
                {
                    "outer": {"kind": "polygon", "points": [[-0.008, 0.0], [0.0, -0.006], [0.008, 0.0], [0.0, 0.006]]},
                    "origin": [0.0, 0.0, 1.15],
                },
            ],
            "capped": True,
            "output_prefix": "blade",
        },
    )
    sess.call(
        "boolean_op",
        {
            "operation": "union",
            "tools": [
                {"kind": "box", "size": [0.28, 0.056, 0.042], "center": [0.0, 0.0, 0.22]},
                {"kind": "cylinder", "radius": 0.020, "height": 0.17, "segments": 12, "center": [0.0, 0.0, 0.125]},
                {"kind": "box", "size": [0.064, 0.052, 0.056], "center": [0.0, 0.0, 0.028]},
            ],
            "output_prefix": "sword",
        },
    )
    # Stamp raised rune plates on both sides of the blade base
    sess.call(
        "deform_mesh",
        {
            "mode": "stamp_surface_details",
            "stamp_kind": "rune_plate",
            "placement": {
                "kind": "world_points",
                "points": [[0.0, 0.02, 0.42], [0.0, -0.02, 0.42], [0.0, 0.02, 0.62], [0.0, -0.02, 0.62]],
                "tangent_hint": [0.0, 0.0, 1.0],
            },
            "scale": 0.028,
            "height": 0.006,
            "length": 0.08,
            "selection_name": "blade_runes",
        },
    )
    sess.call("set_auto_smooth", {"angle_deg": 35.0})
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 0, "auto_seam_dihedral_deg": 45.0, "margin": 0.02})
    sess.call(
        "assign_material",
        {"name": "forged_steel", "target": "all", "base_color": [0.82, 0.85, 0.90, 1.0], "metallic": 0.92, "roughness": 0.24},
    )
    sess.call(
        "assign_material",
        {"name": "gold_runes", "target": "$blade_runes", "base_color": [0.24, 0.16, 0.09, 1.0], "metallic": 0.85, "roughness": 0.32},
    )
    sess.call("export_mesh", {"action": "export_glb", "path": str(out_glb), "asset_name": "runed_broadsword"})


def author_b10_kite_shield_heraldic(sess: CountingSession, out_glb: Path) -> None:
    """b10: 0.62 x 1.05 x 0.18 m curved heraldic kite shield with domed boss and tangent-aligned perimeter rivets."""
    # Kite outline in XY (width 0.64 -> bends along X into ~0.60 wide x ~0.17 curved bow depth, height 1.05)
    kite_pts = [
        [0.0, 0.0],
        [0.24, 0.42],
        [0.32, 0.78],
        [0.27, 0.98],
        [0.0, 1.05],
        [-0.27, 0.98],
        [-0.32, 0.78],
        [-0.24, 0.42],
    ]
    # Bend along X into Z BEFORE standing upright so the kite bows smoothly into a deep ~0.17 m convex curve!
    sess.call("sketch_extrude", {"outer": {"kind": "polygon", "points": kite_pts}, "height": 0.055, "output_prefix": "shield"})
    sess.call("transform_or_pattern", {"mode": "translate", "offset": [0.0, 0.0, -0.0275]})
    sess.call("remesh_mesh", {"target_edge_length": 0.09, "iterations": 2})
    sess.call("deform_mesh", {"mode": "bend", "axis": "x", "angle_deg": 74.0})
    sess.call("transform_or_pattern", {"mode": "rotate", "axis": [1.0, 0.0, 0.0], "angle_deg": 90.0})
    # Stamp domed boss + perimeter rivets along the curved front surface
    rivet_pts = [
        [0.0, -0.18, 0.68],
        [0.24, -0.10, 0.88],
        [-0.24, -0.10, 0.88],
        [0.28, -0.08, 0.68],
        [-0.28, -0.08, 0.68],
        [0.20, -0.12, 0.42],
        [-0.20, -0.12, 0.42],
        [0.0, -0.14, 0.16],
    ]
    sess.call(
        "deform_mesh",
        {
            "mode": "stamp_surface_details",
            "stamp_kind": "rivet",
            "placement": {"kind": "world_points", "points": rivet_pts, "tangent_hint": [0.0, 0.0, 1.0]},
            "scale": 0.06,
            "height": 0.032,
            "selection_name": "shield_rivets",
        },
    )
    sess.call("set_auto_smooth", {"angle_deg": 40.0})
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 0, "auto_seam_dihedral_deg": 45.0, "margin": 0.02})
    sess.call(
        "assign_material",
        {"name": "heraldic_navy", "target": "all", "base_color": [0.12, 0.18, 0.34, 1.0], "metallic": 0.15, "roughness": 0.65},
    )
    sess.call(
        "assign_material",
        {"name": "bright_steel_trim", "target": "$shield_rivets", "base_color": [0.92, 0.88, 0.78, 1.0], "metallic": 0.92, "roughness": 0.22},
    )
    sess.call("export_mesh", {"action": "export_glb", "path": str(out_glb), "asset_name": "kite_shield_heraldic"})


def author_b11_stylized_dungeon_brazier(sess: CountingSession, out_glb: Path) -> None:
    """b11: 0.75 x 1.10 x 0.75 m iron tripod brazier with negative-space legs, bowl & glowing ember bed."""
    leg_gbin = sess.work_dir / "brazier_leg.gbin"
    bowl_gbin = sess.work_dir / "brazier_bowl.gbin"
    ember_gbin = sess.work_dir / "brazier_embers.gbin"

    # Tripod leg strut
    sess.call("build_primitive", {"kind": "box", "size": [0.09, 0.09, 0.82], "output_prefix": "leg"})
    sess.call("bevel_edges", {"target": "all", "width": 0.01, "segments": 1, "auto_clamp": True})
    _save_part_checkpoint(sess, leg_gbin, "forged_iron", [0.16, 0.17, 0.19, 1.0], metallic=0.88, roughness=0.40)

    # Scalloped fire bowl
    sess.call("undo_redo", {"action": "reset"})
    sess.call(
        "loft_sections",
        {
            "sections": [
                {"outer": {"kind": "circle", "radius": 0.20, "segments": 16}, "origin": [0.0, 0.0, 0.0]},
                {"outer": {"kind": "circle", "radius": 0.37, "segments": 16}, "origin": [0.0, 0.0, 0.24]},
            ],
            "capped": True,
            "output_prefix": "bowl",
        },
    )
    _save_part_checkpoint(sess, bowl_gbin, "forged_iron_bowl", [0.20, 0.21, 0.24, 1.0], metallic=0.88, roughness=0.38)

    # Emissive ember mound
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "sphere", "radius": 0.22, "segments": 14, "rings": 10})
    sess.call("transform_or_pattern", {"mode": "scale", "scale": [1.0, 1.0, 0.55]})
    _save_part_checkpoint(
        sess,
        ember_gbin,
        "glowing_embers",
        [1.0, 0.45, 0.12, 1.0],
        metallic=0.0,
        roughness=0.7,
        emissive=[1.0, 0.38, 0.06],
        emissive_strength=5.0,
    )

    # Assemble 3 splayed legs around a 0.30 m radius + bowl + glowing coals (overall ~0.74 x 1.10 x 0.74)
    r_leg = 0.26
    instances = []
    for idx in range(3):
        ang_deg = idx * 120.0
        ang = math.radians(ang_deg)
        instances.append(
            {
                "name": f"leg_{idx}",
                "part": "leg",
                "translation": [round(r_leg * math.cos(ang), 4), round(r_leg * math.sin(ang), 4), 0.41],
                "rotation_deg": [0.0, 0.0, ang_deg],
            }
        )
    instances.append({"name": "bowl_0", "part": "bowl", "translation": [0.0, 0.0, 0.78]})
    instances.append({"name": "embers_0", "part": "embers", "translation": [0.0, 0.0, 0.98]})

    sess.call(
        "assemble_parts",
        {
            "parts": [
                {"name": "leg", "source": "checkpoint", "checkpoint_path": str(leg_gbin)},
                {"name": "bowl", "source": "checkpoint", "checkpoint_path": str(bowl_gbin)},
                {"name": "embers", "source": "checkpoint", "checkpoint_path": str(ember_gbin)},
            ],
            "instances": instances,
            "export_glb_path": str(out_glb),
        },
    )


def author_b12_ancient_treasure_chest(sess: CountingSession, out_glb: Path) -> None:
    """b12: 0.90 x 0.65 x 0.55 m arched-lid treasure chest with straps, buckle, PBR wood & brass."""
    # Mold Z-up: X=0.90, Y=0.55, Z=0.65
    sess.call("build_primitive", {"kind": "box", "size": [0.90, 0.55, 0.38], "output_prefix": "body"})
    sess.call("transform_or_pattern", {"mode": "translate", "offset": [0.0, 0.0, 0.19]})
    sess.call(
        "boolean_op",
        {
            "operation": "union",
            "tool": {
                "kind": "cylinder",
                "radius": 0.275,
                "height": 0.88,
                "segments": 18,
                "center": [0.0, 0.0, 0.375],
                "rotation_deg": [0.0, 90.0, 0.0],
            },
            "output_prefix": "chest",
        },
    )
    sess.call(
        "deform_mesh",
        {
            "mode": "stamp_surface_details",
            "stamp_kind": "strap",
            "placement": {
                "kind": "world_points",
                "points": [[-0.28, 0.0, 0.65], [0.28, 0.0, 0.65], [-0.28, -0.275, 0.24], [0.28, -0.275, 0.24]],
                "tangent_hint": [0.0, 1.0, 0.0],
            },
            "scale": 0.065,
            "height": 0.018,
            "length": 0.26,
            "selection_name": "iron_straps",
        },
    )
    sess.call(
        "deform_mesh",
        {
            "mode": "stamp_surface_details",
            "stamp_kind": "buckle",
            "placement": {"kind": "world_points", "points": [[0.0, -0.275, 0.36]], "tangent_hint": [1.0, 0.0, 0.0]},
            "scale": 0.10,
            "height": 0.025,
            "length": 0.12,
            "selection_name": "lock_clasp",
        },
    )
    sess.call("set_auto_smooth", {"angle_deg": 40.0})
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 0, "auto_seam_dihedral_deg": 45.0, "margin": 0.025})
    sess.call(
        "synthesize_material",
        {
            "preset": "wood_grain",
            "material_name": "chest_oak",
            "resolution": 128,
            "auto_unwrap": False,
            "embed_in_session": True,
        },
    )
    sess.call(
        "assign_material",
        {
            "target": "$iron_straps",
            "name": "forged_brass",
            "base_color": [0.92, 0.76, 0.30, 1.0],
            "metallic": 0.90,
            "roughness": 0.25,
        },
    )
    sess.call(
        "assign_material",
        {
            "target": "$lock_clasp",
            "name": "forged_brass",
            "base_color": [0.92, 0.76, 0.30, 1.0],
            "metallic": 0.90,
            "roughness": 0.25,
        },
    )
    sess.call("export_mesh", {"action": "export_glb", "path": str(out_glb), "asset_name": "ancient_treasure_chest"})


def author_b13_oak_foliage_cluster(sess: CountingSession, out_glb: Path) -> None:
    """b13: 3.6 x 4.8 x 3.6 m gnarled oak tree with root flare, diverging limbs & layered canopy."""
    trunk_gbin = sess.work_dir / "oak_trunk.gbin"
    limb_gbin = sess.work_dir / "oak_limb.gbin"
    canopy_gbin = sess.work_dir / "oak_canopy.gbin"

    # Tapered gnarled trunk with flared base (height 2.9 m)
    sess.call(
        "loft_sections",
        {
            "sections": [
                {"outer": {"kind": "circle", "radius": 0.52, "segments": 12}, "origin": [0.0, 0.0, 0.0]},
                {"outer": {"kind": "circle", "radius": 0.34, "segments": 12}, "origin": [0.04, 0.02, 1.2]},
                {"outer": {"kind": "circle", "radius": 0.24, "segments": 12}, "origin": [-0.04, 0.04, 2.9]},
            ],
            "capped": True,
            "output_prefix": "trunk",
        },
    )
    _save_part_checkpoint(sess, trunk_gbin, "oak_bark", [0.28, 0.20, 0.14, 1.0], metallic=0.0, roughness=0.88)

    # Diverging primary oak branch limb
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "cylinder", "radius": 0.14, "height": 1.35, "segments": 10})
    _save_part_checkpoint(sess, limb_gbin, "oak_limb_bark", [0.26, 0.18, 0.12, 1.0], metallic=0.0, roughness=0.88)

    # Organic sculpted foliage lobe
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "sphere", "radius": 1.02, "segments": 14, "rings": 10})
    sess.call("sculpt_noise", {"kind": "fbm", "amplitude": 0.16, "frequency": 1.8, "octaves": 3, "seed": 13})
    _save_part_checkpoint(sess, canopy_gbin, "oak_leaves", [0.22, 0.46, 0.18, 1.0], metallic=0.0, roughness=0.78)

    sess.call(
        "assemble_parts",
        {
            "parts": [
                {"name": "trunk", "source": "checkpoint", "checkpoint_path": str(trunk_gbin)},
                {"name": "limb", "source": "checkpoint", "checkpoint_path": str(limb_gbin)},
                {"name": "canopy", "source": "checkpoint", "checkpoint_path": str(canopy_gbin)},
            ],
            "instances": [
                {"name": "trunk_0", "part": "trunk", "translation": [0.0, 0.0, 0.0]},
                {"name": "limb_e", "part": "limb", "translation": [0.55, 0.15, 2.75], "rotation_deg": [12.0, 38.0, 0.0]},
                {"name": "limb_w", "part": "limb", "translation": [-0.52, -0.20, 2.70], "rotation_deg": [-18.0, -35.0, 0.0]},
                {"name": "limb_n", "part": "limb", "translation": [0.05, 0.55, 2.85], "rotation_deg": [-35.0, 8.0, 0.0]},
                {"name": "crown_top", "part": "canopy", "translation": [0.0, 0.0, 3.72]},
                {"name": "crown_e", "part": "canopy", "translation": [0.76, 0.24, 3.12], "rotation_deg": [0.0, 0.0, 30.0]},
                {"name": "crown_w", "part": "canopy", "translation": [-0.74, -0.28, 3.04], "rotation_deg": [0.0, 0.0, 110.0]},
                {"name": "crown_n", "part": "canopy", "translation": [0.10, 0.78, 3.26], "rotation_deg": [0.0, 0.0, 210.0]},
                {"name": "crown_s", "part": "canopy", "translation": [-0.12, -0.78, 3.16], "rotation_deg": [0.0, 0.0, 300.0]},
            ],
            "export_glb_path": str(out_glb),
        },
    )


def author_b14_fern_groundcover_clump(sess: CountingSession, out_glb: Path) -> None:
    """b14: 1.10 x 0.55 x 1.10 m arched woodland fern clump (9 curved fronds, <= 6k tris)."""
    # Slender tapered frond bent while flat, tilted upward, then shifted strictly outside r>=0.10 for clean radial array
    frond_pts = [
        [0.0, -0.012],
        [0.14, -0.062],
        [0.34, -0.052],
        [0.54, 0.0],
        [0.34, 0.052],
        [0.14, 0.062],
        [0.0, 0.012],
    ]
    sess.call("sketch_extrude", {"outer": {"kind": "polygon", "points": frond_pts}, "height": 0.014, "output_prefix": "frond"})
    sess.call("deform_mesh", {"mode": "bend", "axis": "x", "angle_deg": -36.0})
    sess.call("transform_or_pattern", {"mode": "rotate", "axis": [0.0, 1.0, 0.0], "angle_deg": -50.0})
    sess.call("transform_or_pattern", {"mode": "translate", "offset": [0.14, 0.0, 0.12]})
    sess.call("transform_or_pattern", {"mode": "radial_array", "count": 9, "axis": [0.0, 0.0, 1.0]})
    sess.call("set_auto_smooth", {"angle_deg": 45.0})
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 0, "auto_seam_dihedral_deg": 50.0, "margin": 0.02})
    sess.call(
        "assign_material",
        {"name": "woodland_fern", "target": "all", "base_color": [0.22, 0.52, 0.19, 1.0], "metallic": 0.0, "roughness": 0.68},
    )
    sess.call("export_mesh", {"action": "export_glb", "path": str(out_glb), "asset_name": "fern_groundcover_clump"})


def author_b15_tracked_scout_mech(sess: CountingSession, out_glb: Path) -> None:
    """b15: 2.2 x 3.2 x 2.0 m bipedal scout mech with >= 4 mesh nodes, reverse-joint legs & twin pods."""
    cockpit_gbin = sess.work_dir / "mech_cockpit.gbin"
    pod_gbin = sess.work_dir / "mech_pod.gbin"
    leg_gbin = sess.work_dir / "mech_leg.gbin"

    # Armored cockpit hull + hip block
    sess.call("build_primitive", {"kind": "box", "size": [1.18, 1.80, 1.10], "output_prefix": "cockpit"})
    sess.call("bevel_edges", {"target": "all", "width": 0.08, "segments": 1, "auto_clamp": True})
    _save_part_checkpoint(sess, cockpit_gbin, "mech_olive_armor", [0.34, 0.39, 0.30, 1.0], metallic=0.65, roughness=0.42)

    # Flanking weapon pod
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "box", "size": [0.46, 1.35, 0.68], "output_prefix": "pod"})
    sess.call("bevel_edges", {"target": "all", "width": 0.05, "segments": 1, "auto_clamp": True})
    _save_part_checkpoint(sess, pod_gbin, "mech_gunmetal", [0.16, 0.18, 0.21, 1.0], metallic=0.88, roughness=0.35)

    # Reverse-joint articulated leg + wide foot pad (Z in [0, 1.82])
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "box", "size": [0.46, 0.85, 0.20], "output_prefix": "foot"})
    sess.call("transform_or_pattern", {"mode": "translate", "offset": [0.0, 0.0, 0.10]})
    sess.call(
        "boolean_op",
        {
            "operation": "union",
            "tools": [
                {"kind": "box", "size": [0.28, 0.30, 0.95], "center": [0.0, -0.22, 0.60], "rotation_deg": [-22.0, 0.0, 0.0]},
                {"kind": "box", "size": [0.32, 0.34, 0.95], "center": [0.0, 0.02, 1.38], "rotation_deg": [24.0, 0.0, 0.0]},
            ],
            "output_prefix": "leg",
        },
    )
    sess.call("bevel_edges", {"target": "all", "width": 0.02, "segments": 1, "auto_clamp": True})
    _save_part_checkpoint(sess, leg_gbin, "mech_chassis", [0.22, 0.24, 0.26, 1.0], metallic=0.82, roughness=0.40)

    sess.call(
        "assemble_parts",
        {
            "parts": [
                {"name": "cockpit", "source": "checkpoint", "checkpoint_path": str(cockpit_gbin)},
                {"name": "pod", "source": "checkpoint", "checkpoint_path": str(pod_gbin)},
                {"name": "leg", "source": "checkpoint", "checkpoint_path": str(leg_gbin)},
            ],
            "instances": [
                {"name": "cockpit_0", "part": "cockpit", "translation": [0.0, 0.0, 2.55]},
                {"name": "pod_l", "part": "pod", "translation": [0.87, 0.0, 2.75]},
                {"name": "pod_r", "part": "pod", "translation": [-0.87, 0.0, 2.75]},
                {"name": "leg_l", "part": "leg", "translation": [0.64, 0.0, 0.0]},
                {"name": "leg_r", "part": "leg", "translation": [-0.64, 0.0, 0.0]},
            ],
            "export_glb_path": str(out_glb),
        },
    )


def author_b16_hover_cargo_skiff(sess: CountingSession, out_glb: Path) -> None:
    """b16: 2.4 x 1.2 x 4.6 m hover cargo skiff with >= 3 mesh nodes, twin nacelles & emissive thrusters."""
    hull_gbin = sess.work_dir / "skiff_hull.gbin"
    helm_gbin = sess.work_dir / "skiff_helm.gbin"
    nacelle_gbin = sess.work_dir / "skiff_nacelle.gbin"
    glow_gbin = sess.work_dir / "skiff_glow.gbin"

    # Mold Z-up: X=2.4 width, Y=4.6 length, Z=1.2 height -> glTF Y-up [2.4, 1.2, 4.6]
    hull_pts = [[-0.68, -2.25], [0.68, -2.25], [0.76, 1.35], [0.38, 2.30], [-0.38, 2.30], [-0.76, 1.35]]
    sess.call("sketch_extrude", {"outer": {"kind": "polygon", "points": hull_pts}, "height": 0.62, "output_prefix": "hull"})
    sess.call("bevel_edges", {"target": "all", "width": 0.05, "segments": 1, "auto_clamp": True})
    _save_part_checkpoint(sess, hull_gbin, "skiff_hull_white", [0.76, 0.78, 0.80, 1.0], metallic=0.45, roughness=0.40)

    # Raised aft helm tower reaching Z=1.20
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "box", "size": [0.88, 0.85, 0.58], "output_prefix": "helm"})
    sess.call("bevel_edges", {"target": "all", "width": 0.04, "segments": 1, "auto_clamp": True})
    _save_part_checkpoint(sess, helm_gbin, "skiff_helm_dark", [0.18, 0.22, 0.28, 1.0], metallic=0.75, roughness=0.35)

    # Flanking cylindrical thruster nacelle
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "cylinder", "radius": 0.24, "height": 2.1, "segments": 16})
    sess.call("transform_or_pattern", {"mode": "rotate", "axis": [1.0, 0.0, 0.0], "angle_deg": 90.0})
    _save_part_checkpoint(sess, nacelle_gbin, "skiff_nacelle", [0.35, 0.38, 0.42, 1.0], metallic=0.85, roughness=0.32)

    # Emissive exhaust glow ring
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "cylinder", "radius": 0.18, "height": 0.14, "segments": 14})
    sess.call("transform_or_pattern", {"mode": "rotate", "axis": [1.0, 0.0, 0.0], "angle_deg": 90.0})
    _save_part_checkpoint(
        sess,
        glow_gbin,
        "thruster_plasma",
        [0.25, 0.82, 1.0, 1.0],
        metallic=0.0,
        roughness=0.2,
        emissive=[0.20, 0.78, 1.0],
        emissive_strength=5.5,
    )

    sess.call(
        "assemble_parts",
        {
            "parts": [
                {"name": "hull", "source": "checkpoint", "checkpoint_path": str(hull_gbin)},
                {"name": "helm", "source": "checkpoint", "checkpoint_path": str(helm_gbin)},
                {"name": "nacelle", "source": "checkpoint", "checkpoint_path": str(nacelle_gbin)},
                {"name": "glow", "source": "checkpoint", "checkpoint_path": str(glow_gbin)},
            ],
            "instances": [
                {"name": "hull_0", "part": "hull", "translation": [0.0, 0.0, 0.0]},
                {"name": "helm_0", "part": "helm", "translation": [0.0, -1.45, 0.91]},
                {"name": "nacelle_l", "part": "nacelle", "translation": [0.96, -0.95, 0.42]},
                {"name": "nacelle_r", "part": "nacelle", "translation": [-0.96, -0.95, 0.42]},
                {"name": "glow_l", "part": "glow", "translation": [0.96, -2.02, 0.42]},
                {"name": "glow_r", "part": "glow", "translation": [-0.96, -2.02, 0.42]},
            ],
            "export_glb_path": str(out_glb),
        },
    )


def author_b17_stone_well_courtyard_minizone(sess: CountingSession, out_glb: Path) -> None:
    """b17: 6.0 x 3.2 x 6.0 m courtyard mini-zone with plinth, roofed well, perimeter walls & clear gate."""
    plinth_gbin = sess.work_dir / "cz_plinth.gbin"
    well_gbin = sess.work_dir / "cz_well.gbin"
    wall_gbin = sess.work_dir / "cz_wall.gbin"
    back_gbin = sess.work_dir / "cz_back_wall.gbin"

    # Cobblestone ground plinth (Z in [0.0, 0.16] -> glTF Y <= 0.16, strictly below courtyard_gate Y >= 0.20)
    sess.call("build_primitive", {"kind": "box", "size": [6.0, 6.0, 0.16], "output_prefix": "plinth"})
    sess.call("transform_or_pattern", {"mode": "translate", "offset": [0.0, 0.0, 0.08]})
    _save_part_checkpoint(sess, plinth_gbin, "cobblestone", [0.46, 0.44, 0.40, 1.0], synth_preset="weathered_stone")

    # Central stone well + timber canopy roof reaching Z=3.20
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "cylinder", "radius": 0.78, "height": 1.0, "segments": 16})
    sess.call("transform_or_pattern", {"mode": "translate", "offset": [0.0, 0.0, 0.66]})
    sess.call(
        "boolean_op",
        {
            "operation": "union",
            "tools": [
                {"kind": "box", "size": [0.16, 0.16, 1.65], "center": [0.64, 0.0, 1.85]},
                {"kind": "box", "size": [0.16, 0.16, 1.65], "center": [-0.64, 0.0, 1.85]},
                {"kind": "cone", "radius": 1.15, "height": 0.65, "segments": 8, "center": [0.0, 0.0, 2.875]},
            ],
            "output_prefix": "well",
        },
    )
    _save_part_checkpoint(sess, well_gbin, "well_stone_timber", [0.48, 0.36, 0.26, 1.0], metallic=0.0, roughness=0.80)

    # Flanking front perimeter wall wing (leaves gate X in [-1.0, 1.0] completely open!)
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "box", "size": [2.0, 0.50, 1.55], "output_prefix": "wall_wing"})
    sess.call("bevel_edges", {"target": "all", "width": 0.03, "segments": 1, "auto_clamp": True})
    _save_part_checkpoint(sess, wall_gbin, "perimeter_stone", [0.44, 0.42, 0.39, 1.0], metallic=0.0, roughness=0.85)

    # Rear perimeter wall
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "box", "size": [6.0, 0.50, 1.75], "output_prefix": "back_wall"})
    sess.call("bevel_edges", {"target": "all", "width": 0.03, "segments": 1, "auto_clamp": True})
    _save_part_checkpoint(sess, back_gbin, "perimeter_back", [0.42, 0.40, 0.37, 1.0], metallic=0.0, roughness=0.85)

    # Note: glTF +Z corresponds to Mold -Y, so front gate corridor Z in [2.25, 2.95] is Mold Y in [-2.95, -2.25]
    sess.call(
        "assemble_parts",
        {
            "parts": [
                {"name": "plinth", "source": "checkpoint", "checkpoint_path": str(plinth_gbin)},
                {"name": "well", "source": "checkpoint", "checkpoint_path": str(well_gbin)},
                {"name": "wall_wing", "source": "checkpoint", "checkpoint_path": str(wall_gbin)},
                {"name": "back_wall", "source": "checkpoint", "checkpoint_path": str(back_gbin)},
            ],
            "instances": [
                {"name": "plinth_0", "part": "plinth", "translation": [0.0, 0.0, 0.0]},
                {"name": "well_0", "part": "well", "translation": [0.0, 0.25, 0.0]},
                {"name": "gate_wall_l", "part": "wall_wing", "translation": [2.0, -2.75, 0.935]},
                {"name": "gate_wall_r", "part": "wall_wing", "translation": [-2.0, -2.75, 0.935]},
                {"name": "back_wall_0", "part": "back_wall", "translation": [0.0, 2.75, 1.035]},
            ],
            "export_glb_path": str(out_glb),
        },
    )


def author_b18_dungeon_shrine_alcove_minizone(sess: CountingSession, out_glb: Path) -> None:
    """b18: 5.0 x 3.6 x 4.0 m dungeon shrine alcove with dais, twin pillars, rear wall & glowing altar relic."""
    dais_gbin = sess.work_dir / "shrine_dais.gbin"
    wall_gbin = sess.work_dir / "shrine_wall.gbin"
    pillar_gbin = sess.work_dir / "shrine_pillar.gbin"
    altar_gbin = sess.work_dir / "shrine_altar.gbin"
    relic_gbin = sess.work_dir / "shrine_relic.gbin"

    # Stepped dais (Z in [0.0, 0.45] -> glTF Y <= 0.45, below altar_approach Y >= 0.60)
    sess.call("build_primitive", {"kind": "box", "size": [5.0, 4.0, 0.22], "output_prefix": "step1"})
    sess.call("transform_or_pattern", {"mode": "translate", "offset": [0.0, 0.0, 0.11]})
    sess.call(
        "boolean_op",
        {
            "operation": "union",
            "tools": [
                {"kind": "box", "size": [3.8, 2.2, 0.24], "center": [0.0, 0.7, 0.33]},
            ],
            "output_prefix": "dais",
        },
    )
    _save_part_checkpoint(sess, dais_gbin, "shrine_stone", [0.36, 0.35, 0.34, 1.0], metallic=0.0, roughness=0.84)

    # Rear recessed shrine wall (Mold +Y = glTF -Z, reaching Z=3.60)
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "box", "size": [5.0, 0.55, 3.38], "output_prefix": "rear_wall"})
    sess.call("bevel_edges", {"target": "all", "width": 0.03, "segments": 1, "auto_clamp": True})
    _save_part_checkpoint(sess, wall_gbin, "shrine_wall_stone", [0.32, 0.31, 0.30, 1.0], metallic=0.0, roughness=0.86)

    # Flanking carved pillar (Z height 3.38)
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "cylinder", "radius": 0.28, "height": 3.38, "segments": 14})
    _save_part_checkpoint(sess, pillar_gbin, "shrine_pillar_stone", [0.45, 0.43, 0.40, 1.0], metallic=0.0, roughness=0.78)

    # Stone altar block (placed at Mold Y=+0.55 -> glTF Z=-0.55, leaving approach Z in [0.85, 1.95] completely clear!)
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "box", "size": [1.15, 0.72, 0.90], "output_prefix": "altar"})
    sess.call("bevel_edges", {"target": "all", "width": 0.04, "segments": 1, "auto_clamp": True})
    _save_part_checkpoint(sess, altar_gbin, "altar_marble", [0.58, 0.56, 0.52, 1.0], metallic=0.05, roughness=0.55)

    # Glowing crystal relic seated atop altar
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "sphere", "radius": 0.24, "segments": 12, "rings": 8})
    sess.call("transform_or_pattern", {"mode": "scale", "scale": [0.75, 0.75, 1.45]})
    _save_part_checkpoint(
        sess,
        relic_gbin,
        "arcane_crystal",
        [0.40, 0.92, 1.0, 1.0],
        metallic=0.1,
        roughness=0.15,
        emissive=[0.28, 0.88, 1.0],
        emissive_strength=6.0,
    )

    sess.call(
        "assemble_parts",
        {
            "parts": [
                {"name": "dais", "source": "checkpoint", "checkpoint_path": str(dais_gbin)},
                {"name": "wall", "source": "checkpoint", "checkpoint_path": str(wall_gbin)},
                {"name": "pillar", "source": "checkpoint", "checkpoint_path": str(pillar_gbin)},
                {"name": "altar", "source": "checkpoint", "checkpoint_path": str(altar_gbin)},
                {"name": "relic", "source": "checkpoint", "checkpoint_path": str(relic_gbin)},
            ],
            "instances": [
                {"name": "dais_0", "part": "dais", "translation": [0.0, 0.0, 0.0]},
                {"name": "wall_0", "part": "wall", "translation": [0.0, 1.725, 1.91]},
                {"name": "pillar_l", "part": "pillar", "translation": [1.70, 0.40, 1.91]},
                {"name": "pillar_r", "part": "pillar", "translation": [-1.70, 0.40, 1.91]},
                {"name": "altar_0", "part": "altar", "translation": [0.0, 0.55, 0.90]},
                {"name": "relic_0", "part": "relic", "translation": [0.0, 0.55, 1.72]},
            ],
            "export_glb_path": str(out_glb),
        },
    )


def author_b19_ornate_column_capital(sess: CountingSession, out_glb: Path) -> None:
    """b19: 0.85 x 3.40 x 0.85 m classical fluted column with plinth, torus base, capital, UV0/UV1, PBR."""
    # Mold Z-up: X=0.85, Y=0.85, Z=3.40 -> glTF Y-up [0.85, 3.40, 0.85]
    # 16-vertex square perimeter (exact sharp corners at +-half, matching 16-vertex circle & fluted rings in angular order!)
    def square16(half: float) -> list[list[float]]:
        pts: list[list[float]] = []
        for i in range(16):
            ang = 2.0 * math.pi * i / 16.0
            cx, sy = math.cos(ang), math.sin(ang)
            scale = half / max(abs(cx), abs(sy))
            pts.append([round(cx * scale, 5), round(sy * scale, 5)])
        return pts

    def ring16(r: float, flute: float = 0.0) -> list[list[float]]:
        pts: list[list[float]] = []
        for i in range(16):
            ang = 2.0 * math.pi * i / 16.0
            ri = r - (flute if (i % 2 == 1) else 0.0)
            pts.append([round(ri * math.cos(ang), 5), round(ri * math.sin(ang), 5)])
        return pts

    sections = [
        # Square stepped plinth [0.00 .. 0.24]
        {"outer": {"kind": "polygon", "points": square16(0.425)}, "origin": [0.0, 0.0, 0.0]},
        {"outer": {"kind": "polygon", "points": square16(0.425)}, "origin": [0.0, 0.0, 0.20]},
        {"outer": {"kind": "polygon", "points": square16(0.39)}, "origin": [0.0, 0.0, 0.24]},
        # Double-torus Attic base [0.28 .. 0.54]
        {"outer": {"kind": "polygon", "points": ring16(0.37)}, "origin": [0.0, 0.0, 0.28]},
        {"outer": {"kind": "polygon", "points": ring16(0.39)}, "origin": [0.0, 0.0, 0.34]},
        {"outer": {"kind": "polygon", "points": ring16(0.31)}, "origin": [0.0, 0.0, 0.40]},
        {"outer": {"kind": "polygon", "points": ring16(0.35)}, "origin": [0.0, 0.0, 0.46]},
        {"outer": {"kind": "polygon", "points": ring16(0.27)}, "origin": [0.0, 0.0, 0.54]},
        # Tapered fluted shaft [0.62 .. 2.84]
        {"outer": {"kind": "polygon", "points": ring16(0.27, flute=0.018)}, "origin": [0.0, 0.0, 0.62]},
        {"outer": {"kind": "polygon", "points": ring16(0.24, flute=0.016)}, "origin": [0.0, 0.0, 2.84]},
        # Astragal collar + flared echinus [2.92 .. 3.14]
        {"outer": {"kind": "polygon", "points": ring16(0.28)}, "origin": [0.0, 0.0, 2.92]},
        {"outer": {"kind": "polygon", "points": ring16(0.26)}, "origin": [0.0, 0.0, 2.98]},
        {"outer": {"kind": "polygon", "points": ring16(0.38)}, "origin": [0.0, 0.0, 3.14]},
        # Square stepped abacus capital [3.20 .. 3.40]
        {"outer": {"kind": "polygon", "points": square16(0.425)}, "origin": [0.0, 0.0, 3.20]},
        {"outer": {"kind": "polygon", "points": square16(0.425)}, "origin": [0.0, 0.0, 3.40]},
    ]
    sess.call("loft_sections", {"sections": sections, "capped": True, "output_prefix": "column"})
    sess.call("set_auto_smooth", {"angle_deg": 40.0})
    sess.call("unwrap_and_pack_uvs", {"mode": "smart", "channel": 0, "margin": 0.025})
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 1, "auto_seam_dihedral_deg": 45.0, "margin": 0.025})
    sess.call(
        "synthesize_material",
        {
            "material_name": "classical_limestone",
            "material_graph": _stone_material_graph(),
            "resolution": 256,
            "embed_in_session": True,
        },
    )
    sess.call("export_mesh", {"action": "export_glb", "path": str(out_glb), "asset_name": "ornate_column_capital"})


def author_b20_rigged_goblin_raider(sess: CountingSession, out_glb: Path) -> None:
    """b20: Stylized short goblin raider (~0.72 x 1.15 x 0.45 m Y-up), 12 joints, zero bleed, 2 clips."""
    # Y-up directly for rig_and_skin(export_skinned_glb)
    sess.call("build_primitive", {"kind": "box", "size": [0.30, 0.34, 0.26], "output_prefix": "torso"})
    sess.call("transform_or_pattern", {"mode": "translate", "offset": [0.0, 0.66, 0.0]})
    sess.call(
        "boolean_op",
        {
            "operation": "union",
            "tools": [
                {"kind": "box", "size": [0.40, 0.18, 0.24], "center": [0.0, 0.50, 0.0]},
                # Oversized head + prominent pointed goblin ears (X width = 0.72 m!)
                {"kind": "box", "size": [0.24, 0.26, 0.28], "center": [0.0, 0.99, 0.04]},
                {"kind": "box", "size": [0.72, 0.08, 0.08], "center": [0.0, 1.02, 0.02]},
                # Hunched back armor bulge (Z depth ~0.42 m)
                {"kind": "box", "size": [0.24, 0.24, 0.42], "center": [0.0, 0.72, -0.02]},
                # Asymmetric strapped left shoulder pad (cleanly overlaps torso, no coplanar seam)
                {"kind": "box", "size": [0.18, 0.14, 0.22], "center": [0.24, 0.82, 0.0]},
                # Shoulder bar + generously separated arms (clear armpit gap for clean walk_cycle deformation)
                {"kind": "box", "size": [0.68, 0.10, 0.14], "center": [0.0, 0.78, 0.0]},
                {"kind": "box", "size": [0.11, 0.40, 0.13], "center": [0.30, 0.56, 0.0]},
                {"kind": "box", "size": [0.11, 0.40, 0.13], "center": [-0.30, 0.56, 0.0]},
                # Separated short legs with wide clean sagittal X=0 gap
                {"kind": "box", "size": [0.11, 0.46, 0.16], "center": [0.15, 0.23, 0.0]},
                {"kind": "box", "size": [0.11, 0.46, 0.16], "center": [-0.15, 0.23, 0.0]},
            ],
            "output_prefix": "goblin",
        },
    )
    sess.call("remesh_mesh", {"target_edge_length": 0.055, "iterations": 2})
    sess.call("set_auto_smooth", {"angle_deg": 40.0})
    sess.call("unwrap_and_pack_uvs", {"mode": "lscm", "channel": 0, "auto_seam_dihedral_deg": 45.0, "margin": 0.02})
    sess.call(
        "assign_material",
        {"name": "goblin_hide", "target": "all", "base_color": [0.34, 0.48, 0.24, 1.0], "metallic": 0.05, "roughness": 0.72},
    )
    bones = [
        {"name": "pelvis", "parent": None, "position": [0.0, 0.46, 0.0]},
        {"name": "spine", "parent": "pelvis", "position": [0.0, 0.64, 0.0]},
        {"name": "chest", "parent": "spine", "position": [0.0, 0.80, 0.0]},
        {"name": "head", "parent": "chest", "position": [0.0, 0.99, 0.04]},
        {"name": "leg_l", "parent": "pelvis", "position": [0.15, 0.39, 0.0]},
        {"name": "shin_l", "parent": "leg_l", "position": [0.15, 0.18, 0.0]},
        {"name": "leg_r", "parent": "pelvis", "position": [-0.15, 0.39, 0.0]},
        {"name": "shin_r", "parent": "leg_r", "position": [-0.15, 0.18, 0.0]},
        {"name": "clavicle_l", "parent": "chest", "position": [0.18, 0.78, 0.0]},
        {"name": "arm_l", "parent": "clavicle_l", "position": [0.30, 0.74, 0.0]},
        {"name": "forearm_l", "parent": "arm_l", "position": [0.30, 0.48, 0.0]},
        {"name": "clavicle_r", "parent": "chest", "position": [-0.18, 0.78, 0.0]},
        {"name": "arm_r", "parent": "clavicle_r", "position": [-0.30, 0.74, 0.0]},
        {"name": "forearm_r", "parent": "arm_r", "position": [-0.30, 0.48, 0.0]},
    ]
    sess.call(
        "rig_and_skin",
        {
            "action": "auto_rig",
            "bones": bones,
            "binding": "voxel_heat",
            "voxel_resolution": 64,
            "diffusion_iterations": 6,
            "max_influences": 4,
        },
    )
    sess.call("animate_character", {"action": "add_procedural_clip", "anim_preset": "idle_breathe", "duration": 1.8, "amplitude": 0.4})
    sess.call("animate_character", {"action": "add_procedural_clip", "anim_preset": "walk_cycle", "duration": 1.2, "amplitude": 0.22})
    sess.call("rig_and_skin", {"action": "export_skinned_glb", "path": str(out_glb)})


AUTHORS: list[tuple[str, Callable[[CountingSession, Path], None]]] = [
    ("b01_stepped_mounting_flange", author_b01_stepped_mounting_flange),
    ("b02_curved_cable_bracket", author_b02_curved_cable_bracket),
    ("b03_dungeon_archway_module", author_b03_dungeon_archway_module),
    ("b04_articulated_lantern_prop", author_b04_articulated_lantern_prop),
    ("b05_sculpted_relic_totem", author_b05_sculpted_relic_totem),
    ("b06_biped_automaton_rig", author_b06_biped_automaton_rig),
    ("b07_armored_paladin_character", author_b07_armored_paladin_character),
    ("b08_modular_trim_wall_corner", author_b08_modular_trim_wall_corner),
    ("b09_runed_broadsword_weapon", author_b09_runed_broadsword_weapon),
    ("b10_kite_shield_heraldic", author_b10_kite_shield_heraldic),
    ("b11_stylized_dungeon_brazier", author_b11_stylized_dungeon_brazier),
    ("b12_ancient_treasure_chest", author_b12_ancient_treasure_chest),
    ("b13_oak_foliage_cluster", author_b13_oak_foliage_cluster),
    ("b14_fern_groundcover_clump", author_b14_fern_groundcover_clump),
    ("b15_tracked_scout_mech", author_b15_tracked_scout_mech),
    ("b16_hover_cargo_skiff", author_b16_hover_cargo_skiff),
    ("b17_stone_well_courtyard_minizone", author_b17_stone_well_courtyard_minizone),
    ("b18_dungeon_shrine_alcove_minizone", author_b18_dungeon_shrine_alcove_minizone),
    ("b19_ornate_column_capital", author_b19_ornate_column_capital),
    ("b20_rigged_goblin_raider", author_b20_rigged_goblin_raider),
]


def _count_non_empty_loc(path: Path) -> int:
    return sum(
        1
        for line in path.read_text(encoding="utf-8").splitlines()
        if line.strip() and not line.strip().startswith("#")
    )


def run_trial(binary: str, only_briefs: list[str] | None = None) -> dict[str, Any]:
    briefs_path = BENCH_DIR / "briefs.json"
    catalog = json.loads(briefs_path.read_text(encoding="utf-8"))
    briefs_by_id = {b["id"]: b for b in catalog["briefs"]}

    selected = (
        [(bid, fn) for bid, fn in AUTHORS if bid in set(only_briefs)]
        if only_briefs
        else AUTHORS
    )

    results: list[dict[str, Any]] = []
    total_calls = 0
    total_ms = 0.0
    passed_count = 0

    for brief_id, author_fn in selected:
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
        "total": len(selected),
        "pass_rate_pct": round(100.0 * passed_count / max(1, len(selected)), 2),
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
        f"- **Total Wall-Clock ({scorecard['total']} isolated MCP sessions):** **{scorecard['total_wall_clock_ms']:.1f} ms** ({scorecard['total_wall_clock_ms']/1000.0:.2f} s)",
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
    parser.add_argument(
        "--brief",
        action="append",
        dest="briefs",
        help="Optional brief ID(s) to run (repeatable; default runs all 20 briefs)",
    )
    args = parser.parse_args(argv)

    scorecard = run_trial(args.binary, only_briefs=args.briefs)
    args.out_json.parent.mkdir(parents=True, exist_ok=True)
    args.out_json.write_text(json.dumps(scorecard, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    md = render_markdown_report(scorecard)
    args.out_md.parent.mkdir(parents=True, exist_ok=True)
    args.out_md.write_text(md, encoding="utf-8")
    sys.stdout.write(md)
    return 0 if scorecard["passed"] == scorecard["total"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
