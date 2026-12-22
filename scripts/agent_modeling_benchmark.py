#!/usr/bin/env python3
"""34-part end-to-end agent modeling benchmark suite over ``mesh-cli mcp --reference``.

Exercises CAD, mechanical, organic, sculpting & high-to-low PBR baking, game-asset
(PBR/auto-smooth/UV/baked-maps/LOD/collision/GLB), zero-parse streaming indexed MOLDPAK1 binary
asset/assembly/scene/extended-skin packs (with ragdoll capsules & attachment sockets) &
PBR/decal/alpha-cutout/COLOR_0/assembly/scene/character_turnaround/expression_sheet/pose_sheet/posed
software ``render_preview``, parametric organic SDF character bases (``build_character_base`` with
22-bone ``hero_biped`` rigging & non-invalidating post-rig UV/auto-smooth/material/PBR edits),
quad-dominant organic retopology (``quad_retopo`` with X-symmetry coupling & automatic skin
re-transfer), 2-draw-call unified multi-part skinned character composition (``compose_character``),
secondary-motion spring-bone clip baking (``bake_spring_chain``),
multi-zone 3D-space character PBR painting (``character_preset="frontier_ranger"``),
smooth-blended SDF sculpting (``sdf_sculpt``), zero-poke-through garment shell extraction with
automatic weight transfer (``extract_garment_shell``), auto-published primitive cardinal roles (``$top``/``$side``),
procedural PBR material texture synthesis (albedo/metallic-roughness/normal/AO + 3D-projected
decals embedded in GLB), world-building (architecture/modular 1-draw-call level kits/catenary
cables/foliage/alpha-cutout foliage cards/terrain, seam-matched N x M streaming tiled terrain &
spline path carving with COLOR_0 vertex colors), parallel variant trade-study, multi-part assembly
& clearance auditing with flush ``gap=0.0`` single-draw-call texture atlas baking, binary/ASCII STL
& 3MF export, OBJ/STL/3MF/GLB mesh import & watertight repair (including crossed-card foliage GLB
roundtrip), isotropic surface remeshing, rotated-primitive exact Booleans, lossless GLB
skin/morph/animation/texture roundtrip, automatic rigging/skinning/facial morphs/body-to-garment
weight transfer/rigid armor attach/L-R weight & morph mirroring/procedural hair cards & clumps/
symmetry mirror-weld/character readiness auditing/procedural animation clips/ragdoll capsule
fitting/SLERP clip blending/root-motion extraction/2-bone IK & skinned GLB export, instanced
multi-asset biome scene composition & Poisson-disk scatter with deduplicated GLB & MOLDPAK1 export,
f64 precision bridge, high-density spatial query, and deduplicated binary checkpoint workflows
through ``geometry_kernel.McpClient``.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass, field
import json
from pathlib import Path
import struct
import sys
import tempfile
import time
from typing import Any, Callable
import zipfile

ROOT = Path(__file__).resolve().parents[1]
SDK_DIR = ROOT / "sdk" / "python"
if str(SDK_DIR) not in sys.path:
    sys.path.insert(0, str(SDK_DIR))

from geometry_kernel import McpClient, McpError, find_binary  # noqa: E402

PNG_MAGIC = b"\x89PNG\r\n\x1a\n"


class MissingToolError(RuntimeError):
    """Raised when a workflow requires an MCP tool not advertised by the binary."""


@dataclass
class BenchmarkResult:
    name: str
    passed: bool
    latency_ms: float
    tool_calls: int
    metrics: str
    details: dict[str, Any] = field(default_factory=dict)
    error: str | None = None


class BenchSession:
    """Instrumented wrapper around ``McpClient`` that counts tool calls and checks tool availability."""

    def __init__(
        self,
        client: McpClient,
        *,
        work_dir: Path,
        preview_dir: Path | None,
        binary: str = "",
    ) -> None:
        self.client = client
        self.work_dir = work_dir
        self.preview_dir = preview_dir
        self.binary = binary
        self.tool_calls = 0
        self.tools: dict[str, dict[str, Any]] = {
            t["name"]: t for t in client.list_tools() if isinstance(t, dict) and "name" in t
        }

    def has_tool(self, name: str) -> bool:
        return name in self.tools

    def tool_properties(self, name: str) -> dict[str, Any]:
        tool = self.tools.get(name)
        if not isinstance(tool, dict):
            return {}
        schema = tool.get("inputSchema")
        if not isinstance(schema, dict):
            return {}
        props = schema.get("properties")
        return props if isinstance(props, dict) else {}

    def call(
        self,
        name: str,
        arguments: dict[str, Any] | None = None,
        *,
        check: bool = True,
    ) -> dict[str, Any]:
        if name not in self.tools:
            raise MissingToolError(
                f"MCP tool '{name}' not advertised by server ({len(self.tools)} tools available)"
            )
        self.tool_calls += 1
        return self.client.call_tool(name, arguments or {}, check=check)

    def maybe_save_png(self, filename: str, png_bytes: bytes) -> str | None:
        if self.preview_dir is None:
            return None
        self.preview_dir.mkdir(parents=True, exist_ok=True)
        out_path = self.preview_dir / filename
        out_path.write_bytes(png_bytes)
        return str(out_path)


def _assert_png(images: list[bytes], context: str) -> bytes:
    if not images:
        raise AssertionError(f"{context}: expected at least 1 PNG image block, got 0")
    data = images[0]
    if not data.startswith(PNG_MAGIC):
        raise AssertionError(f"{context}: image bytes do not start with PNG magic header")
    return data


def _extract_mesh_counts(payload: dict[str, Any]) -> tuple[int, int, int]:
    mesh = payload.get("mesh") if isinstance(payload, dict) else None
    if isinstance(mesh, dict):
        return (
            int(mesh.get("vertices", 0)),
            int(mesh.get("edges", 0)),
            int(mesh.get("faces", 0)),
        )
    return (
        int(payload.get("vertices", 0)),
        int(payload.get("edges", 0)),
        int(payload.get("faces", 0)),
    )


def _supports_variant_steps(sess: BenchSession) -> bool:
    props = sess.tool_properties("explore_variants")
    variants_schema = props.get("variants") or {}
    item_props = (variants_schema.get("items") or {}).get("properties") or {}
    return "steps" in item_props


# ---------------------------------------------------------------------------
# 25 End-to-End Agent Modeling Workflows
# ---------------------------------------------------------------------------


def bench_enclosure_recessed_boss(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """1. Rounded-rectangle enclosure with mounting holes -> top inset recessed pocket -> annotated quad sheet."""
    sess.call(
        "sketch_extrude",
        {
            "outer": {
                "kind": "rounded_rectangle",
                "size": [8.0, 5.0],
                "radius": 0.6,
                "center": [0.0, 0.0],
                "segments": 4,
            },
            "holes": [
                {"name": "m1", "kind": "circle", "radius": 0.25, "center": [-3.0, -1.5], "segments": 12},
                {"name": "m2", "kind": "circle", "radius": 0.25, "center": [3.0, -1.5], "segments": 12},
                {"name": "m3", "kind": "circle", "radius": 0.25, "center": [3.0, 1.5], "segments": 12},
                {"name": "m4", "kind": "circle", "radius": 0.25, "center": [-3.0, 1.5], "segments": 12},
            ],
            "height": 2.0,
            "output_prefix": "enclosure",
        },
    )
    sel = sess.call(
        "select_geometry",
        {"name": "top", "normal": [0.0, 0.0, 1.0], "min_dot": 0.99},
    )["data"]
    assert int(sel.get("matched_count", 0)) >= 1, f"expected top face match, got {sel}"

    sess.call(
        "inset_faces",
        {
            "target": "$top",
            "distance": 0.15,
            "depth": -0.4,
            "output_prefix": "pocket",
        },
    )
    preview = sess.call(
        "render_preview",
        {
            "format": "png",
            "view": "quad_sheet",
            "size": 256,
            "wireframe": True,
            "annotate": True,
            "labels": True,
            "shading": "clay",
        },
    )
    png_bytes = _assert_png(preview["images"], "enclosure_recessed_boss")
    meta = preview["data"]
    assert meta.get("annotate") is True, f"annotate not enabled: {meta}"
    assert meta.get("labels") is True, f"labels not enabled: {meta}"
    assert meta.get("width", 0) >= 256 and meta.get("height", 0) >= 256, f"bad dims: {meta}"
    saved = sess.maybe_save_png("01_enclosure_recessed_boss.png", png_bytes)

    status = sess.call("inspect_scene", {"view": "status"})["data"]
    v, e, f = _extract_mesh_counts(status)
    assert f > 70, f"expected pocketed enclosure with >70 faces, got {f}"
    metrics = f"V={v} F={f} PNG={len(png_bytes)}B ({meta['width']}x{meta['height']})"
    return metrics, {"vertices": v, "edges": e, "faces": f, "png_bytes": len(png_bytes), "preview": saved}


def bench_drilled_flange_bracket(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """2. Box flange -> batched 4-cylinder boolean bolt holes -> bevel_edges -> 0 self-intersections."""
    sess.call("build_primitive", {"kind": "box", "size": [6.0, 4.0, 1.0], "output_prefix": "flange"})

    hole_centers = [
        [-2.0, -1.0, 0.0],
        [2.0, -1.0, 0.0],
        [2.0, 1.0, 0.0],
        [-2.0, 1.0, 0.0],
    ]
    batched = sess.call(
        "boolean_op",
        {
            "operation": "difference",
            "tools": [
                {
                    "kind": "cylinder",
                    "radius": 0.375,
                    "height": 2.0,
                    "segments": 12,
                    "center": center,
                }
                for center in hole_centers
            ],
            "output_prefix": "holes",
        },
    )["data"]
    assert batched.get("batched_single_pass") is True, f"expected batched single-pass boolean: {batched}"

    sess.call(
        "bevel_edges",
        {
            "target": "all",
            "width": 0.06,
            "segments": 1,
            "output_prefix": "chamfer",
        },
    )

    ix = sess.call("measure_geometry", {"mode": "intersections"})["data"]
    intersections = ix.get("intersections", [])
    assert len(intersections) == 0, f"expected 0 self-intersections, got {len(intersections)}"

    status = sess.call("inspect_scene", {"view": "status"})["data"]
    v, e, f = _extract_mesh_counts(status)
    assert f > 6, f"expected drilled + beveled flange with >6 faces, got {f}"
    metrics = f"V={v} F={f} holes={len(hole_centers)} single_pass=True ix=0"
    return metrics, {
        "vertices": v,
        "edges": e,
        "faces": f,
        "holes": len(hole_centers),
        "batched_single_pass": True,
        "intersections": 0,
    }


def bench_stepped_collar_solid(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """3. Circle with concentric center hole -> select top -> inset_faces(depth=0.5) stepped boss -> mesh_quality."""
    sess.call(
        "sketch_extrude",
        {
            "outer": {"kind": "circle", "radius": 2.5, "center": [0.0, 0.0], "segments": 24},
            "holes": [
                {"name": "bore", "kind": "circle", "radius": 0.75, "center": [0.0, 0.0], "segments": 24}
            ],
            "height": 1.0,
            "output_prefix": "collar",
        },
    )
    sel = sess.call(
        "select_geometry",
        {"name": "top", "normal": [0.0, 0.0, 1.0], "min_dot": 0.99},
    )["data"]
    assert int(sel.get("matched_count", 0)) >= 1, f"expected top face match, got {sel}"

    sess.call(
        "inset_faces",
        {
            "target": "$top",
            "distance": 0.35,
            "depth": 0.5,
            "output_prefix": "boss",
        },
    )
    quality = sess.call("check_quality", {"mode": "mesh_quality"})["data"]
    report = quality.get("report", quality)
    status = sess.call("inspect_scene", {"view": "status"})["data"]
    v, e, f = _extract_mesh_counts(status)
    assert f > 50, f"expected stepped collar with >50 faces, got {f}"
    metrics = f"V={v} F={f} quality_ok={bool(report)}"
    return metrics, {
        "vertices": v,
        "edges": e,
        "faces": f,
        "quality_keys": sorted(report.keys()) if isinstance(report, dict) else [],
    }


def bench_heatsink_fin_array(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """4. Fin box -> transform_or_pattern(linear_array) -> inspect_scene + render_preview(shading='normals')."""
    sess.call("build_primitive", {"kind": "box", "size": [0.3, 4.0, 2.5], "output_prefix": "fin"})
    sess.call(
        "transform_or_pattern",
        {
            "mode": "linear_array",
            "target": "all",
            "count": 6,
            "spacing": [0.8, 0.0, 0.0],
            "output_prefix": "fins",
        },
    )
    status = sess.call("inspect_scene", {"view": "status"})["data"]
    v, e, f = _extract_mesh_counts(status)
    assert f == 36, f"expected 6 fins x 6 faces = 36 faces, got {f}"

    preview = sess.call(
        "render_preview",
        {
            "format": "png",
            "view": "three_quarter",
            "size": 256,
            "wireframe": True,
            "annotate": True,
            "shading": "normals",
        },
    )
    png_bytes = _assert_png(preview["images"], "heatsink_fin_array")
    meta = preview["data"]
    assert meta.get("shading") == "normals", f"expected normals shading: {meta}"
    saved = sess.maybe_save_png("04_heatsink_fin_array_normals.png", png_bytes)
    metrics = f"V={v} F={f} fins=6 shading=normals PNG={len(png_bytes)}B"
    return metrics, {"vertices": v, "edges": e, "faces": f, "png_bytes": len(png_bytes), "preview": saved}


def bench_subdivided_organic_pod(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """5. Box -> select top -> extrude_faces -> subdivide_or_smooth(levels=2) -> check_quality(mesh_quality)."""
    sess.call("build_primitive", {"kind": "box", "size": [2.0, 2.0, 2.0], "output_prefix": "pod"})
    sel = sess.call(
        "select_geometry",
        {"name": "top", "normal": [0.0, 0.0, 1.0], "min_dot": 0.99},
    )["data"]
    assert int(sel.get("matched_count", 0)) == 1, f"expected 1 top face, got {sel}"

    sess.call(
        "extrude_faces",
        {
            "target": "$top",
            "distance": 1.5,
            "output_prefix": "crown",
        },
    )
    sess.call(
        "subdivide_or_smooth",
        {
            "levels": 2,
            "target": "all",
            "output_prefix": "smooth_pod",
        },
    )
    quality = sess.call("check_quality", {"mode": "mesh_quality"})["data"]
    report = quality.get("report", quality)
    status = sess.call("inspect_scene", {"view": "status"})["data"]
    v, e, f = _extract_mesh_counts(status)
    # 10 quad faces after 1 extrude -> 40 after level 1 -> 160 after level 2.
    assert f >= 160, f"expected >=160 faces after 2 subdivision levels, got {f}"
    metrics = f"V={v} F={f} levels=2 quality_ok={bool(report)}"
    return metrics, {"vertices": v, "edges": e, "faces": f, "levels": 2}


def bench_parallel_variant_trade_study(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """6. Box -> select top -> explore_variants (3 valid + 1 invalid) -> 2x2 PNG -> commit_edit winner."""
    sess.call("build_primitive", {"kind": "box", "size": [3.0, 3.0, 2.0], "output_prefix": "base"})

    if sess.has_tool("select_geometry"):
        sel = sess.call(
            "select_geometry",
            {"name": "top", "normal": [0.0, 0.0, 1.0], "min_dot": 0.99},
        )["data"]
        assert int(sel.get("matched_count", 0)) == 1, f"expected 1 top face, got {sel}"
    else:
        sess.call(
            "apply_operations",
            {
                "commands": [
                    {
                        "command": "select_normal",
                        "name": "top",
                        "normal": [0.0, 0.0, 1.0],
                        "min_dot": 0.99,
                    }
                ]
            },
        )

    use_steps = _supports_variant_steps(sess)
    if use_steps:
        variants = [
            {
                "name": "low_boss",
                "steps": [
                    {"op": "inset_faces", "target": "$top", "distance": 0.4, "depth": 0.5, "output_prefix": "low"},
                ],
            },
            {
                "name": "tall_boss",
                "steps": [
                    {"op": "inset_faces", "target": "$top", "distance": 0.5, "depth": 1.2, "output_prefix": "tall"},
                ],
            },
            {
                "name": "recessed_pocket",
                "steps": [
                    {"op": "inset_faces", "target": "$top", "distance": 0.35, "depth": -0.8, "output_prefix": "pocket"},
                ],
            },
            {
                "name": "invalid_over_inset",
                "steps": [
                    {"op": "inset_faces", "target": "$top", "distance": 5.0, "depth": 0.5, "output_prefix": "bad"},
                ],
            },
        ]
    else:
        variants = [
            {
                "name": "low_boss",
                "commands": [
                    {"command": "apply_to_selection", "name": "$top", "operation": {"kind": "inset", "distance": 0.4}, "output_prefix": "ins"},
                    {"command": "apply_to_selection", "name": "ins.inset", "operation": {"kind": "extrude", "offset": [0.0, 0.0, 0.5]}, "output_prefix": "boss"},
                ],
            },
            {
                "name": "tall_boss",
                "commands": [
                    {"command": "apply_to_selection", "name": "$top", "operation": {"kind": "inset", "distance": 0.5}, "output_prefix": "ins"},
                    {"command": "apply_to_selection", "name": "ins.inset", "operation": {"kind": "extrude", "offset": [0.0, 0.0, 1.2]}, "output_prefix": "boss"},
                ],
            },
            {
                "name": "recessed_pocket",
                "commands": [
                    {"command": "apply_to_selection", "name": "$top", "operation": {"kind": "inset", "distance": 0.35}, "output_prefix": "ins"},
                    {"command": "apply_to_selection", "name": "ins.inset", "operation": {"kind": "extrude", "offset": [0.0, 0.0, -0.8]}, "output_prefix": "pocket"},
                ],
            },
            {
                "name": "invalid_over_inset",
                "commands": [
                    {"command": "apply_to_selection", "name": "$top", "operation": {"kind": "inset", "distance": 5.0}, "output_prefix": "bad"},
                ],
            },
        ]

    explored = sess.call(
        "explore_variants",
        {
            "view": "three_quarter",
            "tile_size": 192,
            "wireframe": True,
            "variants": variants,
        },
    )
    png_bytes = _assert_png(explored["images"], "parallel_variant_trade_study")
    meta = explored["data"]
    assert meta.get("valid_count") == 3, f"expected 3 valid variants, got {meta}"
    assert meta.get("invalid_count") == 1, f"expected 1 invalid variant, got {meta}"
    assert meta.get("width") == 384 and meta.get("height") == 384, f"expected 2x2 384x384 grid, got {meta}"
    saved = sess.maybe_save_png("06_parallel_variant_trade_study.png", png_bytes)

    rows = meta["variants"]
    winner = next(row for row in rows if row["name"] == "tall_boss")
    assert winner["valid"] is True and isinstance(winner["token"], str)
    rejected = next(row for row in rows if row["name"] == "invalid_over_inset")
    assert rejected["valid"] is False and rejected["token"] is None

    committed = sess.call("commit_edit", {"token": winner["token"]})["data"]
    rev = committed.get("current_revision")
    assert isinstance(rev, int) and rev >= 2, f"unexpected committed revision: {committed}"
    metrics = f"3/4 valid, 2x2 PNG={len(png_bytes)}B, committed rev={rev} ({'steps' if use_steps else 'commands'})"
    return metrics, {
        "valid_count": meta["valid_count"],
        "invalid_count": meta["invalid_count"],
        "grid_size": [meta["width"], meta["height"]],
        "committed_revision": rev,
        "used_steps": use_steps,
        "preview": saved,
    }


def bench_multipart_asset_assembly(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """7. Asset mode -> 2 independent parts with rigid frame placement -> inspect_scene(status) -> export_glb."""
    begun = sess.call(
        "manage_asset_or_precise",
        {"namespace": "asset", "action": "begin"},
    )["data"]
    assert begun.get("geometry") == "local_parts_v1", f"unexpected asset mode: {begun}"

    part_base = {
        "version": 1,
        "parameters": {},
        "steps": [{"name": "body", "action": {"kind": "box", "size": [3.0, 2.0, 0.5]}}],
    }
    part_cap = {
        "version": 1,
        "parameters": {},
        "steps": [{"name": "body", "action": {"kind": "box", "size": [1.2, 1.2, 1.4]}}],
    }
    identity_rot = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
    sess.call(
        "apply_operations",
        {
            "commands": [
                {"command": "define_part", "name": "base_plate", "program": part_base},
                {"command": "define_part", "name": "sensor_mast", "program": part_cap},
                {
                    "command": "set_instances",
                    "instances": [
                        {
                            "name": "base_inst",
                            "part": "base_plate",
                            "placement": {
                                "kind": "frame",
                                "frame": {"translation": [0.0, 0.0, 0.0], "rotation": identity_rot},
                            },
                        },
                        {
                            "name": "mast_inst",
                            "part": "sensor_mast",
                            "placement": {
                                "kind": "frame",
                                "frame": {"translation": [0.0, 0.0, 0.95], "rotation": identity_rot},
                            },
                        },
                    ],
                },
            ]
        },
    )

    status = sess.call("inspect_scene", {"view": "status"})["data"]
    assert status.get("geometry") == "local_parts_v1"
    part_count = int(status.get("part_count", len(status.get("parts", {}))))
    instance_count = int(status.get("instance_count", len(status.get("instances", []))))
    assert part_count == 2, f"expected 2 parts, got {part_count} ({status})"
    assert instance_count == 2, f"expected 2 instances, got {instance_count} ({status})"

    glb_path = sess.work_dir / "multipart_assembly.glb"
    sess.call("export_mesh", {"action": "export_glb", "path": str(glb_path)})
    glb_bytes = glb_path.stat().st_size
    assert glb_bytes > 0, "exported GLB is empty"
    assert glb_path.read_bytes()[:4] == b"glTF", "exported GLB missing glTF header"

    metrics = f"parts={part_count} instances={instance_count} GLB={glb_bytes}B"
    return metrics, {"parts": part_count, "instances": instance_count, "glb_bytes": glb_bytes}


def bench_precision_f64_roundtrip(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """8. Simple parametric box program -> precise(begin, auto_bake=True) -> quantize_to_standard(1e-4) -> export_obj."""
    program = {
        "version": 1,
        "parameters": {
            "width": {"value": 4.0, "min": 1.0, "max": 20.0},
            "depth": {"value": 2.5, "min": 1.0, "max": 20.0},
            "height": {"value": 1.5, "min": 0.5, "max": 10.0},
        },
        "steps": [
            {
                "name": "body",
                "action": {
                    "kind": "box",
                    "size": [
                        {"parameter": "width"},
                        {"parameter": "depth"},
                        {"parameter": "height"},
                    ],
                },
            }
        ],
    }
    sess.call("define_or_edit_program", {"action": "define", "program": program})

    precise_begun = sess.call(
        "manage_asset_or_precise",
        {"namespace": "precise", "action": "begin", "params": {"auto_bake": True}},
    )["data"]
    assert precise_begun.get("geometry") == "precise_polygon_mesh_v1"
    assert precise_begun.get("auto_baked") is True

    quantized = sess.call(
        "manage_asset_or_precise",
        {
            "namespace": "precise",
            "action": "quantize_to_standard",
            "params": {"max_world_error": 1e-4},
        },
    )["data"]
    assert quantized.get("session_mode") == "ordinary"
    max_err = float(quantized.get("max_world_error", 1.0))
    assert max_err <= 1e-4, f"quantization error {max_err} exceeded 1e-4"

    obj_path = sess.work_dir / "precision_roundtrip.obj"
    sess.call("export_mesh", {"action": "export_obj", "path": str(obj_path)})
    obj_bytes = obj_path.stat().st_size
    assert obj_bytes > 0, "exported OBJ is empty"
    metrics = f"auto_baked=True max_err={max_err:.1e} V={quantized['vertices']} F={quantized['faces']} OBJ={obj_bytes}B"
    return metrics, {
        "max_world_error": max_err,
        "vertices": quantized["vertices"],
        "faces": quantized["faces"],
        "obj_bytes": obj_bytes,
    }


def bench_high_density_4096tri_spatial(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """9. 64x32 torus (2,048 quads = 4,096 tris) -> intersections + ray_cast + nearest + mesh_quality."""
    sess.call(
        "build_primitive",
        {
            "kind": "torus",
            "major_radius": 2.0,
            "minor_radius": 0.5,
            "segments": 64,
            "minor_segments": 32,
            "output_prefix": "torus",
        },
    )
    status = sess.call("inspect_scene", {"view": "status"})["data"]
    v, e, f = _extract_mesh_counts(status)
    tris = f * 2  # quad torus: 64 * 32 = 2,048 quads = 4,096 triangles
    assert f == 2048 and tris == 4096, f"expected 2048 quad faces (4096 tris), got F={f}"

    ix = sess.call("measure_geometry", {"mode": "intersections"})["data"]
    intersections = ix.get("intersections", [])
    assert len(intersections) == 0, f"expected 0 intersections on torus, got {len(intersections)}"

    ray = sess.call(
        "measure_geometry",
        {"mode": "ray_cast", "origin": [2.0, 0.0, 3.0], "direction": [0.0, 0.0, -1.0]},
    )["data"]
    assert ray.get("hit") is not None, f"expected ray_cast hit on torus, got {ray}"

    nearest = sess.call(
        "measure_geometry",
        {"mode": "nearest", "point": [2.0, 0.0, 2.0]},
    )["data"]
    assert nearest.get("hit") is not None, f"expected nearest surface hit, got {nearest}"

    quality = sess.call("check_quality", {"mode": "mesh_quality"})["data"]
    assert isinstance(quality.get("report"), dict), f"missing mesh_quality report: {quality}"

    metrics = f"V={v} F={f} ({tris} tris) ix=0 ray=hit nearest=hit"
    return metrics, {
        "vertices": v,
        "edges": e,
        "faces": f,
        "triangles": tris,
        "intersections": 0,
        "ray_hit": True,
        "nearest_hit": True,
    }


def bench_binary_checkpoint_persistence(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """10. Multi-step model -> save_binary vs save_compact -> load_binary -> undo + redo exact counts/revisions."""
    sess.call("build_primitive", {"kind": "box", "size": [4.0, 3.0, 2.0], "output_prefix": "base"})
    sess.call(
        "apply_operations",
        {
            "commands": [
                {"command": "select_normal", "name": "top", "normal": [0.0, 0.0, 1.0], "min_dot": 0.99},
                {
                    "command": "apply_to_selection",
                    "name": "$top",
                    "operation": {"kind": "inset", "distance": 0.5},
                    "output_prefix": "ins1",
                },
            ]
        },
    )
    sess.call(
        "apply_operations",
        {
            "commands": [
                {
                    "command": "apply_to_selection",
                    "name": "ins1.inset",
                    "operation": {"kind": "extrude", "offset": [0.0, 0.0, 0.8]},
                    "output_prefix": "boss1",
                }
            ]
        },
    )
    sess.call(
        "apply_operations",
        {
            "commands": [
                {
                    "command": "apply_to_selection",
                    "name": "boss1.top",
                    "operation": {"kind": "inset", "distance": 0.3},
                    "output_prefix": "ins2",
                },
                {
                    "command": "apply_to_selection",
                    "name": "ins2.inset",
                    "operation": {"kind": "extrude", "offset": [0.0, 0.0, 0.4]},
                    "output_prefix": "boss2",
                },
            ]
        },
    )

    before = sess.call("inspect_scene", {"view": "status"})["data"]
    rev_before = before["revision"]
    counts_before = _extract_mesh_counts(before)

    bin_path = sess.work_dir / "checkpoint.gbin"
    json_path = sess.work_dir / "checkpoint.json"
    saved_bin = sess.call("export_mesh", {"action": "save_binary", "path": str(bin_path)})["data"]
    saved_json = sess.call("export_mesh", {"action": "save_compact", "path": str(json_path)})["data"]
    assert saved_bin.get("encoding") == "binary_v3"
    assert saved_json.get("encoding") == "compact_json"

    bin_size = bin_path.stat().st_size
    json_size = json_path.stat().st_size
    assert bin_size > 0 and json_size > 0
    ratio = bin_size / json_size

    loaded = sess.call("export_mesh", {"action": "load_binary", "path": str(bin_path), "detail": "compact"})["data"]
    assert loaded.get("revision") == rev_before, f"loaded rev {loaded.get('revision')} != {rev_before}"
    assert _extract_mesh_counts(loaded) == counts_before, (
        f"loaded counts {_extract_mesh_counts(loaded)} != {counts_before}"
    )

    undone = sess.call("undo_redo", {"action": "undo"})["data"]
    counts_undo = _extract_mesh_counts(undone)
    assert counts_undo[2] < counts_before[2], f"undo did not reduce faces: {counts_undo} vs {counts_before}"

    redone = sess.call("undo_redo", {"action": "redo"})["data"]
    counts_redo = _extract_mesh_counts(redone)
    assert counts_redo == counts_before, f"redo counts {counts_redo} != {counts_before}"
    assert redone.get("revision") == rev_before + 2, f"unexpected redo revision: {redone}"

    metrics = f"bin={bin_size}B vs json={json_size}B ({ratio:.2f}x) rev={rev_before} undo/redo exact"
    return metrics, {
        "binary_bytes": bin_size,
        "compact_json_bytes": json_size,
        "size_ratio": round(ratio, 4),
        "revision_before": rev_before,
        "revision_after_redo": redone.get("revision"),
        "counts_before": list(counts_before),
        "counts_after_undo": list(counts_undo),
        "counts_after_redo": list(counts_redo),
    }


def bench_revolved_stepped_vessel(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """11. Revolve a stepped nozzle/vessel profile + perspective SSAA/AO preview."""
    sess.call(
        "revolve_profile",
        {
            "points": [
                [0.8, 0.0],
                [1.4, 0.0],
                [1.4, 0.5],
                [1.0, 1.2],
                [1.3, 2.0],
                [0.9, 2.5],
                [0.6, 2.5],
                [0.6, 0.4],
                [0.8, 0.4],
            ],
            "segments": 24,
            "angle_deg": 360.0,
            "output_prefix": "vessel",
        },
    )
    ix = sess.call("measure_geometry", {"mode": "intersections"})["data"]
    assert len(ix.get("intersections", [])) == 0, f"revolve intersections: {ix}"
    preview = sess.call(
        "render_preview",
        {
            "format": "png",
            "view": "three_quarter",
            "size": 256,
            "wireframe": True,
            "annotate": True,
            "perspective": True,
            "aa": True,
            "ao": True,
        },
    )
    png_bytes = _assert_png(preview["images"], "revolved_stepped_vessel")
    saved = sess.maybe_save_png("11_revolved_stepped_vessel.png", png_bytes)
    status = sess.call("inspect_scene", {"view": "status"})["data"]
    v, e, f = _extract_mesh_counts(status)
    assert f >= 100, f"expected revolved vessel with >=100 faces, got {f}"
    metrics = f"V={v} F={f} persp+SSAA+AO PNG={len(png_bytes)}B ix=0"
    return metrics, {"vertices": v, "edges": e, "faces": f, "png_bytes": len(png_bytes), "preview": saved}


def bench_lofted_duct_transition(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """12. Loft rectangle -> rounded_rectangle -> circle transition duct + render."""
    sess.call(
        "loft_sections",
        {
            "sections": [
                {
                    "outer": {"kind": "rectangle", "size": [3.0, 2.0]},
                    "origin": [0.0, 0.0, 0.0],
                },
                {
                    "outer": {"kind": "rounded_rectangle", "size": [2.2, 2.2], "radius": 0.4, "segments": 4},
                    "origin": [0.0, 0.0, 1.8],
                },
                {
                    "outer": {"kind": "circle", "radius": 1.0, "segments": 16},
                    "origin": [0.0, 0.0, 3.6],
                },
            ],
            "capped": True,
            "output_prefix": "duct",
        },
    )
    ix = sess.call("measure_geometry", {"mode": "intersections"})["data"]
    assert len(ix.get("intersections", [])) == 0, f"loft intersections: {ix}"
    preview = sess.call(
        "render_preview",
        {
            "format": "png",
            "view": "three_quarter",
            "size": 256,
            "wireframe": True,
            "annotate": True,
            "aa": True,
            "ao": True,
        },
    )
    png_bytes = _assert_png(preview["images"], "lofted_duct_transition")
    saved = sess.maybe_save_png("12_lofted_duct_transition.png", png_bytes)
    status = sess.call("inspect_scene", {"view": "status"})["data"]
    v, e, f = _extract_mesh_counts(status)
    assert f >= 34, f"expected lofted duct with >=34 faces, got {f}"
    metrics = f"V={v} F={f} sections=3 PNG={len(png_bytes)}B ix=0"
    return metrics, {"vertices": v, "edges": e, "faces": f, "png_bytes": len(png_bytes), "preview": saved}


def bench_swept_3d_pipe(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """13. Sweep circular profile along a 3D multi-segment bent path + intersection audit."""
    sess.call(
        "sweep_profile",
        {
            "profile": {"kind": "circle", "radius": 0.35, "segments": 16},
            "path": [
                [0.0, 0.0, 0.0],
                [0.0, 0.0, 2.0],
                [1.5, 0.0, 3.5],
                [3.5, 1.0, 3.5],
            ],
            "closed": False,
            "capped": True,
            "output_prefix": "pipe",
        },
    )
    ix = sess.call("measure_geometry", {"mode": "intersections"})["data"]
    assert len(ix.get("intersections", [])) == 0, f"sweep intersections: {ix}"
    status = sess.call("inspect_scene", {"view": "status"})["data"]
    v, e, f = _extract_mesh_counts(status)
    assert f >= 40, f"expected swept pipe with >=40 faces, got {f}"
    metrics = f"V={v} F={f} path_pts=4 ix=0"
    return metrics, {"vertices": v, "edges": e, "faces": f, "intersections": 0}


def bench_shelled_enclosure_cutaway(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """14. Hollow open-top enclosure via shell_solid + coral cross-section cutaway PNG."""
    sess.call("build_primitive", {"kind": "box", "size": [4.0, 3.0, 2.0], "output_prefix": "housing"})
    sel = sess.call(
        "select_geometry",
        {"name": "top", "normal": [0.0, 0.0, 1.0], "min_dot": 0.99},
    )["data"]
    assert int(sel.get("matched_count", 0)) == 1
    sess.call(
        "shell_solid",
        {
            "thickness": 0.25,
            "open_faces": "$top",
            "direction": "inward",
            "output_prefix": "shelled",
        },
    )
    ix = sess.call("measure_geometry", {"mode": "intersections"})["data"]
    assert len(ix.get("intersections", [])) == 0, f"shell intersections: {ix}"
    preview = sess.call(
        "render_preview",
        {
            "format": "png",
            "view": "three_quarter",
            "size": 256,
            "wireframe": True,
            "annotate": True,
            "aa": True,
            "ao": True,
            "section_plane": {"origin": [0.0, 0.0, 0.0], "normal": [0.0, -1.0, 0.0]},
        },
    )
    png_bytes = _assert_png(preview["images"], "shelled_enclosure_cutaway")
    saved = sess.maybe_save_png("14_shelled_enclosure_cutaway.png", png_bytes)
    status = sess.call("inspect_scene", {"view": "status"})["data"]
    v, e, f = _extract_mesh_counts(status)
    assert f >= 14, f"expected shelled open-top box with >=14 faces, got {f}"
    metrics = f"V={v} F={f} t=0.25 cutaway PNG={len(png_bytes)}B ix=0"
    return metrics, {"vertices": v, "edges": e, "faces": f, "png_bytes": len(png_bytes), "preview": saved}


def bench_angled_plane_cut_section(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """15. Angled plane_cut with automatic cap + intersection check."""
    sess.call("build_primitive", {"kind": "box", "size": [3.0, 3.0, 3.0], "output_prefix": "block"})
    sess.call(
        "plane_cut",
        {
            "origin": [0.0, 0.0, 0.25],
            "normal": [0.35, 0.2, 1.0],
            "keep": "negative",
            "cap": True,
            "cap_material": 2,
            "output_prefix": "sliced",
        },
    )
    ix = sess.call("measure_geometry", {"mode": "intersections"})["data"]
    assert len(ix.get("intersections", [])) == 0, f"plane_cut intersections: {ix}"
    status = sess.call("inspect_scene", {"view": "status"})["data"]
    v, e, f = _extract_mesh_counts(status)
    assert f >= 6, f"expected capped plane_cut solid, got {f}"
    metrics = f"V={v} F={f} capped=True ix=0"
    return metrics, {"vertices": v, "edges": e, "faces": f, "intersections": 0}


def bench_game_prop_pbr_uv_lod_collision_glb(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """16. Beveled tapered game prop -> 2 PBR materials -> smart UVs -> QEM LODs -> convex hull -> bundled GLB."""
    sess.call(
        "sketch_extrude",
        {
            "outer": {
                "kind": "rounded_rectangle",
                "size": [2.0, 2.0],
                "radius": 0.25,
                "segments": 4,
            },
            "height": 1.6,
            "output_prefix": "crate",
        },
    )
    sess.call(
        "bevel_edges",
        {
            "target": "$crate.edges.top_outer",
            "width": 0.1,
            "segments": 1,
            "output_prefix": "top_bevel",
        },
    )
    sess.call(
        "deform_mesh",
        {
            "mode": "taper",
            "axis": "z",
            "factor": 0.88,
            "auto_triangulate": True,
        },
    )
    ix = sess.call("measure_geometry", {"mode": "intersections"})["data"]
    assert len(ix.get("intersections", [])) == 0, f"deform_mesh intersections: {ix}"

    sess.call(
        "assign_material",
        {
            "name": "painted_steel",
            "target": "all",
            "base_color": [0.22, 0.28, 0.34, 1.0],
            "metallic": 0.85,
            "roughness": 0.35,
        },
    )
    sel = sess.call(
        "select_geometry",
        {"name": "top_faces", "normal": [0.0, 0.0, 1.0], "min_dot": 0.9},
    )["data"]
    assert int(sel.get("matched_count", 0)) >= 1, f"expected top face match, got {sel}"

    mat2 = sess.call(
        "assign_material",
        {
            "name": "emissive_core",
            "target": "$top_faces",
            "base_color": [0.1, 0.8, 1.0, 1.0],
            "metallic": 0.0,
            "roughness": 0.2,
            "emissive": [0.2, 0.8, 1.0],
        },
    )["data"]
    assert int(mat2.get("total_materials", 0)) == 2, f"expected 2 materials, got {mat2}"

    uv = sess.call(
        "unwrap_and_pack_uvs",
        {
            "mode": "smart",
            "angle_limit_deg": 45.0,
            "margin": 0.02,
            "texture_size": 1024,
        },
    )["data"]
    uv_report = uv.get("uv_report") or {}
    assert int(uv_report.get("overlap_count", -1)) == 0, f"expected 0 UV overlaps: {uv}"
    assert int(uv_report.get("out_of_tile_count", -1)) == 0, f"expected 0 out-of-tile UVs: {uv}"

    lod_resp = sess.call(
        "generate_lods",
        {
            "ratios": [0.6, 0.35],
            "method": "qem",
        },
    )["data"]
    lods = lod_resp.get("lods") or []
    assert len(lods) == 2, f"expected 2 generated LODs, got {lod_resp}"

    def _lod_tris(entry: dict[str, Any]) -> int:
        for key in ("triangles", "actual_triangles", "triangle_count"):
            if key in entry and entry[key] is not None:
                return int(entry[key])
        raise AssertionError(f"missing triangle count in LOD entry: {entry}")

    source_tris = int(
        lod_resp.get("source_triangles") or lod_resp.get("source_triangle_count") or 0
    )
    if source_tris == 0:
        full_status = sess.call("inspect_scene", {"view": "full"})["data"]
        source_tris = int((full_status.get("mesh") or {}).get("triangles", 0))
    lod1_tris = _lod_tris(lods[0])
    lod2_tris = _lod_tris(lods[1])
    assert 0 < lod2_tris < lod1_tris < source_tris, (
        f"expected strictly decreasing LOD triangles (source={source_tris}, lod1={lod1_tris}, lod2={lod2_tris})"
    )

    hull = sess.call(
        "build_collision_hull",
        {
            "mode": "convex_hull",
            "name_prefix": "kiln_crate",
        },
    )["data"]
    assert int(hull.get("collider_count", 0)) == 1, f"expected 1 convex collider: {hull}"
    containment = float(hull.get("containment_ratio", 0.0))
    assert containment >= 0.999, f"expected containment_ratio >= 0.999, got {containment} ({hull})"

    glb_path = sess.work_dir / "kiln_crate.glb"
    exported = sess.call(
        "export_mesh",
        {
            "action": "export_glb",
            "path": str(glb_path),
            "asset_name": "kiln_crate",
            "include_lods": True,
            "include_colliders": True,
        },
    )["data"]
    glb_bytes = glb_path.stat().st_size
    assert glb_bytes > 0, "exported GLB is empty"
    assert glb_path.read_bytes()[:4] == b"glTF", "exported GLB missing glTF header"
    assert exported.get("bundled") is True, f"expected bundled=True: {exported}"
    assert int(exported.get("lod_count", 0)) == 3, f"expected lod_count=3: {exported}"
    assert int(exported.get("collider_count", 0)) >= 1, f"expected collider_count>=1: {exported}"
    assert int(exported.get("material_count", 0)) == 2, f"expected material_count=2: {exported}"
    assert exported.get("has_tangents") is True, f"expected has_tangents=True: {exported}"

    metrics = (
        f"LODs={source_tris}->{lod1_tris}->{lod2_tris} tris, "
        f"UV_ov=0, contain={containment:.3f}, GLB={glb_bytes}B ix=0"
    )
    return metrics, {
        "source_triangles": source_tris,
        "lod_triangles": [lod1_tris, lod2_tris],
        "uv_overlaps": 0,
        "uv_charts": int(uv_report.get("chart_count", 0)),
        "containment_ratio": containment,
        "glb_bytes": glb_bytes,
        "intersections": 0,
    }


def bench_world_kit_and_baked_pbr_asset(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """17. Beveled auto-smoothed prop with baked PBR maps + LODs + collider + embedded GLB, plus roof & terrain."""
    sess.call(
        "sketch_extrude",
        {
            "outer": {
                "kind": "rounded_rectangle",
                "size": [1.6, 1.2],
                "radius": 0.2,
                "segments": 6,
            },
            "height": 1.0,
            "output_prefix": "prop",
        },
    )
    sess.call(
        "bevel_edges",
        {
            "target": "$prop.edges.top_outer",
            "width": 0.06,
            "segments": 1,
            "output_prefix": "top_bevel",
        },
    )
    sess.call(
        "boolean_op",
        {
            "operation": "difference",
            "tool": {
                "kind": "box",
                "size": [0.8, 0.5, 0.2],
                "center": [0.0, 0.0, 1.0],
            },
            "output_prefix": "top_pocket",
        },
    )
    smooth = sess.call("set_auto_smooth", {"angle_deg": 35.0})["data"]
    assert int(smooth.get("smooth_faces", 0)) > 0, f"expected smooth_faces > 0: {smooth}"
    assert int(smooth.get("sharp_edges", 0)) > 0, f"expected sharp_edges > 0: {smooth}"
    assert int(smooth.get("soft_edges", 0)) > 0, f"expected soft_edges > 0: {smooth}"

    sess.call(
        "assign_material",
        {
            "name": "painted_metal",
            "target": "all",
            "base_color": [0.3, 0.35, 0.4, 1.0],
            "metallic": 0.8,
            "roughness": 0.35,
        },
    )
    uv = sess.call(
        "unwrap_and_pack_uvs",
        {
            "mode": "smart",
            "angle_limit_deg": 45.0,
            "margin": 0.02,
        },
    )["data"]
    uv_report = uv.get("uv_report") or {}
    assert int(uv_report.get("overlap_count", -1)) == 0, f"expected 0 UV overlaps: {uv}"

    bake_dir = sess.work_dir / "baked_maps"
    bake_dir.mkdir(parents=True, exist_ok=True)
    baked = sess.call(
        "bake_pbr_maps",
        {
            "resolution": 128,
            "ao_samples": 8,
            "output_dir": str(bake_dir),
        },
    )["data"]
    coverage = float(baked.get("coverage", 0.0))
    mean_ao = float(baked.get("mean_ao", 0.0))
    assert coverage > 0.2, f"expected baked coverage > 0.2, got {coverage}: {baked}"
    assert 0.1 < mean_ao < 1.0, f"expected 0.1 < mean_ao < 1.0, got {mean_ao}: {baked}"
    maps = baked.get("maps") or {}
    assert int(maps.get("ao_bytes", 0)) > 100, f"expected ao_bytes > 100: {baked}"
    assert int(maps.get("curvature_bytes", 0)) > 100, f"expected curvature_bytes > 100: {baked}"
    assert int(maps.get("normal_bytes", 0)) > 100, f"expected normal_bytes > 100: {baked}"

    lods_resp = sess.call("generate_lods", {"ratios": [0.6, 0.35], "method": "qem"})["data"]
    assert len(lods_resp.get("lods") or []) == 2, f"expected 2 generated LODs: {lods_resp}"

    hull = sess.call(
        "build_collision_hull",
        {"mode": "convex_hull", "name_prefix": "baked_prop"},
    )["data"]
    assert int(hull.get("collider_count", 0)) == 1, f"expected 1 convex collider: {hull}"

    glb_path = sess.work_dir / "baked_prop.glb"
    exported = sess.call(
        "export_mesh",
        {
            "action": "export_glb",
            "path": str(glb_path),
            "asset_name": "baked_prop",
            "include_lods": True,
            "include_colliders": True,
        },
    )["data"]
    assert exported.get("bundled") is True, f"expected bundled=True: {exported}"
    glb_data = glb_path.read_bytes()
    assert len(glb_data) >= 20 and glb_data[:4] == b"glTF", "invalid GLB header"
    json_len = struct.unpack_from("<I", glb_data, 12)[0]
    assert glb_data[16:20] == b"JSON", "expected JSON chunk in GLB"
    gltf = json.loads(glb_data[20 : 20 + json_len].decode("utf-8"))
    images = gltf.get("images") or []
    textures = gltf.get("textures") or []
    materials = gltf.get("materials") or []
    assert len(images) >= 2, f"expected >=2 embedded GLB images, got {len(images)}"
    assert len(textures) >= 2, f"expected >=2 embedded GLB textures, got {len(textures)}"
    assert materials and isinstance((materials[0].get("occlusionTexture") or {}).get("index"), int), (
        f"expected embedded occlusionTexture on materials[0]: {materials}"
    )
    assert isinstance((materials[0].get("normalTexture") or {}).get("index"), int), (
        f"expected embedded normalTexture on materials[0]: {materials}"
    )

    # Verify world-building verbs in clean sessions: build_architecture(roof) & build_terrain(heightfield).
    with McpClient(binary=sess.binary, reference=True, timeout=60.0) as arch_client:
        arch_sess = BenchSession(
            arch_client,
            work_dir=sess.work_dir,
            preview_dir=None,
            binary=sess.binary,
        )
        arch_sess.call("build_architecture", {"kind": "roof", "style": "gable", "output_prefix": "roof"})
        roof_status = arch_sess.call("inspect_scene", {"view": "status"})["data"]
        _, _, roof_faces = _extract_mesh_counts(roof_status)
        assert roof_faces > 0, f"expected roof faces > 0: {roof_status}"
        sess.tool_calls += arch_sess.tool_calls

    with McpClient(binary=sess.binary, reference=True, timeout=60.0) as terrain_client:
        terrain_sess = BenchSession(
            terrain_client,
            work_dir=sess.work_dir,
            preview_dir=None,
            binary=sess.binary,
        )
        terrain_sess.call(
            "build_terrain",
            {
                "kind": "heightfield",
                "preset": "rolling_hills",
                "size": [12.0, 12.0],
                "divisions": [8, 8],
                "output_prefix": "terrain",
            },
        )
        terrain_status = terrain_sess.call("inspect_scene", {"view": "status"})["data"]
        _, _, terrain_faces = _extract_mesh_counts(terrain_status)
        assert terrain_faces > 0, f"expected terrain faces > 0: {terrain_status}"
        sess.tool_calls += terrain_sess.tool_calls

    metrics = (
        f"AO={mean_ao:.3f} cov={coverage:.2f} imgs={len(images)} "
        f"GLB={len(glb_data)}B roofF={roof_faces} terrainF={terrain_faces}"
    )
    return metrics, {
        "mean_ao": round(mean_ao, 4),
        "coverage": round(coverage, 4),
        "embedded_images": len(images),
        "embedded_textures": len(textures),
        "glb_bytes": len(glb_data),
        "roof_faces": roof_faces,
        "terrain_faces": terrain_faces,
    }


def bench_sculpted_rock_and_high_to_low_bake(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """18. Sculpted high-poly rock -> capture_high_poly -> undo to low-poly -> high-to-low normal/AO bake -> GLB."""
    sess.call("build_primitive", {"kind": "box", "size": [1.0, 1.0, 1.0]})
    sess.call("subdivide_or_smooth", {"levels": 2})
    low_status = sess.call("inspect_scene", {"view": "status"})["data"]
    low_v, _, low_f = _extract_mesh_counts(low_status)

    sess.call("subdivide_or_smooth", {"levels": 1})
    sess.call(
        "sculpt_noise",
        {
            "kind": "rock_facet",
            "amplitude": 0.07,
            "frequency": 2.4,
            "octaves": 4,
            "seed": 42,
            "symmetry": "x",
        },
    )
    sess.call(
        "sculpt_stroke",
        {
            "brush": "crease",
            "stroke": [[0.25, -0.2, 0.52], [0.25, 0.2, 0.52]],
            "radius": 0.32,
            "strength": 0.35,
            "symmetry": "x",
        },
    )

    ix = sess.call("measure_geometry", {"mode": "intersections"})["data"]
    assert len(ix.get("intersections", [])) == 0, f"sculpted high-poly intersections: {ix}"

    captured = sess.call("bake_pbr_maps", {"action": "capture_high_poly"})["data"]
    assert captured.get("captured_revision") is not None, f"missing captured_revision: {captured}"
    high_v = int(captured.get("vertices", 0))
    assert high_v > 200, f"expected captured high-poly vertices > 200, got {high_v}: {captured}"

    # Undo the 3 high-poly steps (subdivide(1), sculpt_noise, sculpt_stroke) back to low-poly.
    for _ in range(3):
        sess.call("undo_redo", {"action": "undo"})
    after_undo = sess.call("inspect_scene", {"view": "status"})["data"]
    undo_v, _, undo_f = _extract_mesh_counts(after_undo)
    assert undo_v == low_v and undo_f == low_f, (
        f"expected undo to restore low-poly counts ({low_v}V/{low_f}F), got ({undo_v}V/{undo_f}F)"
    )
    assert (after_undo.get("game_assets") or {}).get("has_high_poly") is True, (
        f"expected game_assets.has_high_poly=True after undo: {after_undo}"
    )

    sess.call("set_auto_smooth", {"angle_deg": 45.0})
    sess.call(
        "assign_material",
        {
            "name": "boulder_rock",
            "target": "all",
            "base_color": [0.42, 0.40, 0.37, 1.0],
            "metallic": 0.05,
            "roughness": 0.85,
        },
    )
    uv = sess.call(
        "unwrap_and_pack_uvs",
        {
            "mode": "smart",
            "angle_limit_deg": 45.0,
            "margin": 0.02,
        },
    )["data"]
    uv_report = uv.get("uv_report") or {}
    assert int(uv_report.get("overlap_count", -1)) == 0, f"expected 0 UV overlaps: {uv}"

    bake_dir = sess.work_dir / "high_to_low_maps"
    bake_dir.mkdir(parents=True, exist_ok=True)
    baked = sess.call(
        "bake_pbr_maps",
        {
            "use_high_poly": True,
            "resolution": 128,
            "ao_samples": 8,
            "output_dir": str(bake_dir),
        },
    )["data"]
    assert baked.get("high_to_low") is True, f"expected high_to_low=True: {baked}"
    coverage = float(baked.get("coverage", 0.0))
    assert coverage > 0.2, f"expected baked coverage > 0.2, got {coverage}: {baked}"
    maps = baked.get("maps") or {}
    assert int(maps.get("ao_bytes", 0)) > 100, f"expected ao_bytes > 100: {baked}"
    assert int(maps.get("normal_bytes", 0)) > 100, f"expected normal_bytes > 100: {baked}"

    hull = sess.call(
        "build_collision_hull",
        {"mode": "convex_hull", "name_prefix": "boulder"},
    )["data"]
    assert int(hull.get("collider_count", 0)) == 1, f"expected 1 convex collider: {hull}"
    containment = float(hull.get("containment_ratio", 0.0))
    assert containment >= 0.999, f"expected containment_ratio >= 0.999, got {containment}: {hull}"

    glb_path = sess.work_dir / "boulder.glb"
    exported = sess.call(
        "export_mesh",
        {
            "action": "export_glb",
            "path": str(glb_path),
            "asset_name": "boulder",
            "include_colliders": True,
        },
    )["data"]
    assert exported.get("bundled") is True, f"expected bundled=True: {exported}"
    glb_data = glb_path.read_bytes()
    assert len(glb_data) >= 20 and glb_data[:4] == b"glTF", "invalid GLB header"
    json_len = struct.unpack_from("<I", glb_data, 12)[0]
    assert glb_data[16:20] == b"JSON", "expected JSON chunk in GLB"
    gltf = json.loads(glb_data[20 : 20 + json_len].decode("utf-8"))
    images = gltf.get("images") or []
    materials = gltf.get("materials") or []
    nodes = gltf.get("nodes") or []
    node_names = [n.get("name") for n in nodes if isinstance(n, dict)]
    assert len(images) == 2, f"expected 2 embedded GLB images (AO + normal), got {len(images)}"
    assert materials and isinstance((materials[0].get("occlusionTexture") or {}).get("index"), int), (
        f"expected embedded occlusionTexture on materials[0]: {materials}"
    )
    assert isinstance((materials[0].get("normalTexture") or {}).get("index"), int), (
        f"expected embedded normalTexture on materials[0]: {materials}"
    )
    assert "UCX_boulder_0" in node_names, f"missing UCX_boulder_0 node: {node_names}"

    metrics = (
        f"hi={high_v}V->lo={low_v}V h2l=True cov={coverage:.2f} "
        f"imgs={len(images)} contain={containment:.3f} GLB={len(glb_data)}B ix=0"
    )
    return metrics, {
        "high_poly_vertices": high_v,
        "low_poly_vertices": low_v,
        "low_poly_faces": low_f,
        "high_to_low": True,
        "coverage": round(coverage, 4),
        "embedded_images": len(images),
        "containment_ratio": containment,
        "glb_bytes": len(glb_data),
        "intersections": 0,
    }


def bench_multiparts_assembly_clearance_stl_3mf(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """19. Beveled base -> subdivide_or_smooth + STL/3MF/GEOMBIN1 -> assemble_parts (3 instances, mate_above, clearance, GLB+3MF)."""
    sess.call("build_primitive", {"kind": "box", "size": [40.0, 40.0, 6.0], "output_prefix": "base"})
    sess.call(
        "bevel_edges",
        {
            "target": "all",
            "width": 0.8,
            "segments": 1,
            "output_prefix": "base_chamfer",
        },
    )
    sess.call(
        "subdivide_or_smooth",
        {
            "levels": 1,
            "target": "all",
            "output_prefix": "base_smooth",
        },
    )
    ix = sess.call("measure_geometry", {"mode": "intersections"})["data"]
    assert len(ix.get("intersections", [])) == 0, f"expected 0 self-intersections on beveled base: {ix}"

    stl_path = sess.work_dir / "base_smooth.stl"
    sess.call("export_mesh", {"action": "export_stl", "path": str(stl_path)})
    stl_data = stl_path.read_bytes()
    assert len(stl_data) >= 84, f"binary STL too short ({len(stl_data)} bytes)"
    stl_tris = struct.unpack_from("<I", stl_data, 80)[0]
    assert stl_tris > 0, f"expected positive binary STL triangle count, got {stl_tris}"
    expected_stl_bytes = 84 + 50 * stl_tris
    assert len(stl_data) == expected_stl_bytes, (
        f"binary STL byte length {len(stl_data)} != 84 + 50 * {stl_tris} ({expected_stl_bytes})"
    )

    part_3mf_path = sess.work_dir / "base_smooth.3mf"
    sess.call(
        "export_mesh",
        {"action": "export_3mf", "path": str(part_3mf_path), "unit": "millimeter"},
    )
    assert zipfile.is_zipfile(part_3mf_path), "single-part 3MF is not a valid ZIP archive"
    with zipfile.ZipFile(part_3mf_path, "r") as zf:
        part_names = set(zf.namelist())
        assert "[Content_Types].xml" in part_names and "3D/3dmodel.model" in part_names, (
            f"single-part 3MF missing required OPC entries: {sorted(part_names)}"
        )
        part_xml = zf.read("3D/3dmodel.model").decode("utf-8")
        assert 'unit="millimeter"' in part_xml, "single-part 3MF missing millimeter unit"
        assert part_xml.count("<object ") == 1, (
            f"expected 1 object in single-part 3MF, got {part_xml.count('<object ')}"
        )

    base_gbin = sess.work_dir / "base_smooth.gbin"
    saved_bin = sess.call("export_mesh", {"action": "save_binary", "path": str(base_gbin)})["data"]
    assert saved_bin.get("encoding") == "binary_v3", f"unexpected checkpoint encoding: {saved_bin}"
    assert base_gbin.stat().st_size > 0, "saved GEOMBIN1 checkpoint is empty"

    asm_glb_path = sess.work_dir / "stacked_assembly.glb"
    asm_3mf_path = sess.work_dir / "stacked_assembly.3mf"
    asm = sess.call(
        "assemble_parts",
        {
            "parts": [
                {
                    "name": "base",
                    "source": "checkpoint",
                    "checkpoint_path": str(base_gbin),
                },
                {
                    "name": "lid",
                    "source": "primitive",
                    "primitive": {"kind": "box", "size": [36.0, 36.0, 4.0]},
                },
                {
                    "name": "boss",
                    "source": "primitive",
                    "primitive": {"kind": "cylinder", "radius": 6.0, "height": 8.0, "segments": 16},
                },
            ],
            "instances": [
                {"name": "base", "part": "base", "translation": [0.0, 0.0, 0.0]},
                {"name": "lid", "part": "lid", "mate_above": {"target": "base", "gap": 0.5}},
                {"name": "boss", "part": "boss", "mate_above": {"target": "lid", "gap": 0.5}},
            ],
            "minimum_clearance": 0.1,
            "export_glb_path": str(asm_glb_path),
            "export_3mf_path": str(asm_3mf_path),
            "unit": "millimeter",
        },
    )["data"]
    assert asm.get("all_clear") is True, f"expected all_clear=True: {asm}"
    clearances = asm.get("clearances") or []
    assert len(clearances) == 3, f"expected 3 clearance pairs, got {len(clearances)}: {asm}"
    for pair in clearances:
        assert pair.get("clearance_pass") is True, f"clearance pair failed: {pair}"

    glb_data = asm_glb_path.read_bytes()
    assert len(glb_data) >= 20 and glb_data[:4] == b"glTF", "invalid assembly GLB header"
    json_len = struct.unpack_from("<I", glb_data, 12)[0]
    assert glb_data[16:20] == b"JSON", "expected JSON chunk in assembly GLB"
    gltf = json.loads(glb_data[20 : 20 + json_len].decode("utf-8"))
    nodes = gltf.get("nodes") or []
    assert len(nodes) >= 3, f"expected >=3 GLB nodes in assembly, got {len(nodes)}"

    assert zipfile.is_zipfile(asm_3mf_path), "assembly 3MF is not a valid ZIP archive"
    with zipfile.ZipFile(asm_3mf_path, "r") as zf:
        asm_names = set(zf.namelist())
        assert "[Content_Types].xml" in asm_names and "3D/3dmodel.model" in asm_names, (
            f"assembly 3MF missing required OPC entries: {sorted(asm_names)}"
        )
        asm_xml = zf.read("3D/3dmodel.model").decode("utf-8")
        assert 'unit="millimeter"' in asm_xml, "assembly 3MF missing millimeter unit"
        asm_objects = asm_xml.count("<object ")
        assert asm_objects == 3, f"expected 3 objects in assembly 3MF, got {asm_objects}"

    asm_3mf_bytes = asm_3mf_path.stat().st_size
    metrics = (
        f"STL={stl_tris}tris({len(stl_data)}B) all_clear=True pairs={len(clearances)} "
        f"GLB={len(glb_data)}B 3MF={asm_3mf_bytes}B(obj={asm_objects})"
    )
    return metrics, {
        "stl_triangles": stl_tris,
        "stl_bytes": len(stl_data),
        "all_clear": True,
        "clearance_pairs": len(clearances),
        "glb_bytes": len(glb_data),
        "glb_nodes": len(nodes),
        "threemf_bytes": asm_3mf_bytes,
        "threemf_objects": asm_objects,
    }


def bench_import_repair_and_reauthor_asset(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """20. Export PBR beveled box (.stl/.glb/.3mf) -> import_mesh(.glb, stored & DEFLATE .3mf) -> import broken 5-face OBJ -> repair_mesh -> bevel & export .stl."""
    sess.call("build_primitive", {"kind": "box", "size": [4.0, 4.0, 2.0], "output_prefix": "stock"})
    sess.call(
        "bevel_edges",
        {
            "target": "all",
            "width": 0.2,
            "segments": 1,
            "output_prefix": "beveled",
        },
    )
    sess.call(
        "assign_material",
        {
            "name": "hull",
            "target": "all",
            "base_color": [0.22, 0.28, 0.34, 1.0],
            "metallic": 0.85,
            "roughness": 0.35,
        },
    )
    top_sel = sess.call(
        "select_geometry",
        {"name": "top_faces", "normal": [0.0, 0.0, 1.0], "min_dot": 0.9},
    )["data"]
    assert int(top_sel.get("matched_count", 0)) >= 1, f"expected top face match, got {top_sel}"
    sess.call(
        "assign_material",
        {
            "name": "trim",
            "target": "$top_faces",
            "base_color": [0.95, 0.40, 0.12, 1.0],
            "metallic": 0.1,
            "roughness": 0.25,
        },
    )

    source_stl_path = sess.work_dir / "source_crate.stl"
    source_glb_path = sess.work_dir / "source_crate.glb"
    source_3mf_path = sess.work_dir / "source_crate.3mf"
    sess.call("export_mesh", {"action": "export_stl", "path": str(source_stl_path)})
    sess.call(
        "export_mesh",
        {
            "action": "export_glb",
            "path": str(source_glb_path),
            "asset_name": "source_crate",
        },
    )
    sess.call(
        "export_mesh",
        {
            "action": "export_3mf",
            "path": str(source_3mf_path),
            "unit": "millimeter",
        },
    )
    assert source_stl_path.stat().st_size > 84, "exported source binary STL is too short"
    assert source_glb_path.stat().st_size > 20, "exported source GLB is too short"
    assert source_3mf_path.stat().st_size > 30, "exported source 3MF is too short"

    glb_imp = sess.call(
        "import_mesh",
        {"path": str(source_glb_path), "output_prefix": "imported_glb"},
    )["data"]
    assert glb_imp.get("format") == "glb", f"expected format='glb', got {glb_imp}"
    glb_repair = glb_imp.get("repair") or {}
    assert glb_repair.get("is_closed_solid") is True, f"expected closed GLB import: {glb_imp}"
    imported_mats = glb_imp.get("imported_materials", 0)
    imported_mat_count = len(imported_mats) if isinstance(imported_mats, list) else int(imported_mats)
    assert imported_mat_count >= 2, f"expected >= 2 imported materials from GLB: {glb_imp}"

    threemf_imp = sess.call(
        "import_mesh",
        {"path": str(source_3mf_path), "output_prefix": "imported_3mf"},
    )["data"]
    assert threemf_imp.get("format") == "3mf", f"expected format='3mf', got {threemf_imp}"
    threemf_repair = threemf_imp.get("repair") or {}
    assert threemf_repair.get("is_closed_solid") is True, (
        f"expected closed 3MF import: {threemf_imp}"
    )

    deflated_3mf_path = sess.work_dir / "source_crate_deflated.3mf"
    with zipfile.ZipFile(source_3mf_path, "r") as src_zf:
        with zipfile.ZipFile(
            deflated_3mf_path, "w", compression=zipfile.ZIP_DEFLATED
        ) as dst_zf:
            for info in src_zf.infolist():
                dst_zf.writestr(info.filename, src_zf.read(info.filename))
    assert deflated_3mf_path.stat().st_size > 30, "DEFLATE-compressed 3MF is too short"

    deflated_3mf_imp = sess.call(
        "import_mesh",
        {"path": str(deflated_3mf_path), "output_prefix": "imported_3mf_deflated"},
    )["data"]
    assert deflated_3mf_imp.get("format") == "3mf", (
        f"expected format='3mf' for DEFLATE 3MF, got {deflated_3mf_imp}"
    )
    deflated_3mf_repair = deflated_3mf_imp.get("repair") or {}
    assert deflated_3mf_repair.get("is_closed_solid") is True, (
        f"expected closed DEFLATE 3MF import: {deflated_3mf_imp}"
    )

    broken_cube_obj = (
        "v -1 -1 -1\n"
        "v  1 -1 -1\n"
        "v  1  1 -1\n"
        "v -1  1 -1\n"
        "v -1 -1  1\n"
        "v  1 -1  1\n"
        "v  1  1  1\n"
        "v -1  1  1\n"
        "f 1 2 3 4\n"
        "f 1 5 6 2\n"
        "f 2 6 7 3\n"
        "f 3 7 8 4\n"
        "f 4 8 5 1\n"
    )
    broken_imp = sess.call(
        "import_mesh",
        {
            "text": broken_cube_obj,
            "format": "obj",
            "auto_repair": False,
            "output_prefix": "broken_cube",
        },
    )["data"]
    assert broken_imp.get("format") == "obj", f"expected format='obj', got {broken_imp}"
    assert (broken_imp.get("counts") or {}).get("faces") == 5, f"expected 5 faces: {broken_imp}"
    assert (broken_imp.get("repair") or {}).get("is_closed_solid") is False, (
        f"expected open mesh before repair: {broken_imp}"
    )

    repaired = sess.call("repair_mesh", {"output_prefix": "repaired_cube"})["data"]
    rep = repaired.get("repair") or {}
    assert rep.get("filled_holes") == 1, f"expected filled_holes == 1: {repaired}"
    assert rep.get("is_closed_solid") is True, f"expected is_closed_solid == True: {repaired}"
    assert rep.get("euler_characteristic") == 2, f"expected euler_characteristic == 2: {repaired}"
    assert rep.get("self_intersections") == 0, f"expected self_intersections == 0: {repaired}"

    sess.call(
        "bevel_edges",
        {
            "target": "all",
            "width": 0.15,
            "segments": 1,
            "output_prefix": "reauthored_bevel",
        },
    )
    ix = sess.call("measure_geometry", {"mode": "intersections"})["data"]
    assert len(ix.get("intersections", [])) == 0, f"expected 0 self-intersections after re-authoring: {ix}"

    out_stl_path = sess.work_dir / "reauthored_cube.stl"
    sess.call("export_mesh", {"action": "export_stl", "path": str(out_stl_path)})
    stl_data = out_stl_path.read_bytes()
    assert len(stl_data) >= 84, f"re-authored binary STL too short ({len(stl_data)} bytes)"
    stl_tris = struct.unpack_from("<I", stl_data, 80)[0]
    assert stl_tris > 0, f"expected positive triangle count, got {stl_tris}"
    expected_stl_bytes = 84 + 50 * stl_tris
    assert len(stl_data) == expected_stl_bytes, (
        f"binary STL byte length {len(stl_data)} != 84 + 50 * {stl_tris} ({expected_stl_bytes})"
    )

    metrics = (
        f"GLB_mats={imported_mat_count} 3MF=ok(deflate) filled_holes={rep['filled_holes']} "
        f"chi={rep['euler_characteristic']} ix=0 STL={stl_tris}tris({len(stl_data)}B)"
    )
    return metrics, {
        "glb_imported_materials": imported_mat_count,
        "threemf_import_ok": True,
        "threemf_deflate_import_ok": True,
        "filled_holes": rep["filled_holes"],
        "euler_characteristic": rep["euler_characteristic"],
        "intersections": 0,
        "stl_triangles": stl_tris,
        "stl_bytes": len(stl_data),
    }


def bench_rigged_skinned_animated_character_glb(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """21. Subdivided character torso -> auto-rig & weight smoothing -> pose validation -> manual + procedural clips & morph target -> skinned GLB."""
    sess.call(
        "build_primitive",
        {
            "kind": "box",
            "size": [1.0, 0.8, 3.6],
            "output_prefix": "torso",
        },
    )
    sess.call(
        "subdivide_or_smooth",
        {
            "levels": 2,
            "output_prefix": "torso_subdiv",
        },
    )
    sess.call(
        "assign_material",
        {
            "name": "suit",
            "target": "all",
            "base_color": [0.16, 0.24, 0.36, 1.0],
            "metallic": 0.15,
            "roughness": 0.55,
        },
    )

    rig = sess.call(
        "rig_and_skin",
        {
            "action": "auto_rig",
            "preset": "spine_chain",
            "chain_bones": 4,
        },
    )["data"]
    assert rig.get("bone_count") == 4, f"expected bone_count == 4: {rig}"
    assert int(rig.get("vertex_count", 0)) > 0, f"expected vertex_count > 0: {rig}"
    assert len(rig.get("bones") or []) == 4, f"expected 4 bones in rig: {rig}"

    smooth = sess.call(
        "rig_and_skin",
        {
            "action": "smooth_weights",
            "iterations": 2,
            "factor": 0.4,
        },
    )["data"]
    assert smooth.get("status") == "ok", f"smooth_weights failed: {smooth}"

    pose = sess.call(
        "rig_and_skin",
        {
            "action": "test_pose",
            "bones": {
                "bone_2": {"rotation_deg": [0.0, 12.0, 0.0]},
            },
        },
    )["data"]
    assert pose.get("geometry_valid") is True, f"expected geometry_valid == True: {pose}"
    assert int(pose.get("intersections", -1)) == 0, f"expected intersections == 0: {pose}"
    assert int(pose.get("collapsed_triangles", -1)) == 0, (
        f"expected collapsed_triangles == 0: {pose}"
    )

    clip = sess.call(
        "rig_and_skin",
        {
            "action": "add_clip",
            "name": "idle_sway",
            "keys": [
                {"time": 0.0, "bones": {}},
                {
                    "time": 0.5,
                    "bones": {
                        "bone_2": {"rotation_deg": [0.0, 10.0, 0.0]},
                        "bone_3": {"rotation_deg": [0.0, 8.0, 0.0]},
                    },
                },
                {"time": 1.0, "bones": {}},
            ],
        },
    )["data"]
    assert clip.get("clip_name") == "idle_sway", f"expected clip_name='idle_sway': {clip}"
    assert clip.get("key_count") == 3, f"expected key_count == 3: {clip}"
    assert clip.get("clip_count") == 1, f"expected clip_count == 1: {clip}"

    proc_clip = sess.call(
        "rig_and_skin",
        {
            "action": "add_procedural_clip",
            "anim_preset": "wind_sway",
            "duration": 1.8,
            "amplitude": 0.8,
        },
    )["data"]
    assert proc_clip.get("status") == "ok", f"add_procedural_clip failed: {proc_clip}"
    assert proc_clip.get("clip_name") == "wind_sway", (
        f"expected clip_name='wind_sway': {proc_clip}"
    )
    assert proc_clip.get("all_keys_valid") is True, (
        f"expected all_keys_valid == True: {proc_clip}"
    )
    assert proc_clip.get("clip_count") == 2, f"expected clip_count == 2: {proc_clip}"

    morph = sess.call(
        "rig_and_skin",
        {
            "action": "add_morph_target",
            "morph_name": "breathe_puff",
            "morph_preset": "inflate",
            "strength": 0.25,
        },
    )["data"]
    assert morph.get("status") == "ok", f"add_morph_target failed: {morph}"
    assert morph.get("morph_name") == "breathe_puff", (
        f"expected morph_name='breathe_puff': {morph}"
    )
    assert morph.get("geometry_valid") is True, f"expected geometry_valid == True: {morph}"
    assert morph.get("morph_target_count") == 1, (
        f"expected morph_target_count == 1: {morph}"
    )

    glb_path = sess.work_dir / "rigged_character.glb"
    exported = sess.call(
        "rig_and_skin",
        {
            "action": "export_skinned_glb",
            "path": str(glb_path),
        },
    )["data"]
    assert exported.get("skinned") is True, f"expected skinned == True: {exported}"
    assert exported.get("bone_count") == 4, f"expected bone_count == 4: {exported}"
    assert exported.get("clip_count") == 2, f"expected clip_count == 2: {exported}"
    assert exported.get("morph_target_count") == 1, (
        f"expected morph_target_count == 1: {exported}"
    )

    glb_data = glb_path.read_bytes()
    assert len(glb_data) >= 20 and glb_data[:4] == b"glTF", "invalid skinned GLB header"
    json_len = struct.unpack_from("<I", glb_data, 12)[0]
    assert glb_data[16:20] == b"JSON", "expected JSON chunk in skinned GLB"
    gltf = json.loads(glb_data[20 : 20 + json_len].decode("utf-8"))

    skins = gltf.get("skins") or []
    assert len(skins) >= 1, f"expected >= 1 skin in GLB: {list(gltf.keys())}"
    joints = skins[0].get("joints") or []
    assert len(joints) == 4, f"expected 4 joints in skins[0], got {len(joints)}: {skins[0]}"

    animations = gltf.get("animations") or []
    assert len(animations) >= 2, f"expected >= 2 animations in GLB: {list(gltf.keys())}"
    anim_names = [a.get("name") for a in animations if isinstance(a, dict)]
    assert "idle_sway" in anim_names and "wind_sway" in anim_names, (
        f"expected both 'idle_sway' and 'wind_sway' animations in GLB, got {anim_names}"
    )

    meshes = gltf.get("meshes") or []
    assert len(meshes) >= 1, "expected >= 1 mesh in skinned GLB"
    weights = meshes[0].get("weights") or []
    assert len(weights) >= 1, f"expected >= 1 morph weight on mesh 0, got {meshes[0]}"
    prims = meshes[0].get("primitives") or []
    assert len(prims) >= 1, "expected >= 1 primitive on mesh 0"
    targets = prims[0].get("targets") or []
    assert len(targets) >= 1, f"expected >= 1 morph target on primitive 0, got {prims[0]}"
    attrs = prims[0].get("attributes") or {}
    assert "JOINTS_0" in attrs and "WEIGHTS_0" in attrs, (
        f"expected JOINTS_0 and WEIGHTS_0 on primitive 0, got {list(attrs.keys())}"
    )

    metrics = (
        f"bones=4 verts={rig['vertex_count']} clips={len(animations)} "
        f"morphs={len(targets)} pose_valid=True ix=0 GLB={len(glb_data)}B"
    )
    return metrics, {
        "bone_count": 4,
        "vertex_count": rig["vertex_count"],
        "clip_names": anim_names,
        "clip_count": len(animations),
        "morph_target_count": len(targets),
        "joints": len(joints),
        "glb_bytes": len(glb_data),
    }


def bench_instanced_biome_scene_scatter_glb(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """22. Sculpted rock checkpoint + heightfield terrain + grounded cabin + Poisson-disk scatter -> instanced GLB."""
    sess.call(
        "build_primitive",
        {
            "kind": "box",
            "size": [0.9, 0.9, 0.7],
            "output_prefix": "rock",
        },
    )
    sess.call(
        "subdivide_or_smooth",
        {
            "levels": 1,
            "output_prefix": "rock_subdiv",
        },
    )
    sess.call(
        "sculpt_noise",
        {
            "kind": "fbm",
            "amplitude": 0.08,
            "frequency": 1.8,
            "seed": 7,
        },
    )

    rock_gbin = sess.work_dir / "rock.gbin"
    saved = sess.call(
        "export_mesh",
        {
            "action": "save_binary",
            "path": str(rock_gbin),
        },
    )["data"]
    assert saved.get("encoding") == "binary_v3", f"expected binary_v3 checkpoint: {saved}"

    glb_path = sess.work_dir / "biome_scene.glb"
    scene = sess.call(
        "build_scene",
        {
            "name": "biome_scene",
            "assets": [
                {
                    "name": "ground",
                    "source": "heightfield",
                    "heightfield": {
                        "size_x": 30.0,
                        "size_y": 30.0,
                        "cols": 16,
                        "rows": 16,
                        "amplitude": 1.5,
                        "frequency": 0.15,
                        "seed": 11,
                    },
                    "material": {
                        "name": "olive_ground",
                        "base_color": [0.28, 0.36, 0.18, 1.0],
                        "metallic": 0.0,
                        "roughness": 0.9,
                    },
                },
                {
                    "name": "rock",
                    "source": "checkpoint",
                    "checkpoint_path": str(rock_gbin),
                    "material": {
                        "name": "stone",
                        "base_color": [0.46, 0.45, 0.43, 1.0],
                        "metallic": 0.05,
                        "roughness": 0.85,
                    },
                },
                {
                    "name": "cabin",
                    "source": "primitive",
                    "primitive": {
                        "kind": "box",
                        "size": [3.5, 3.0, 2.4],
                    },
                    "material": {
                        "name": "wood",
                        "base_color": [0.42, 0.27, 0.16, 1.0],
                        "metallic": 0.0,
                        "roughness": 0.75,
                    },
                },
                {
                    "name": "pine",
                    "source": "primitive",
                    "primitive": {
                        "kind": "cone",
                        "radius": 0.9,
                        "height": 3.2,
                        "segments": 8,
                    },
                    "material": {
                        "name": "pine_green",
                        "base_color": [0.12, 0.32, 0.16, 1.0],
                        "metallic": 0.0,
                        "roughness": 0.8,
                    },
                },
            ],
            "terrain_asset": "ground",
            "placements": [
                {
                    "name": "cabin_0",
                    "asset": "cabin",
                    "layer": "buildings",
                    "drop_on_terrain_xy": [0.0, 0.0],
                    "rotation_deg": [0.0, 0.0, 25.0],
                }
            ],
            "auto_exclude_placed_radius": 3.5,
            "scatters": [
                {
                    "layer": "rocks",
                    "asset": "rock",
                    "seed": 101,
                    "min_spacing": 3.0,
                    "max_instances": 16,
                    "max_slope_deg": 45.0,
                    "scale_range": [0.7, 1.4],
                    "sink_offset": 0.1,
                },
                {
                    "layer": "trees",
                    "asset": "pine",
                    "seed": 202,
                    "min_spacing": 3.2,
                    "max_instances": 20,
                    "max_slope_deg": 40.0,
                    "scale_range": [0.8, 1.3],
                    "sink_offset": 0.05,
                },
            ],
            "export_glb_path": str(glb_path),
        },
    )["data"]

    assert scene.get("status") == "ok", f"build_scene failed: {scene}"
    assert scene.get("prototype_count") == 4, f"expected prototype_count == 4: {scene}"
    instance_count = int(scene.get("instance_count", 0))
    assert instance_count >= 12, f"expected instance_count >= 12, got {instance_count}: {scene}"

    layers = scene.get("layers") or {}
    assert layers.get("terrain") == 1, f"expected layers['terrain'] == 1: {scene}"
    assert layers.get("buildings") == 1, f"expected layers['buildings'] == 1: {scene}"
    rock_count = int(layers.get("rocks", 0))
    tree_count = int(layers.get("trees", 0))
    assert rock_count >= 4, f"expected layers['rocks'] >= 4: {scene}"
    assert tree_count >= 4, f"expected layers['trees'] >= 4: {scene}"

    export_info = scene.get("export") or {}
    assert export_info.get("format") == "glb", f"expected GLB export format: {scene}"
    assert export_info.get("instanced") is True, f"expected instanced=True: {scene}"
    assert export_info.get("mesh_count") == 4, f"expected export mesh_count == 4: {scene}"
    assert export_info.get("instance_node_count") == instance_count, (
        f"expected export instance_node_count == {instance_count}: {scene}"
    )

    glb_data = glb_path.read_bytes()
    assert len(glb_data) >= 20 and glb_data[:4] == b"glTF", "invalid instanced scene GLB header"
    json_len = struct.unpack_from("<I", glb_data, 12)[0]
    assert glb_data[16:20] == b"JSON", "expected JSON chunk in instanced scene GLB"
    gltf = json.loads(glb_data[20 : 20 + json_len].decode("utf-8"))

    meshes = gltf.get("meshes") or []
    nodes = gltf.get("nodes") or []
    assert len(meshes) == 4, f"expected 4 deduplicated glTF meshes, got {len(meshes)}"
    assert len(nodes) == instance_count + 1, (
        f"expected {instance_count + 1} glTF nodes (1 root + {instance_count} instances), "
        f"got {len(nodes)}"
    )

    metrics = (
        f"protos=4 inst={instance_count} (rocks={rock_count},trees={tree_count}) "
        f"meshes={len(meshes)} nodes={len(nodes)} GLB={len(glb_data)}B"
    )
    return metrics, {
        "prototype_count": 4,
        "instance_count": instance_count,
        "layers": layers,
        "glb_meshes": len(meshes),
        "glb_nodes": len(nodes),
        "glb_bytes": len(glb_data),
    }


def bench_procedural_pbr_material_synthesis_glb(sess: BenchSession) -> tuple[str, dict[str, Any]]:
    """23. Beveled sci-fi crate -> procedural PBR synthesis (scifi_panel) + convex hull -> bundled GLB."""
    sess.call(
        "build_primitive",
        {
            "kind": "box",
            "size": [2.4, 1.8, 1.5],
            "output_prefix": "crate",
        },
    )
    sess.call(
        "bevel_edges",
        {
            "target": "all",
            "width": 0.12,
            "segments": 1,
        },
    )
    sess.call("set_auto_smooth", {"angle_deg": 35.0})

    tex_dir = sess.work_dir / "scifi_textures"
    tex_dir.mkdir(parents=True, exist_ok=True)
    synth = sess.call(
        "synthesize_material",
        {
            "preset": "scifi_panel",
            "material_name": "scifi_hull",
            "top_coat": "rust_streaks",
            "top_coat_amount": 0.45,
            "resolution": 128,
            "auto_unwrap": True,
            "embed_in_session": True,
            "output_dir": str(tex_dir),
        },
    )["data"]
    assert synth.get("status") == "ok", f"synthesize_material failed: {synth}"
    assert synth.get("preset") == "scifi_panel", f"expected preset='scifi_panel': {synth}"
    assert synth.get("top_coat") == "rust_streaks", (
        f"expected top_coat='rust_streaks': {synth}"
    )
    assert int(synth.get("resolution", 0)) == 128, f"expected resolution=128: {synth}"
    assert synth.get("embedded_in_session") is True, f"expected embedded_in_session=True: {synth}"

    coverage = float(synth.get("coverage", 0.0))
    mean_ao = float(synth.get("mean_ao", 0.0))
    mean_roughness = float(synth.get("mean_roughness", 0.0))
    mean_metallic = float(synth.get("mean_metallic", 0.0))
    assert coverage > 0.2, f"expected coverage > 0.2, got {coverage}: {synth}"

    textures_meta = synth.get("textures") or {}
    for channel in ("albedo", "metallic_roughness", "normal", "ao"):
        entry = textures_meta.get(channel) or {}
        assert int(entry.get("byte_length", 0)) > 100, (
            f"expected textures.{channel}.byte_length > 100: {synth}"
        )
        file_path = entry.get("path")
        assert isinstance(file_path, str) and file_path, (
            f"missing textures.{channel}.path: {synth}"
        )
        png_bytes = Path(file_path).read_bytes()
        assert png_bytes.startswith(PNG_MAGIC), (
            f"{channel} PNG at {file_path} missing PNG magic header"
        )

    hull = sess.call(
        "build_collision_hull",
        {
            "mode": "convex_hull",
            "name_prefix": "scifi_panel_crate",
        },
    )["data"]
    assert int(hull.get("collider_count", 0)) == 1, f"expected 1 convex collider: {hull}"

    glb_path = sess.work_dir / "scifi_panel_crate.glb"
    exported = sess.call(
        "export_mesh",
        {
            "action": "export_glb",
            "path": str(glb_path),
            "asset_name": "scifi_panel_crate",
            "include_colliders": True,
        },
    )["data"]
    assert exported.get("bundled") is True, f"expected bundled=True: {exported}"
    assert int(exported.get("embedded_textures", 0)) == 4, (
        f"expected 4 embedded_textures: {exported}"
    )

    glb_data = glb_path.read_bytes()
    assert len(glb_data) >= 20 and glb_data[:4] == b"glTF", "invalid bundled GLB header"
    json_len = struct.unpack_from("<I", glb_data, 12)[0]
    assert glb_data[16:20] == b"JSON", "expected JSON chunk in bundled GLB"
    gltf = json.loads(glb_data[20 : 20 + json_len].decode("utf-8"))

    images = gltf.get("images") or []
    textures = gltf.get("textures") or []
    materials = gltf.get("materials") or []
    nodes = gltf.get("nodes") or []
    assert len(images) == 4, f"expected 4 embedded glTF images, got {len(images)}"
    assert len(textures) == 4, f"expected 4 embedded glTF textures, got {len(textures)}"
    assert materials, f"expected at least 1 glTF material: {gltf}"
    mat0 = materials[0]
    pbr = mat0.get("pbrMetallicRoughness") or {}
    assert isinstance((pbr.get("baseColorTexture") or {}).get("index"), int), (
        f"expected baseColorTexture.index on materials[0]: {mat0}"
    )
    assert isinstance((pbr.get("metallicRoughnessTexture") or {}).get("index"), int), (
        f"expected metallicRoughnessTexture.index on materials[0]: {mat0}"
    )
    assert isinstance((mat0.get("normalTexture") or {}).get("index"), int), (
        f"expected normalTexture.index on materials[0]: {mat0}"
    )
    assert isinstance((mat0.get("occlusionTexture") or {}).get("index"), int), (
        f"expected occlusionTexture.index on materials[0]: {mat0}"
    )

    node_names = [n.get("name") for n in nodes if isinstance(n, dict)]
    assert "UCX_scifi_panel_crate_0" in node_names, (
        f"expected UCX_scifi_panel_crate_0 collider node in glTF nodes: {node_names}"
    )

    metrics = (
        f"preset=scifi_panel+rust_streaks 128px cov={coverage:.2f} AO={mean_ao:.2f} "
        f"R={mean_roughness:.2f} M={mean_metallic:.2f} imgs={len(images)} "
        f"UCX=1 GLB={len(glb_data)}B"
    )
    return metrics, {
        "preset": "scifi_panel",
        "top_coat": "rust_streaks",
        "resolution": 128,
        "coverage": round(coverage, 4),
        "mean_ao": round(mean_ao, 4),
        "mean_roughness": round(mean_roughness, 4),
        "mean_metallic": round(mean_metallic, 4),
        "embedded_images": len(images),
        "embedded_textures": len(textures),
        "collider_node": "UCX_scifi_panel_crate_0",
        "glb_bytes": len(glb_data),
    }


def bench_remesh_and_glb_skin_texture_roundtrip(
    sess: BenchSession,
) -> tuple[str, dict[str, Any]]:
    """24. Stretched boolean-cut part -> remesh_mesh + textured GLB & rigged/morphed/animated GLB roundtrip."""
    sess.call(
        "build_primitive",
        {
            "kind": "box",
            "size": [4.0, 1.2, 0.6],
            "output_prefix": "plate",
        },
    )
    sess.call(
        "boolean_op",
        {
            "operation": "difference",
            "tool": {
                "kind": "cylinder",
                "radius": 0.3,
                "height": 1.2,
                "segments": 16,
                "center": [0.0, 0.0, 0.0],
            },
            "output_prefix": "drilled",
        },
    )
    remeshed = sess.call(
        "remesh_mesh",
        {
            "target_edge_length": 0.35,
            "iterations": 4,
            "feature_angle_deg": 35.0,
        },
    )["data"]
    assert remeshed.get("status") == "ok", f"remesh_mesh failed: {remeshed}"
    stats = remeshed.get("stats") or {}
    out_tris = int(stats.get("output_triangles", 0))
    min_angle = float(stats.get("min_angle_deg", 0.0))
    assert out_tris > 80, f"expected remeshed output_triangles > 80, got {out_tris}: {remeshed}"
    assert min_angle > 10.0, f"expected remeshed min_angle_deg > 10.0, got {min_angle}: {remeshed}"

    inter = sess.call("measure_geometry", {"mode": "intersections"})["data"]
    assert len(inter.get("intersections") or []) == 0, (
        f"expected 0 self-intersections after remesh_mesh: {inter}"
    )

    synth = sess.call(
        "synthesize_material",
        {
            "preset": "painted_metal",
            "material_name": "remeshed_plate",
            "resolution": 64,
            "auto_unwrap": True,
            "embed_in_session": True,
        },
    )["data"]
    assert synth.get("status") == "ok", f"synthesize_material failed: {synth}"

    tex_glb = sess.work_dir / "remeshed_textured.glb"
    exp_tex = sess.call(
        "export_mesh",
        {
            "action": "export_glb",
            "path": str(tex_glb),
            "asset_name": "remeshed_plate",
        },
    )["data"]
    assert int(exp_tex.get("embedded_textures", 0)) == 4, (
        f"expected 4 embedded textures on GLB export: {exp_tex}"
    )

    sess.call("undo_redo", {"action": "reset"})
    imp_tex = sess.call("import_mesh", {"path": str(tex_glb)})["data"]
    assert imp_tex.get("status") == "ok", f"import_mesh(textured) failed: {imp_tex}"
    tex_imported = int(imp_tex.get("embedded_textures_imported", 0))
    assert tex_imported == 4, f"expected embedded_textures_imported == 4: {imp_tex}"

    # Part 2: Rigged + morphed + animated character GLB lossless roundtrip -> re-export skinned GLB.
    sess.call("undo_redo", {"action": "reset"})
    sess.call(
        "build_primitive",
        {
            "kind": "box",
            "size": [1.0, 1.0, 3.0],
            "output_prefix": "char",
        },
    )
    sess.call("subdivide_or_smooth", {"levels": 2})
    sess.call(
        "rig_and_skin",
        {
            "action": "auto_rig",
            "preset": "spine_chain",
            "chain_bones": 4,
        },
    )
    sess.call(
        "rig_and_skin",
        {
            "action": "add_procedural_clip",
            "anim_preset": "idle_breathe",
            "duration": 2.0,
            "amplitude": 0.8,
        },
    )
    sess.call(
        "rig_and_skin",
        {
            "action": "add_morph_target",
            "morph_name": "inflate_puff",
            "morph_preset": "inflate",
            "strength": 0.25,
        },
    )

    skin_glb = sess.work_dir / "char_skinned.glb"
    sess.call(
        "rig_and_skin",
        {
            "action": "export_skinned_glb",
            "path": str(skin_glb),
        },
    )

    sess.call("undo_redo", {"action": "reset"})
    imp_skin = sess.call("import_mesh", {"path": str(skin_glb)})["data"]
    assert imp_skin.get("status") == "ok", f"import_mesh(skinned) failed: {imp_skin}"
    assert imp_skin.get("skin_imported") is True, f"expected skin_imported=True: {imp_skin}"
    assert int(imp_skin.get("skin_bones", 0)) == 4, f"expected skin_bones == 4: {imp_skin}"
    assert int(imp_skin.get("skin_morph_targets", 0)) == 1, (
        f"expected skin_morph_targets == 1: {imp_skin}"
    )
    assert int(imp_skin.get("skin_clips", 0)) == 1, f"expected skin_clips == 1: {imp_skin}"

    inspected = sess.call("rig_and_skin", {"action": "inspect"})["data"]
    assert inspected.get("has_rig") is True, f"expected has_rig=True after import: {inspected}"
    assert inspected.get("valid_for_current_revision") is True, (
        f"expected valid_for_current_revision=True after import: {inspected}"
    )

    skin_reexport_glb = sess.work_dir / "char_skinned_reexport.glb"
    reexp = sess.call(
        "rig_and_skin",
        {
            "action": "export_skinned_glb",
            "path": str(skin_reexport_glb),
        },
    )["data"]
    assert reexp.get("skinned") is True, f"expected skinned=True on re-export: {reexp}"
    assert int(reexp.get("bone_count", 0)) == 4, f"expected bone_count == 4: {reexp}"
    assert int(reexp.get("morph_target_count", 0)) == 1, (
        f"expected morph_target_count == 1: {reexp}"
    )
    assert int(reexp.get("clip_count", 0)) == 1, f"expected clip_count == 1: {reexp}"

    glb_data = skin_reexport_glb.read_bytes()
    assert len(glb_data) >= 20 and glb_data[:4] == b"glTF", "invalid re-exported skinned GLB"
    json_len = struct.unpack_from("<I", glb_data, 12)[0]
    gltf = json.loads(glb_data[20 : 20 + json_len].decode("utf-8"))
    assert len(gltf.get("skins") or []) == 1, f"expected 1 skin in re-exported GLB: {gltf}"
    assert len(gltf.get("animations") or []) == 1, (
        f"expected 1 animation in re-exported GLB: {gltf}"
    )
    targets = (((gltf.get("meshes") or [{}])[0].get("primitives") or [{}])[0]).get("targets") or []
    assert len(targets) == 1, f"expected 1 morph target in re-exported GLB: {gltf}"

    metrics = (
        f"remesh={out_tris}tri minA={min_angle:.1f}deg ix=0 "
        f"tex_rt=4 skin_rt=4b/1m/1c GLB={len(glb_data)}B"
    )
    return metrics, {
        "remesh_triangles": out_tris,
        "remesh_min_angle_deg": round(min_angle, 2),
        "embedded_textures_imported": tex_imported,
        "skin_bones": 4,
        "skin_morph_targets": 1,
        "skin_clips": 1,
        "reexported_skinned_glb_bytes": len(glb_data),
    }


def bench_rotated_boolean_decals_and_single_draw_call_atlas(
    sess: BenchSession,
) -> tuple[str, dict[str, Any]]:
    """25. Rotated-cylinder Boolean union/diff -> 3 projected PBR decals -> custom asset_name GLB -> 1-draw-call assembly atlas."""
    sess.call(
        "build_primitive",
        {
            "kind": "box",
            "size": [2.0, 2.0, 1.5],
            "output_prefix": "housing",
        },
    )
    sess.call(
        "boolean_op",
        {
            "operation": "union",
            "tool": {
                "kind": "cylinder",
                "radius": 0.25,
                "height": 1.6,
                "segments": 16,
                "center": [0.9, 0.0, 0.3],
                "rotation_deg": [0.0, 22.0, 0.0],
            },
            "output_prefix": "angled_boss",
        },
    )
    ix_u = sess.call("measure_geometry", {"mode": "intersections"})["data"]
    assert len(ix_u.get("intersections") or []) == 0, (
        f"expected 0 self-intersections after rotated-cylinder union: {ix_u}"
    )

    sess.call(
        "boolean_op",
        {
            "operation": "difference",
            "tool": {
                "kind": "cylinder",
                "radius": 0.22,
                "height": 1.6,
                "segments": 16,
                "center": [-0.85, 0.0, 0.15],
                "rotation_deg": [0.0, -20.0, 0.0],
            },
            "output_prefix": "angled_bore",
        },
    )
    ix_d = sess.call("measure_geometry", {"mode": "intersections"})["data"]
    assert len(ix_d.get("intersections") or []) == 0, (
        f"expected 0 self-intersections after rotated-cylinder difference: {ix_d}"
    )

    synth = sess.call(
        "synthesize_material",
        {
            "preset": "scifi_panel",
            "material_name": "decaled_housing",
            "resolution": 128,
            "auto_unwrap": True,
            "embed_in_session": True,
            "decals": [
                {
                    "kind": "bolt_ring",
                    "position": [0.0, 1.0, 0.0],
                    "normal": [0.0, 1.0, 0.0],
                    "radius": 0.38,
                    "depth": 0.65,
                    "opacity": 1.0,
                },
                {
                    "kind": "warning_stripe",
                    "position": [0.0, -1.0, 0.0],
                    "normal": [0.0, -1.0, 0.0],
                    "radius": 0.42,
                    "depth": 0.55,
                    "opacity": 1.0,
                },
                {
                    "kind": "carved_rune",
                    "position": [0.0, 0.0, 0.75],
                    "normal": [0.0, 0.0, 1.0],
                    "radius": 0.40,
                    "depth": 0.75,
                    "opacity": 1.0,
                    "color": [0.22, 0.85, 0.96],
                },
            ],
        },
    )["data"]
    assert synth.get("status") == "ok", f"synthesize_material failed: {synth}"
    assert int(synth.get("decal_count", 0)) == 3, f"expected decal_count == 3: {synth}"

    housing_glb = sess.work_dir / "angled_housing.glb"
    exp_housing = sess.call(
        "export_mesh",
        {
            "action": "export_glb",
            "path": str(housing_glb),
            "asset_name": "angled_housing",
        },
    )["data"]
    assert exp_housing.get("asset_name") == "angled_housing", (
        f"expected asset_name == 'angled_housing': {exp_housing}"
    )
    assert int(exp_housing.get("embedded_textures", 0)) == 4, (
        f"expected 4 embedded textures on housing GLB: {exp_housing}"
    )

    housing_bytes = housing_glb.read_bytes()
    assert len(housing_bytes) >= 20 and housing_bytes[:4] == b"glTF", "invalid housing GLB"
    housing_json_len = struct.unpack_from("<I", housing_bytes, 12)[0]
    housing_gltf = json.loads(housing_bytes[20 : 20 + housing_json_len].decode("utf-8"))
    nodes = housing_gltf.get("nodes") or []
    assert nodes and nodes[0].get("name") == "angled_housing", (
        f"expected nodes[0].name == 'angled_housing': {housing_gltf}"
    )
    assert len(housing_gltf.get("images") or []) == 4, (
        f"expected 4 embedded PNG images in housing GLB: {housing_gltf}"
    )

    atlas_glb = sess.work_dir / "pedestal_atlas.glb"
    assembled = sess.call(
        "assemble_parts",
        {
            "parts": [
                {
                    "name": "base",
                    "source": "primitive",
                    "primitive": {"kind": "box", "size": [2.0, 2.0, 0.8]},
                    "material_preset": "concrete",
                },
                {
                    "name": "collar",
                    "source": "primitive",
                    "primitive": {"kind": "cylinder", "radius": 0.65, "height": 0.35, "segments": 16},
                    "material_preset": "brushed_metal",
                },
                {
                    "name": "cap",
                    "source": "primitive",
                    "primitive": {"kind": "box", "size": [1.2, 1.2, 0.25]},
                    "material_preset": "painted_metal",
                },
            ],
            "instances": [
                {
                    "name": "base_0",
                    "part": "base",
                    "translation": [0.0, 0.0, 0.0],
                },
                {
                    "name": "collar_0",
                    "part": "collar",
                    "mate_above": {"target": "base_0", "gap": 0.05},
                },
                {
                    "name": "cap_0",
                    "part": "cap",
                    "mate_above": {"target": "collar_0", "gap": 0.05},
                },
            ],
            "minimum_clearance": 0.01,
            "export_atlas_glb_path": str(atlas_glb),
            "atlas_resolution": 128,
            "atlas_material_name": "pedestal_atlas",
        },
    )["data"]
    assert assembled.get("all_clear") is True, f"assembly clearance failed: {assembled}"
    atlas_meta = assembled.get("atlas") or {}
    assert int(atlas_meta.get("draw_calls", 0)) == 1, f"expected draw_calls == 1: {assembled}"
    assert int(atlas_meta.get("material_count", 0)) == 1, f"expected material_count == 1: {assembled}"
    assert int(atlas_meta.get("embedded_textures", 0)) == 4, (
        f"expected embedded_textures == 4: {assembled}"
    )
    assert int(atlas_meta.get("uv_overlaps", -1)) == 0, f"expected uv_overlaps == 0: {assembled}"

    atlas_bytes = atlas_glb.read_bytes()
    assert len(atlas_bytes) >= 20 and atlas_bytes[:4] == b"glTF", "invalid atlas GLB"
    atlas_json_len = struct.unpack_from("<I", atlas_bytes, 12)[0]
    atlas_gltf = json.loads(atlas_bytes[20 : 20 + atlas_json_len].decode("utf-8"))
    atlas_meshes = atlas_gltf.get("meshes") or []
    assert len(atlas_meshes) == 1, f"expected 1 mesh in atlas GLB: {atlas_gltf}"
    assert len(atlas_meshes[0].get("primitives") or []) == 1, (
        f"expected 1 primitive in atlas GLB: {atlas_gltf}"
    )
    assert len(atlas_gltf.get("materials") or []) == 1, (
        f"expected 1 material in atlas GLB: {atlas_gltf}"
    )
    atlas_images = atlas_gltf.get("images") or []
    assert len(atlas_images) == 4, f"expected 4 embedded PNGs in atlas GLB: {atlas_gltf}"
    for img in atlas_images:
        assert img.get("mimeType") == "image/png", f"expected image/png mimeType: {img}"

    metrics = (
        f"rot_bool=union+diff ix=0 decals=3 node0=angled_housing "
        f"atlas=1dc/1mat/4png ({len(atlas_bytes)}B)"
    )
    return metrics, {
        "decal_count": 3,
        "housing_node0": nodes[0]["name"],
        "housing_glb_bytes": len(housing_bytes),
        "atlas_draw_calls": 1,
        "atlas_material_count": 1,
        "atlas_embedded_textures": 4,
        "atlas_uv_overlaps": 0,
        "atlas_glb_bytes": len(atlas_bytes),
    }


def bench_terrain_carve_vcolor_catenary_and_foliage_cards(
    sess: BenchSession,
) -> tuple[str, dict[str, Any]]:
    """26. Rolling terrain -> river carve + COLOR_0 splat GLB -> catenary cable -> alpha-cutout fern cards GLB."""
    sess.call(
        "build_terrain",
        {
            "kind": "heightfield",
            "preset": "rolling_hills",
            "size": [12.0, 12.0],
            "divisions": [10, 10],
        },
    )
    carved = sess.call(
        "build_terrain",
        {
            "kind": "carve_path",
            "carve_kind": "river",
            "path_points": [[-5.0, 0.0], [0.0, 0.5], [5.0, 0.0]],
            "path_width": 2.0,
            "bank_falloff": 1.5,
            "depth": 0.6,
            "paint_vertex_colors": True,
        },
    )["data"]
    modified_verts = int(carved.get("modified_vertices", 0))
    assert modified_verts > 0, f"expected modified_vertices > 0: {carved}"
    assert carved.get("painted_vertex_colors") is True, (
        f"expected painted_vertex_colors == True: {carved}"
    )

    terrain_glb = sess.work_dir / "carved_river_terrain.glb"
    sess.call(
        "export_mesh",
        {
            "action": "export_glb",
            "path": str(terrain_glb),
            "asset_name": "carved_river_terrain",
        },
    )
    terrain_bytes = terrain_glb.read_bytes()
    assert len(terrain_bytes) >= 20 and terrain_bytes[:4] == b"glTF", "invalid terrain GLB"
    terrain_json_len = struct.unpack_from("<I", terrain_bytes, 12)[0]
    terrain_gltf = json.loads(terrain_bytes[20 : 20 + terrain_json_len].decode("utf-8"))
    terrain_attrs = (
        ((terrain_gltf.get("meshes") or [{}])[0].get("primitives") or [{}])[0].get("attributes")
        or {}
    )
    assert isinstance(terrain_attrs.get("COLOR_0"), int), (
        f"expected COLOR_0 attribute in carved terrain GLB: {terrain_gltf}"
    )

    # Catenary cable (smooth_tube and chain_links) with 0 self-intersections.
    for style in ("smooth_tube", "chain_links"):
        cable = sess.call(
            "build_architecture",
            {
                "kind": "catenary_cable",
                "start": [-2.0, 0.0, 2.0],
                "end": [2.0, 0.0, 2.0],
                "sag": 0.6,
                "style": style,
                "replace": True,
            },
        )["data"]
        assert cable.get("style") == style, f"expected catenary_cable style={style}: {cable}"
        ix_cable = sess.call("measure_geometry", {"mode": "intersections"})["data"]
        assert len(ix_cable.get("intersections") or []) == 0, (
            f"expected 0 self-intersections for catenary_cable({style}): {ix_cable}"
        )

    # Alpha-cutout foliage cards (fern_cluster, 128px) -> GLB with MASK, doubleSided, embedded RGBA PNG.
    cards = sess.call(
        "build_foliage",
        {
            "kind": "foliage_cards",
            "card_kind": "fern_cluster",
            "card_count": 4,
            "texture_resolution": 128,
        },
    )["data"]
    assert cards.get("kind") == "foliage_cards", f"unexpected foliage_cards response: {cards}"
    assert cards.get("card_kind") == "fern_cluster", f"unexpected card_kind: {cards}"
    ix_cards = sess.call("measure_geometry", {"mode": "intersections"})["data"]
    assert len(ix_cards.get("intersections") or []) == 0, (
        f"expected 0 self-intersections for foliage_cards: {ix_cards}"
    )

    cards_glb = sess.work_dir / "fern_cluster_cards.glb"
    sess.call(
        "export_mesh",
        {
            "action": "export_glb",
            "path": str(cards_glb),
            "asset_name": "fern_cluster_cards",
        },
    )
    cards_bytes = cards_glb.read_bytes()
    assert len(cards_bytes) >= 20 and cards_bytes[:4] == b"glTF", "invalid foliage cards GLB"
    cards_json_len = struct.unpack_from("<I", cards_bytes, 12)[0]
    cards_gltf = json.loads(cards_bytes[20 : 20 + cards_json_len].decode("utf-8"))
    mat0 = (cards_gltf.get("materials") or [{}])[0]
    assert mat0.get("alphaMode") == "MASK", f"expected materials[0].alphaMode == 'MASK': {mat0}"
    assert mat0.get("doubleSided") is True, f"expected materials[0].doubleSided == True: {mat0}"
    images = cards_gltf.get("images") or []
    assert len(images) == 1, f"expected 1 embedded RGBA PNG image: {cards_gltf}"
    assert images[0].get("mimeType") == "image/png", f"expected image/png mimeType: {images[0]}"
    assert PNG_MAGIC in cards_bytes, "expected embedded PNG header inside foliage cards GLB"

    metrics = (
        f"river_carve={modified_verts}v COLOR_0=1 catenary=tube+chain ix=0 "
        f"fern_cards=MASK/2sided/1png ({len(cards_bytes)}B)"
    )
    return metrics, {
        "carved_modified_vertices": modified_verts,
        "terrain_has_color_0": True,
        "terrain_glb_bytes": len(terrain_bytes),
        "catenary_styles_clean": ["smooth_tube", "chain_links"],
        "foliage_card_kind": "fern_cluster",
        "foliage_alpha_mode": mat0.get("alphaMode"),
        "foliage_double_sided": mat0.get("doubleSided"),
        "foliage_embedded_images": len(images),
        "foliage_glb_bytes": len(cards_bytes),
    }


def bench_moldpack_and_pbr_vcolor_render_preview(
    sess: BenchSession,
) -> tuple[str, dict[str, Any]]:
    """27. River terrain + PBR decal + COLOR_0 -> vcolor/material render_preview -> MOLDPAK1 export -> alpha-cutout fern render_preview."""
    sess.call(
        "build_terrain",
        {
            "kind": "heightfield",
            "preset": "rolling_hills",
            "size": [12.0, 12.0],
            "divisions": [10, 10],
        },
    )
    sess.call(
        "build_terrain",
        {
            "kind": "carve_path",
            "carve_kind": "river",
            "path_points": [[-5.0, 0.0], [0.0, 0.5], [5.0, 0.0]],
            "path_width": 2.0,
            "bank_falloff": 1.5,
            "depth": 0.6,
            "paint_vertex_colors": True,
        },
    )
    synth = sess.call(
        "synthesize_material",
        {
            "preset": "weathered_stone",
            "material_name": "river_stone",
            "resolution": 64,
            "auto_unwrap": True,
            "embed_in_session": True,
            "decals": [
                {
                    "kind": "carved_rune",
                    "position": [0.0, 0.0, 0.2],
                    "normal": [0.0, 0.0, 1.0],
                    "radius": 2.5,
                    "depth": -0.6,
                    "opacity": 1.0,
                    "color": [0.2, 0.85, 0.95],
                }
            ],
        },
    )["data"]
    assert synth.get("status") == "ok", f"synthesize_material failed: {synth}"

    vc_bake = sess.call(
        "bake_pbr_maps",
        {
            "vertex_color_mode": "terrain_splat",
            "vertex_colors_only": True,
        },
    )["data"]
    assert vc_bake.get("vertex_colors_only") is True, f"bake_pbr_maps vcolor failed: {vc_bake}"

    vcolor_png_path = sess.work_dir / "terrain_vcolor.png"
    sess.call(
        "render_preview",
        {
            "format": "png",
            "shading": "vcolor",
            "view": "three_quarter",
            "size": 160,
            "annotate": False,
            "path": str(vcolor_png_path),
        },
    )
    vcolor_png = vcolor_png_path.read_bytes()
    assert len(vcolor_png) > 64 and vcolor_png.startswith(PNG_MAGIC), (
        "invalid terrain vcolor preview PNG"
    )

    mat_png_path = sess.work_dir / "terrain_material.png"
    sess.call(
        "render_preview",
        {
            "format": "png",
            "shading": "material",
            "view": "three_quarter",
            "size": 160,
            "annotate": False,
            "path": str(mat_png_path),
        },
    )
    mat_png = mat_png_path.read_bytes()
    assert len(mat_png) > 64 and mat_png.startswith(PNG_MAGIC), (
        "invalid terrain material preview PNG"
    )
    assert mat_png != vcolor_png, "expected material and vcolor renders to differ"

    sess.call("generate_lods", {"ratios": [0.5], "method": "qem"})
    sess.call(
        "build_collision_hull",
        {
            "mode": "compound_convex",
            "max_parts": 2,
            "name_prefix": "river_terrain",
        },
    )

    pack_path = sess.work_dir / "river_terrain.moldpack"
    exp = sess.call(
        "export_mesh",
        {
            "action": "export_moldpack",
            "path": str(pack_path),
            "asset_name": "river_terrain",
            "include_lods": True,
            "include_colliders": True,
        },
    )["data"]
    assert exp.get("status") == "ok", f"export_moldpack failed: {exp}"
    assert exp.get("format") == "moldpack", f"unexpected export_moldpack format: {exp}"
    assert int(exp.get("version", 0)) == 1, f"unexpected moldpack version: {exp}"
    assert exp.get("has_vertex_colors") is True, f"expected has_vertex_colors == True: {exp}"
    assert int(exp.get("embedded_textures", 0)) >= 4, f"expected >= 4 textures: {exp}"
    assert int(exp.get("lods", 0)) >= 2, f"expected >= 2 LODs: {exp}"
    assert int(exp.get("colliders", 0)) >= 1, f"expected >= 1 collider: {exp}"

    pack_bytes = pack_path.read_bytes()
    assert len(pack_bytes) > 32 and pack_bytes[:8] == b"MOLDPAK1", (
        "exported .moldpack missing MOLDPAK1 header magic"
    )
    hdr_version, hdr_flags, hdr_assets, hdr_scenes, hdr_hash = struct.unpack_from(
        "<IIIIQ", pack_bytes, 8
    )
    assert hdr_version == 1 and hdr_flags == 1, (
        f"unexpected MOLDPAK1 header version/flags: v={hdr_version} flags={hdr_flags}"
    )
    assert hdr_assets == 1 and hdr_scenes == 0, (
        f"unexpected MOLDPAK1 counts: assets={hdr_assets} scenes={hdr_scenes}"
    )

    # Reset and render alpha-cutout fern cluster cards in material shading mode.
    sess.call("undo_redo", {"action": "reset"})
    sess.call(
        "build_foliage",
        {
            "kind": "foliage_cards",
            "card_kind": "fern_cluster",
            "card_count": 4,
            "texture_resolution": 64,
        },
    )
    fern_png_path = sess.work_dir / "fern_material.png"
    sess.call(
        "render_preview",
        {
            "format": "png",
            "shading": "material",
            "view": "front",
            "size": 160,
            "annotate": False,
            "path": str(fern_png_path),
        },
    )
    fern_png = fern_png_path.read_bytes()
    assert len(fern_png) > 64 and fern_png.startswith(PNG_MAGIC), (
        "invalid alpha-cutout fern material preview PNG"
    )

    if sess.preview_dir is not None:
        sess.preview_dir.mkdir(parents=True, exist_ok=True)
        (sess.preview_dir / "27_terrain_vcolor.png").write_bytes(vcolor_png)
        (sess.preview_dir / "27_terrain_material.png").write_bytes(mat_png)
        (sess.preview_dir / "27_fern_material.png").write_bytes(fern_png)

    metrics = (
        f"MOLDPAK1=v1({len(pack_bytes)}B,lods={exp['lods']},ucx={exp['colliders']},"
        f"png={exp['embedded_textures']},COLOR0=1) render=vcolor+pbr+alpha_cutout"
    )
    return metrics, {
        "moldpack_bytes": len(pack_bytes),
        "moldpack_version": hdr_version,
        "moldpack_hash": f"{hdr_hash:016x}",
        "moldpack_lods": int(exp["lods"]),
        "moldpack_colliders": int(exp["colliders"]),
        "moldpack_textures": int(exp["embedded_textures"]),
        "vcolor_png_bytes": len(vcolor_png),
        "material_png_bytes": len(mat_png),
        "fern_alpha_png_bytes": len(fern_png),
    }


def bench_phase28_cardinal_roles_scene_moldpack_and_preview(
    sess: BenchSession,
) -> tuple[str, dict[str, Any]]:
    """28. Auto-published $top primitive role -> flush gap=0.0 atlas + assembly MOLDPAK1 + render_preview(source='assembly') -> scene MOLDPAK1 + render_preview(source='scene') -> fern_cards.glb roundtrip."""
    # 1. Box primitive auto-publishes $top -> direct inset_faces with zero select_geometry calls.
    prim = sess.call(
        "build_primitive",
        {"kind": "box", "size": [2.0, 2.0, 1.0]},
    )["data"]
    assert "top" in (prim.get("cardinal_roles") or []), (
        f"expected 'top' in build_primitive cardinal_roles: {prim}"
    )
    inset = sess.call(
        "inset_faces",
        {"target": "$top", "distance": 0.2, "depth": -0.2},
    )["data"]
    assert int(inset.get("current_revision", 0)) >= 2, f"inset_faces($top) failed: {inset}"

    # 2. Flush gap=0.0 assemble_parts -> atlas GLB + indexed MOLDPAK1 + render_preview(source='assembly').
    sess.call("undo_redo", {"action": "reset"})
    asm_atlas_path = sess.work_dir / "phase28_flush_atlas.glb"
    asm_pack_path = sess.work_dir / "phase28_assembly.moldpack"
    asm = sess.call(
        "assemble_parts",
        {
            "parts": [
                {
                    "name": "pedestal_base",
                    "source": "primitive",
                    "primitive": {"kind": "box", "size": [2.0, 2.0, 0.8]},
                    "material_preset": "weathered_stone",
                },
                {
                    "name": "pedestal_cap",
                    "source": "primitive",
                    "primitive": {"kind": "box", "size": [1.2, 1.2, 0.6]},
                    "material_preset": "brushed_metal",
                },
            ],
            "instances": [
                {"name": "base_0", "part": "pedestal_base", "translation": [0.0, 0.0, 0.0]},
                {
                    "name": "cap_0",
                    "part": "pedestal_cap",
                    "mate_above": {"target": "base_0", "gap": 0.0},
                },
            ],
            "atlas_resolution": 128,
            "export_atlas_glb_path": str(asm_atlas_path),
            "export_moldpack_path": str(asm_pack_path),
        },
    )["data"]
    assert asm.get("atlas", {}).get("draw_calls") == 1, f"expected 1 atlas draw call: {asm}"
    assert asm.get("atlas", {}).get("uv_overlaps") == 0, f"expected 0 atlas UV overlaps: {asm}"
    assert asm.get("moldpack", {}).get("indexed") is True, f"expected indexed assembly MOLDPAK1: {asm}"
    asm_pack_bytes = asm_pack_path.read_bytes()
    assert len(asm_pack_bytes) > 32 and asm_pack_bytes[:8] == b"MOLDPAK1"
    asm_ver, asm_flags, asm_assets, asm_scenes, _ = struct.unpack_from("<IIIIQ", asm_pack_bytes, 8)
    assert asm_ver == 1 and asm_flags == 1 and asm_assets == 2 and asm_scenes == 1

    asm_png_path = sess.work_dir / "phase28_assembly.png"
    sess.call(
        "render_preview",
        {
            "source": "assembly",
            "format": "png",
            "shading": "material",
            "view": "three_quarter",
            "size": 160,
            "annotate": False,
            "path": str(asm_png_path),
        },
    )
    asm_png = asm_png_path.read_bytes()
    assert len(asm_png) > 64 and asm_png.startswith(PNG_MAGIC), "invalid assembly preview PNG"

    # 3. Carved river COLOR_0 terrain + fern_cards -> build_scene(export_moldpack_path) + render_preview(source='scene').
    sess.call("undo_redo", {"action": "reset"})
    sess.call(
        "build_terrain",
        {
            "kind": "heightfield",
            "preset": "rolling_hills",
            "size": [12.0, 12.0],
            "divisions": [10, 10],
        },
    )
    sess.call(
        "build_terrain",
        {
            "kind": "carve_path",
            "carve_kind": "river",
            "path_points": [[-5.0, 0.0], [0.0, 0.6], [5.0, -0.2]],
            "path_width": 2.0,
            "bank_falloff": 1.4,
            "depth": 0.55,
            "paint_vertex_colors": True,
        },
    )
    sess.call(
        "bake_pbr_maps",
        {"vertex_color_mode": "terrain_splat", "vertex_colors_only": True},
    )
    terrain_gbin = sess.work_dir / "phase28_terrain.gbin"
    sess.call("export_mesh", {"action": "save_binary", "path": str(terrain_gbin)})

    sess.call("undo_redo", {"action": "reset"})
    sess.call(
        "build_foliage",
        {
            "kind": "foliage_cards",
            "card_kind": "fern_cluster",
            "card_count": 4,
            "texture_resolution": 64,
        },
    )
    scene_pack_path = sess.work_dir / "phase28_scene.moldpack"
    scene_res = sess.call(
        "build_scene",
        {
            "scene_name": "primitive_glade",
            "terrain_asset": "river_terrain",
            "assets": [
                {
                    "name": "river_terrain",
                    "source": "checkpoint",
                    "checkpoint_path": str(terrain_gbin),
                },
                {"name": "fern_cards", "source": "current"},
            ],
            "placements": [
                {
                    "name": "fern_hero",
                    "asset": "fern_cards",
                    "layer": "foliage",
                    "drop_on_terrain_xy": [2.0, 2.0],
                    "sink_offset": 0.02,
                }
            ],
            "scatters": [
                {
                    "layer": "ferns",
                    "asset": "fern_cards",
                    "seed": 28,
                    "min_spacing": 2.4,
                    "max_instances": 4,
                    "sink_offset": 0.02,
                }
            ],
            "export_moldpack_path": str(scene_pack_path),
        },
    )["data"]
    assert scene_res.get("moldpack", {}).get("indexed") is True, (
        f"expected indexed scene MOLDPAK1: {scene_res}"
    )
    scene_pack_bytes = scene_pack_path.read_bytes()
    assert len(scene_pack_bytes) > 32 and scene_pack_bytes[:8] == b"MOLDPAK1"
    sc_ver, sc_flags, sc_assets, sc_scenes, _ = struct.unpack_from("<IIIIQ", scene_pack_bytes, 8)
    assert sc_ver == 1 and sc_flags == 1 and sc_assets >= 2 and sc_scenes == 1

    scene_png_path = sess.work_dir / "phase28_scene.png"
    sess.call(
        "render_preview",
        {
            "source": "scene",
            "format": "png",
            "shading": "material",
            "view": "three_quarter",
            "size": 160,
            "annotate": False,
            "path": str(scene_png_path),
        },
    )
    scene_png = scene_png_path.read_bytes()
    assert len(scene_png) > 64 and scene_png.startswith(PNG_MAGIC), "invalid scene preview PNG"

    # 4. Crossed-card fern_cards.glb roundtrip via import_mesh (auto-allows double-sided MASK).
    fern_glb_path = sess.work_dir / "phase28_fern_cards.glb"
    sess.call(
        "export_mesh",
        {"action": "export_glb", "path": str(fern_glb_path), "asset_name": "fern_cards"},
    )
    sess.call("undo_redo", {"action": "reset"})
    imp = sess.call(
        "import_mesh",
        {"path": str(fern_glb_path), "replace": True},
    )["data"]
    assert imp.get("status") == "ok", f"fern_cards.glb roundtrip import failed: {imp}"
    assert imp.get("allow_self_intersections") is True, (
        f"expected auto-enabled allow_self_intersections on fern GLB: {imp}"
    )
    assert int(imp.get("embedded_textures_imported", 0)) >= 1, (
        f"expected embedded fern PNG preserved on import: {imp}"
    )

    if sess.preview_dir is not None:
        sess.preview_dir.mkdir(parents=True, exist_ok=True)
        (sess.preview_dir / "28_assembly_material.png").write_bytes(asm_png)
        (sess.preview_dir / "28_scene_material.png").write_bytes(scene_png)

    metrics = (
        f"$top=ok flush_atlas=1dc asm_pak={len(asm_pack_bytes)}B "
        f"scene_pak={len(scene_pack_bytes)}B(idx=1) fern_rt_tex={imp['embedded_textures_imported']}"
    )
    return metrics, {
        "assembly_moldpack_bytes": len(asm_pack_bytes),
        "scene_moldpack_bytes": len(scene_pack_bytes),
        "assembly_png_bytes": len(asm_png),
        "scene_png_bytes": len(scene_png),
        "fern_roundtrip_textures": int(imp["embedded_textures_imported"]),
    }


def bench_phase29_tiled_terrain_modular_kit_ragdoll_ik(
    sess: BenchSession,
) -> tuple[str, dict[str, Any]]:
    """Workflow #29: seam-matched 2x2 streaming terrain, 7-piece 1-draw-call modular kit, ragdoll, clip blend, root-motion & 2-bone IK."""
    # 1. Seam-matched 2x2 river-carved COLOR_0 tiled streaming terrain -> indexed MOLDPAK1 + vcolor PNG.
    terrain_pack_path = sess.work_dir / "phase29_tiled_terrain.moldpack"
    terrain_res = sess.call(
        "build_terrain",
        {
            "kind": "tiled_heightfield",
            "tiles_x": 2,
            "tiles_y": 2,
            "tile_size": 8.0,
            "subdivisions_per_tile": 6,
            "carve_kind": "river",
            "path_points": [[-7.0, -2.0], [0.0, 0.5], [7.0, 2.0]],
            "texture_resolution": 64,
            "export_moldpack_path": str(terrain_pack_path),
        },
    )["data"]
    assert terrain_res.get("status") == "ok", f"tiled_heightfield failed: {terrain_res}"
    assert int(terrain_res.get("tile_count", 0)) == 4, f"expected 4 tiles: {terrain_res}"
    seam_pos = float(terrain_res.get("max_seam_pos_error", 1.0))
    seam_col = float(terrain_res.get("max_seam_color_error", 1.0))
    assert seam_pos < 1e-5 and seam_col < 1e-5, (
        f"expected zero seam errors, got pos={seam_pos} col={seam_col}: {terrain_res}"
    )
    assert terrain_res.get("moldpack", {}).get("indexed") is True, (
        f"expected indexed terrain MOLDPAK1: {terrain_res}"
    )
    terrain_pack_bytes = terrain_pack_path.read_bytes()
    assert len(terrain_pack_bytes) > 32 and terrain_pack_bytes[:8] == b"MOLDPAK1"
    t_ver, t_flags, t_assets, t_scenes, _ = struct.unpack_from("<IIIIQ", terrain_pack_bytes, 8)
    assert t_ver == 1 and t_flags == 1 and t_assets == 4 and t_scenes == 1

    terrain_png_path = sess.work_dir / "phase29_terrain_vcolor.png"
    sess.call(
        "render_preview",
        {
            "format": "png",
            "shading": "vcolor",
            "view": "three_quarter",
            "size": 128,
            "annotate": False,
            "path": str(terrain_png_path),
        },
    )
    terrain_png = terrain_png_path.read_bytes()
    assert len(terrain_png) > 64 and terrain_png.startswith(PNG_MAGIC), "invalid terrain vcolor PNG"

    # 2. 7-piece 1-draw-call modular level kit -> indexed MOLDPAK1 + 4-PNG GLB + material PNG.
    sess.call("undo_redo", {"action": "reset"})
    kit_pack_path = sess.work_dir / "phase29_modular_kit.moldpack"
    kit_glb_path = sess.work_dir / "phase29_modular_kit.glb"
    kit_res = sess.call(
        "build_architecture",
        {
            "kind": "modular_kit",
            "grid_size": 2.0,
            "texture_resolution": 64,
            "export_moldpack_path": str(kit_pack_path),
            "export_glb_path": str(kit_glb_path),
        },
    )["data"]
    assert kit_res.get("status") == "ok", f"modular_kit failed: {kit_res}"
    assert int(kit_res.get("piece_count", 0)) == 7, f"expected 7 pieces: {kit_res}"
    assert kit_res.get("moldpack", {}).get("indexed") is True, (
        f"expected indexed modular_kit MOLDPAK1: {kit_res}"
    )
    kit_glb_bytes = kit_glb_path.read_bytes()
    assert len(kit_glb_bytes) > 20 and kit_glb_bytes[:4] == b"glTF"
    kit_json_len = struct.unpack_from("<I", kit_glb_bytes, 12)[0]
    kit_doc = json.loads(kit_glb_bytes[20 : 20 + kit_json_len].decode("utf-8"))
    assert len(kit_doc.get("materials", [])) == 1, f"expected 1 material in kit GLB: {kit_doc}"
    assert len(kit_doc.get("images", [])) == 4, f"expected 4 PNG images in kit GLB: {kit_doc}"
    assert len(kit_doc["meshes"][0]["primitives"]) == 1, f"expected 1 draw call in kit GLB: {kit_doc}"

    kit_pack_bytes = kit_pack_path.read_bytes()
    assert len(kit_pack_bytes) > 32 and kit_pack_bytes[:8] == b"MOLDPAK1"
    k_ver, k_flags, k_assets, k_scenes, _ = struct.unpack_from("<IIIIQ", kit_pack_bytes, 8)
    assert k_ver == 1 and k_flags == 1 and k_assets == 7 and k_scenes == 1

    kit_png_path = sess.work_dir / "phase29_kit_material.png"
    sess.call(
        "render_preview",
        {
            "format": "png",
            "shading": "material",
            "view": "three_quarter",
            "size": 128,
            "annotate": False,
            "path": str(kit_png_path),
        },
    )
    kit_png = kit_png_path.read_bytes()
    assert len(kit_png) > 64 and kit_png.startswith(PNG_MAGIC), "invalid kit material PNG"

    # 3. Rigged biped: fit_ragdoll + blend_clips + extract_root_motion + solve_two_bone_ik.
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "box", "size": [1.2, 0.8, 2.0]})
    sess.call("subdivide_or_smooth", {"levels": 2})
    sess.call("rig_and_skin", {"action": "auto_rig", "preset": "biped"})
    sess.call(
        "rig_and_skin",
        {"action": "add_procedural_clip", "anim_preset": "idle_breathe", "duration": 2.0},
    )
    sess.call(
        "rig_and_skin",
        {"action": "add_procedural_clip", "anim_preset": "walk_cycle", "duration": 1.2},
    )
    ragdoll = sess.call("rig_and_skin", {"action": "fit_ragdoll"})["data"]
    assert int(ragdoll.get("capsule_count", 0)) == 13, f"expected 13 capsules: {ragdoll}"
    total_mass = float(ragdoll.get("total_mass_kg", 0.0))
    assert total_mass > 0.0, f"expected positive ragdoll mass: {ragdoll}"

    blended = sess.call(
        "rig_and_skin",
        {
            "action": "blend_clips",
            "clip_a": "idle_breathe",
            "clip_b": "walk_cycle",
            "alpha": 0.5,
            "clip_name": "walk_idle_50",
            "sample_count": 9,
        },
    )["data"]
    assert int(blended.get("key_count", 0)) == 9, f"expected 9 blended keys: {blended}"
    assert int(blended.get("total_clips", 0)) == 3, f"expected 3 clips: {blended}"

    rm = sess.call(
        "rig_and_skin",
        {
            "action": "extract_root_motion",
            "clip_name": "walk_cycle",
            "root_bone_index": 0,
            "replace_clip": True,
        },
    )["data"]
    assert float(rm.get("motion", {}).get("duration_sec", 0.0)) > 0.0, f"invalid root motion: {rm}"

    ik = sess.call(
        "rig_and_skin",
        {
            "action": "solve_two_bone_ik",
            "root": [0.0, 0.0, 1.0],
            "mid": [0.0, 0.05, 0.5],
            "end": [0.0, 0.0, 0.0],
            "target": [0.0, 0.15, 0.2],
            "pole_dir": [0.0, 1.0, 0.0],
        },
    )["data"]
    ik_err = float(ik.get("reach_error", 1.0))
    assert ik_err < 1e-4 and ik.get("clamped") is False, f"expected exact 2-bone IK: {ik}"

    if sess.preview_dir is not None:
        sess.preview_dir.mkdir(parents=True, exist_ok=True)
        (sess.preview_dir / "29_tiled_terrain_vcolor.png").write_bytes(terrain_png)
        (sess.preview_dir / "29_modular_kit_material.png").write_bytes(kit_png)

    metrics = (
        f"tiles=4(seam={seam_pos:.1e}) kit=7pc/1dc ragdoll=13cap({total_mass:.1f}kg) "
        f"blend=3clips ik_err={ik_err:.1e}"
    )
    return metrics, {
        "terrain_moldpack_bytes": len(terrain_pack_bytes),
        "kit_moldpack_bytes": len(kit_pack_bytes),
        "kit_glb_bytes": len(kit_glb_bytes),
        "ragdoll_capsules": int(ragdoll["capsule_count"]),
        "ragdoll_mass_kg": total_mass,
        "ik_reach_error": ik_err,
    }


def bench_phase30_character_mirror_weld_hair_transfer_audit_turnaround(
    sess: BenchSession,
) -> tuple[str, dict[str, Any]]:
    """Workflow #30: symmetry mirror_weld, biped rig + facial morphs + mirror_morph/weights, character_audit, 4-panel character_turnaround, surface-snapped alpha_cards hair, body->garment weight transfer & rigid helmet attach."""
    # 1. Half-body box on x in [0, 0.4] -> mirror_weld(axis='x') -> symmetric watertight body.
    sess.call("build_primitive", {"kind": "box", "size": [0.4, 0.36, 1.8]})
    sess.call("transform_or_pattern", {"mode": "translate", "offset": [0.2, 0.0, 0.9]})
    mirror = sess.call("transform_or_pattern", {"mode": "mirror_weld", "axis": "x"})["data"]
    assert mirror.get("status") == "ok", f"mirror_weld failed: {mirror}"
    assert mirror.get("closed_manifold") is True, f"expected closed_manifold=True: {mirror}"
    welded = int(mirror.get("welded_center_vertices", 0))
    assert welded >= 4, f"expected >= 4 welded center vertices: {mirror}"

    # 2. Subdivide + ground on Z=0 -> biped auto_rig + clips + facial morphs + L/R mirroring.
    sess.call("subdivide_or_smooth", {"levels": 2})
    full = sess.call("inspect_scene", {"view": "full"})["data"]
    min_z = float((full.get("mesh") or {}).get("bounds", {}).get("min", [0.0, 0.0, 0.0])[2])
    if abs(min_z) > 1e-6:
        sess.call("transform_or_pattern", {"mode": "translate", "offset": [0.0, 0.0, -min_z]})

    sess.call("rig_and_skin", {"action": "auto_rig", "preset": "biped"})
    sess.call(
        "rig_and_skin",
        {
            "action": "add_procedural_clip",
            "anim_preset": "idle_breathe",
            "duration": 2.0,
            "amplitude": 0.8,
        },
    )
    sess.call(
        "rig_and_skin",
        {
            "action": "add_procedural_clip",
            "anim_preset": "walk_cycle",
            "duration": 1.2,
            "amplitude": 0.65,
        },
    )
    sess.call(
        "rig_and_skin",
        {
            "action": "add_morph_target",
            "morph_name": "smile",
            "morph_preset": "smile",
            "strength": 0.75,
        },
    )
    sess.call(
        "rig_and_skin",
        {
            "action": "add_morph_target",
            "morph_name": "blink_l",
            "morph_preset": "blink_l",
            "strength": 0.8,
        },
    )
    mir_morph = sess.call(
        "rig_and_skin",
        {
            "action": "mirror_morph",
            "source_morph_name": "blink_l",
            "morph_name": "blink_r",
        },
    )["data"]
    assert int(mir_morph.get("total_morph_targets", 0)) == 3, f"mirror_morph failed: {mir_morph}"
    assert int(mir_morph.get("vertex_deltas", 0)) > 0, f"expected blink_r deltas: {mir_morph}"

    mir_w = sess.call("rig_and_skin", {"action": "mirror_weights"})["data"]
    assert int(mir_w.get("paired_bones", 0)) == 8, f"mirror_weights failed: {mir_w}"

    # 3. Quantitative character_audit + 4-panel character_turnaround PNG + export rigged body GLB.
    audit = sess.call("check_quality", {"mode": "character_audit"})["data"]
    assert audit.get("is_grounded") is True, f"character_audit not grounded: {audit}"
    assert audit.get("watertight") is True, f"character_audit not watertight: {audit}"
    assert audit.get("animation_ready") is True, f"character_audit not animation_ready: {audit}"

    turnaround_path = sess.work_dir / "phase30_character_turnaround.png"
    sess.call(
        "render_preview",
        {
            "view": "character_turnaround",
            "shading": "material",
            "size": 256,
            "path": str(turnaround_path),
        },
    )
    turnaround_png = turnaround_path.read_bytes()
    assert len(turnaround_png) > 64 and turnaround_png.startswith(PNG_MAGIC), (
        "invalid character_turnaround PNG"
    )

    body_glb = sess.work_dir / "phase30_body.glb"
    sess.call("rig_and_skin", {"action": "export_skinned_glb", "path": str(body_glb)})
    assert body_glb.exists(), "expected exported body GLB"

    # 4. Surface-snapped alpha_cards hair.
    hair = sess.call(
        "rig_and_skin",
        {
            "action": "add_hair",
            "hair_style": "swept_back",
            "geometry_mode": "alpha_cards",
            "snap_to_active": True,
            "replace": True,
            "texture_resolution": 64,
        },
    )["data"]
    assert hair.get("is_alpha_masked") is True, f"expected alpha_masked hair: {hair}"
    assert hair.get("snapped_to_surface") is True, f"expected surface-snapped hair: {hair}"
    assert int(hair.get("embedded_textures", 0)) >= 1, f"expected >= 1 hair PNG: {hair}"

    # 5. Transfer body skin weights onto a fitted garment shell.
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "box", "size": [0.90, 0.48, 1.88]})
    sess.call("transform_or_pattern", {"mode": "translate", "offset": [0.0, 0.0, 0.90]})
    sess.call("subdivide_or_smooth", {"levels": 1})
    xfer = sess.call(
        "rig_and_skin",
        {"action": "transfer_weights", "source_glb_path": str(body_glb)},
    )["data"]
    xfer_verts = int(xfer.get("transferred_vertices", 0))
    assert xfer_verts > 0, f"transfer_weights failed: {xfer}"
    assert int(xfer.get("bones", 0)) == 13, f"expected 13 transferred bones: {xfer}"

    # 6. Rigid helmet bone attach.
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "box", "size": [0.32, 0.32, 0.28]})
    rigid = sess.call(
        "rig_and_skin",
        {"action": "attach_rigid", "bone_name": "head", "preset": "biped"},
    )["data"]
    bound_verts = int(rigid.get("bound_vertices", 0))
    assert bound_verts > 0 and rigid.get("bone_name") == "head", f"attach_rigid failed: {rigid}"

    if sess.preview_dir is not None:
        sess.preview_dir.mkdir(parents=True, exist_ok=True)
        (sess.preview_dir / "30_character_turnaround.png").write_bytes(turnaround_png)

    metrics = (
        f"mirror_weld={welded}v morphs=3 sym_bones=8 hair={hair['triangle_count']}tri/1png "
        f"xfer={xfer_verts}v rigid_head={bound_verts}v audit=ready"
    )
    return metrics, {
        "welded_center_vertices": welded,
        "mirrored_bones": int(mir_w["paired_bones"]),
        "hair_triangles": int(hair["triangle_count"]),
        "hair_embedded_textures": int(hair["embedded_textures"]),
        "transferred_vertices": xfer_verts,
        "rigid_bound_vertices": bound_verts,
        "turnaround_png_bytes": len(turnaround_png),
    }


def bench_phase31_parametric_character_sdf_garment_sheets_and_skinned_moldpack(
    sess: BenchSession,
) -> tuple[str, dict[str, Any]]:
    """Workflow #31: SDF smooth-blend sculpt, parametric Heroic A-pose character base + auto_rig, facial morphs + walk_cycle + custom socket + ragdoll, expression_sheet + pose_sheet + posed single-view render_preview, extended streaming MOLDPAK1 export (flags==3), and zero-poke-through garment shell extraction with automatic weight transfer."""
    # 1. SDF smooth-blend sculpt with labeled mirrored primitives.
    sdf = sess.call(
        "rig_and_skin",
        {
            "action": "sdf_sculpt",
            "resolution": 20,
            "ground_z": True,
            "nodes": [
                {
                    "kind": "ellipsoid",
                    "center": [0.0, 0.0, 0.5],
                    "radii": [0.20, 0.16, 0.25],
                    "blend_radius": 0.05,
                    "label": "core",
                },
                {
                    "kind": "capsule",
                    "start": [0.16, 0.0, 0.58],
                    "end": [0.36, 0.0, 0.42],
                    "radius_start": 0.07,
                    "radius_end": 0.05,
                    "blend_radius": 0.04,
                    "mirror_x": True,
                    "label": "wing",
                },
            ],
        },
    )["data"]
    assert sdf.get("status") == "ok", f"sdf_sculpt failed: {sdf}"
    sdf_tris = int(sdf.get("triangle_count", 0))
    assert sdf_tris > 100, f"expected >100 SDF triangles: {sdf}"

    # 2. Parametric Heroic A-pose character base + auto_rig + walk_cycle + 3 facial morphs.
    base = sess.call(
        "rig_and_skin",
        {
            "action": "build_character_base",
            "archetype": "heroic",
            "pose": "a_pose",
            "resolution": 22,
            "auto_rig": True,
        },
    )["data"]
    assert base.get("status") == "ok", f"build_character_base failed: {base}"
    assert int(base.get("bone_count", 0)) == 13, f"expected 13 biped bones: {base}"
    sym_err = float(base.get("symmetry_error", 1.0))
    assert sym_err < 1e-3, f"expected tight symmetry: {base}"

    sess.call(
        "rig_and_skin",
        {
            "action": "add_procedural_clip",
            "anim_preset": "walk_cycle",
            "duration": 1.2,
            "amplitude": 0.65,
        },
    )
    for mname in ("smile", "snarl", "shock"):
        sess.call(
            "rig_and_skin",
            {
                "action": "add_morph_target",
                "morph_name": mname,
                "morph_preset": mname,
                "strength": 0.75,
            },
        )
    sock = sess.call(
        "rig_and_skin",
        {
            "action": "add_socket",
            "socket_name": "weapon_r",
            "bone_name": "forearm_r",
            "world_position": [0.46, 0.02, 0.98],
        },
    )["data"]
    assert sock.get("status") == "ok", f"add_socket failed: {sock}"

    rag = sess.call("rig_and_skin", {"action": "fit_ragdoll"})["data"]
    assert int(rag.get("capsule_count", 0)) == 13, f"fit_ragdoll failed: {rag}"

    # 3. Render expression_sheet, pose_sheet, and posed single-view PNGs.
    expr_path = sess.work_dir / "phase31_expression_sheet.png"
    sess.call(
        "render_preview",
        {
            "view": "expression_sheet",
            "morph_names": ["smile", "snarl", "shock"],
            "size": 256,
            "aa": False,
            "path": str(expr_path),
        },
    )
    expr_png = expr_path.read_bytes()
    assert len(expr_png) > 64 and expr_png.startswith(PNG_MAGIC), "invalid expression_sheet PNG"

    pose_path = sess.work_dir / "phase31_pose_sheet.png"
    sess.call(
        "render_preview",
        {
            "view": "pose_sheet",
            "clip_name": "walk_cycle",
            "size": 256,
            "aa": False,
            "path": str(pose_path),
        },
    )
    pose_png = pose_path.read_bytes()
    assert len(pose_png) > 64 and pose_png.startswith(PNG_MAGIC), "invalid pose_sheet PNG"

    posed_path = sess.work_dir / "phase31_posed_single.png"
    posed = sess.call(
        "render_preview",
        {
            "view": "three_quarter",
            "clip_name": "walk_cycle",
            "clip_time": 0.3,
            "morph_weights": {"smile": 1.0},
            "size": 192,
            "aa": False,
            "path": str(posed_path),
        },
    )["data"]
    assert posed.get("posed") is True, f"expected posed=True: {posed}"

    # 4. Export extended streaming skinned MOLDPAK1 (flags == 3: indexed + extended skin).
    pack_path = sess.work_dir / "phase31_hero.moldpack"
    pack = sess.call(
        "rig_and_skin",
        {
            "action": "export_skinned_moldpack",
            "path": str(pack_path),
            "asset_name": "hero_p31",
            "include_ragdoll": True,
            "include_sockets": True,
            "indexed": True,
        },
    )["data"]
    assert int(pack.get("flags", 0)) == 3, f"expected flags==3: {pack}"
    assert int(pack.get("ragdoll_capsules", 0)) == 13, f"expected 13 capsules: {pack}"
    assert int(pack.get("sockets", 0)) >= 7, f"expected >= 7 sockets: {pack}"
    pack_bytes = pack_path.read_bytes()
    assert pack_bytes.startswith(b"MOLDPAK1"), "invalid MOLDPAK1 header"

    # 5. Extract zero-poke-through garment shell from $torso + $pelvis with auto weight transfer.
    tunic_glb = sess.work_dir / "phase31_tunic.glb"
    garment = sess.call(
        "rig_and_skin",
        {
            "action": "extract_garment_shell",
            "roles": ["$torso", "$pelvis"],
            "ease": 0.016,
            "thickness": 0.008,
            "hem_flare": 0.012,
            "auto_transfer_weights": True,
            "replace": True,
            "export_glb_path": str(tunic_glb),
        },
    )["data"]
    assert garment.get("weights_transferred") is True, f"garment transfer failed: {garment}"
    assert int(garment.get("bones", 0)) == 13, f"expected 13 garment bones: {garment}"
    assert tunic_glb.exists(), "expected exported skinned garment GLB"

    if sess.preview_dir is not None:
        sess.preview_dir.mkdir(parents=True, exist_ok=True)
        (sess.preview_dir / "31_expression_sheet.png").write_bytes(expr_png)
        (sess.preview_dir / "31_pose_sheet.png").write_bytes(pose_png)

    metrics = (
        f"sdf={sdf_tris}tri base={base['triangle_count']}tri(sym={sym_err:.1e}) "
        f"garment={garment['triangle_count']}tri/13b pack=flags3({pack['ragdoll_capsules']}cap/{pack['sockets']}sock)"
    )
    return metrics, {
        "sdf_triangles": sdf_tris,
        "base_triangles": int(base["triangle_count"]),
        "symmetry_error": sym_err,
        "garment_triangles": int(garment["triangle_count"]),
        "moldpack_bytes": len(pack_bytes),
        "moldpack_flags": int(pack["flags"]),
        "expression_sheet_bytes": len(expr_png),
        "pose_sheet_bytes": len(pose_png),
    }


def bench_phase32_character_pbr_paint_hero_biped_and_non_invalidating_edits(
    sess: BenchSession,
) -> tuple[str, dict[str, Any]]:
    """Workflow #32: 22-bone hero_biped base, non-invalidating post-rig UV unwrap + auto-smooth + FrontierRanger 4-PNG character PBR synthesis, walk_cycle + smile morph + 22-capsule ragdoll, skinned GLB (4 PNGs + 22 joints), extended MOLDPAK1 (flags==3 + 22 capsules), and material character_turnaround preview."""
    # 1. Parametric Heroic A-pose base auto-rigged with 22-bone hero_biped skeleton.
    base = sess.call(
        "rig_and_skin",
        {
            "action": "build_character_base",
            "archetype": "heroic",
            "pose": "a_pose",
            "resolution": 22,
            "auto_rig": True,
            "auto_rig_preset": "hero_biped",
        },
    )["data"]
    assert base.get("status") == "ok", f"build_character_base(hero_biped) failed: {base}"
    assert int(base.get("bone_count", 0)) == 22, f"expected 22 hero_biped bones: {base}"

    # 2. Non-invalidating post-rig attribute edits: unwrap_and_pack_uvs, set_auto_smooth,
    #    and multi-zone FrontierRanger character PBR synthesis.
    uv = sess.call(
        "unwrap_and_pack_uvs",
        {
            "mode": "smart",
            "angle_limit_deg": 45.0,
            "margin": 0.02,
            "texture_size": 128,
        },
    )["data"]
    assert uv.get("rig_preserved") is True, (
        f"expected rig_preserved=True after unwrap_and_pack_uvs: {uv}"
    )

    smooth = sess.call("set_auto_smooth", {"angle_deg": 35.0})["data"]
    assert smooth.get("rig_preserved") is True, (
        f"expected rig_preserved=True after set_auto_smooth: {smooth}"
    )

    synth = sess.call(
        "synthesize_material",
        {
            "character_preset": "frontier_ranger",
            "material_name": "frontier_ranger",
            "resolution": 128,
            "embed_in_session": True,
        },
    )["data"]
    assert synth.get("status") == "ok", f"synthesize_material(frontier_ranger) failed: {synth}"
    assert synth.get("rig_preserved") is True, (
        f"expected rig_preserved=True after character synthesize_material: {synth}"
    )

    # 3. Walk cycle clip, smile facial morph, and 22-capsule ragdoll fit.
    sess.call(
        "rig_and_skin",
        {
            "action": "add_procedural_clip",
            "anim_preset": "walk_cycle",
            "duration": 1.2,
            "amplitude": 0.65,
        },
    )
    sess.call(
        "rig_and_skin",
        {
            "action": "add_morph_target",
            "morph_name": "smile",
            "morph_preset": "smile",
            "strength": 0.75,
        },
    )
    rag = sess.call("rig_and_skin", {"action": "fit_ragdoll"})["data"]
    assert int(rag.get("capsule_count", 0)) == 22, f"expected 22 ragdoll capsules: {rag}"

    # 4. Skinned GLB export -> verify 22 joints + 4 embedded PBR PNGs.
    glb_path = sess.work_dir / "phase32_hero.glb"
    sess.call("rig_and_skin", {"action": "export_skinned_glb", "path": str(glb_path)})
    glb_bytes = glb_path.read_bytes()
    assert len(glb_bytes) > 20 and glb_bytes[:4] == b"glTF", "invalid Phase 32 skinned GLB"
    glb_json_len = struct.unpack_from("<I", glb_bytes, 12)[0]
    glb_doc = json.loads(glb_bytes[20 : 20 + glb_json_len].decode("utf-8"))
    glb_joints = len((glb_doc.get("skins") or [{}])[0].get("joints") or [])
    glb_images = len(glb_doc.get("images") or [])
    assert glb_joints == 22, f"expected 22 joints in skinned GLB, got {glb_joints}"
    assert glb_images == 4, f"expected 4 embedded PNGs in skinned GLB, got {glb_images}"

    # 5. Extended streaming skinned MOLDPAK1 export -> verify flags == 3 + 22 capsules.
    pack_path = sess.work_dir / "phase32_hero.moldpack"
    pack = sess.call(
        "rig_and_skin",
        {
            "action": "export_skinned_moldpack",
            "path": str(pack_path),
            "asset_name": "hero_p32",
            "include_ragdoll": True,
            "include_sockets": True,
            "indexed": True,
        },
    )["data"]
    assert int(pack.get("flags", 0)) == 3, f"expected flags==3: {pack}"
    assert int(pack.get("ragdoll_capsules", 0)) == 22, f"expected 22 ragdoll capsules: {pack}"
    pack_bytes = pack_path.read_bytes()
    assert len(pack_bytes) > 32 and pack_bytes[:8] == b"MOLDPAK1", "invalid Phase 32 MOLDPAK1"
    p_ver, p_flags, _, _, _ = struct.unpack_from("<IIIIQ", pack_bytes, 8)
    assert p_ver == 1 and p_flags == 3, f"expected MOLDPAK1 v1 flags=3, got v={p_ver} flags={p_flags}"

    # 6. Render material-shaded 4-panel character_turnaround PNG.
    turnaround_path = sess.work_dir / "phase32_character_turnaround.png"
    sess.call(
        "render_preview",
        {
            "view": "character_turnaround",
            "shading": "material",
            "size": 256,
            "aa": False,
            "path": str(turnaround_path),
        },
    )
    turnaround_png = turnaround_path.read_bytes()
    assert len(turnaround_png) > 64 and turnaround_png.startswith(PNG_MAGIC), (
        "invalid Phase 32 character_turnaround PNG"
    )

    if sess.preview_dir is not None:
        sess.preview_dir.mkdir(parents=True, exist_ok=True)
        (sess.preview_dir / "32_hero_frontier_ranger_turnaround.png").write_bytes(turnaround_png)

    metrics = (
        f"hero_biped=22b rig_preserved=uv+smooth+pbr glb=22j/4png({len(glb_bytes)}B) "
        f"pack=flags3/22cap({len(pack_bytes)}B) turnaround={len(turnaround_png)}B"
    )
    return metrics, {
        "bones": 22,
        "glb_joints": glb_joints,
        "glb_images": glb_images,
        "glb_bytes": len(glb_bytes),
        "moldpack_flags": p_flags,
        "ragdoll_capsules": int(rag["capsule_count"]),
        "moldpack_bytes": len(pack_bytes),
        "turnaround_png_bytes": len(turnaround_png),
    }


def bench_phase33_quad_retopo_compose_2dc_hero_and_spring_chain(
    sess: BenchSession,
) -> tuple[str, dict[str, Any]]:
    """Workflow #33: Quad-dominant organic retopology (quad_retopo) with automatic skin re-transfer, secondary-motion spring-bone clip baking (bake_spring_chain), and 4-part -> 2-draw-call unified skinned character composition (compose_character -> GLB 2.0 + flags==3 MOLDPAK1)."""
    # 1. Parametric Heroic A-pose base auto-rigged with 22-bone hero_biped skeleton + walk_cycle clip.
    base = sess.call(
        "rig_and_skin",
        {
            "action": "build_character_base",
            "archetype": "heroic",
            "pose": "a_pose",
            "resolution": 22,
            "auto_rig": True,
            "auto_rig_preset": "hero_biped",
        },
    )["data"]
    assert base.get("status") == "ok", f"build_character_base failed: {base}"
    assert int(base.get("bone_count", 0)) == 22, f"expected 22 hero_biped bones: {base}"

    sess.call(
        "rig_and_skin",
        {
            "action": "add_procedural_clip",
            "anim_preset": "walk_cycle",
            "duration": 1.2,
            "amplitude": 0.65,
        },
    )

    # 2. Quad-dominant organic retopology with X-symmetry coupling and automatic skin re-transfer.
    retopo = sess.call(
        "rig_and_skin",
        {
            "action": "quad_retopo",
            "max_dihedral_deg": 38.0,
            "planarity_flatten": 0.65,
            "preserve_symmetry_x": True,
            "smooth_iterations": 1,
            "auto_retransfer": True,
        },
    )["data"]
    assert retopo.get("status") == "ok", f"quad_retopo failed: {retopo}"
    quad_ratio = float(retopo.get("quad_ratio", 0.0))
    assert quad_ratio > 0.35, f"expected quad_ratio > 0.35, got {quad_ratio:.3f}: {retopo}"
    assert retopo.get("weights_retransferred") is True, (
        f"expected weights_retransferred=True after quad_retopo: {retopo}"
    )
    assert int(retopo.get("bones", 0)) == 22, f"expected 22 bones after quad_retopo: {retopo}"

    # 3. Paint FrontierRanger 4-PNG PBR onto retopologized rigged hero (non-invalidating),
    #    bake secondary-motion spring chain into a second clip, and add smile morph.
    synth = sess.call(
        "synthesize_material",
        {
            "character_preset": "frontier_ranger",
            "material_name": "frontier_ranger",
            "resolution": 128,
            "embed_in_session": True,
        },
    )["data"]
    assert synth.get("status") == "ok", f"synthesize_material failed: {synth}"
    assert synth.get("rig_preserved") is True, f"expected rig_preserved=True: {synth}"

    spring = sess.call(
        "rig_and_skin",
        {
            "action": "bake_spring_chain",
            "clip_name": "walk_cycle",
            "bone_names": ["arm_l", "forearm_l", "hand_l"],
            "spring_name": "arm_l_spring",
            "output_clip_name": "walk_cycle_spring",
            "stiffness": 18.0,
            "damping": 0.2,
            "wind": [4.0, 1.5, 0.0],
            "max_angle_rad": 0.55,
            "warmup_cycles": 2,
        },
    )["data"]
    assert spring.get("status") == "ok", f"bake_spring_chain failed: {spring}"
    total_clips = int(spring.get("total_clips", 0))
    assert total_clips == 2, f"expected total_clips == 2 after bake_spring_chain: {spring}"

    sess.call(
        "rig_and_skin",
        {
            "action": "add_morph_target",
            "morph_name": "smile",
            "morph_preset": "smile",
            "strength": 0.75,
        },
    )

    body_glb = sess.work_dir / "phase33_body.glb"
    sess.call("rig_and_skin", {"action": "export_skinned_glb", "path": str(body_glb)})
    assert body_glb.exists(), "expected exported Phase 33 body GLB"

    # 4. Extract zero-poke-through skinned tunic (keeping active body) + surface-snapped alpha hair.
    tunic_glb = sess.work_dir / "phase33_tunic.glb"
    garment = sess.call(
        "rig_and_skin",
        {
            "action": "extract_garment_shell",
            "roles": ["$torso", "$pelvis"],
            "ease": 0.016,
            "thickness": 0.008,
            "hem_flare": 0.012,
            "auto_transfer_weights": True,
            "replace": False,
            "export_glb_path": str(tunic_glb),
        },
    )["data"]
    assert garment.get("weights_transferred") is True, f"tunic transfer failed: {garment}"
    assert tunic_glb.exists(), "expected exported Phase 33 tunic GLB"

    hair_glb = sess.work_dir / "phase33_hair.glb"
    hair = sess.call(
        "rig_and_skin",
        {
            "action": "add_hair",
            "hair_style": "swept_back",
            "geometry_mode": "alpha_cards",
            "snap_to_active": True,
            "replace": True,
            "texture_resolution": 64,
            "export_glb_path": str(hair_glb),
        },
    )["data"]
    assert hair.get("is_alpha_masked") is True, f"expected alpha_masked hair: {hair}"
    assert hair_glb.exists(), "expected exported Phase 33 hair GLB"

    # 5. Build rigid steel helmet mesh and export as static GLB (rigidly attached to 'head' during compose).
    sess.call("undo_redo", {"action": "reset"})
    sess.call("build_primitive", {"kind": "box", "size": [0.26, 0.26, 0.20]})
    sess.call("transform_or_pattern", {"mode": "translate", "offset": [0.0, 0.0, 1.65]})
    sess.call(
        "assign_material",
        {
            "name": "steel_helm",
            "target": "all",
            "base_color": [0.58, 0.60, 0.64, 1.0],
            "metallic": 0.85,
            "roughness": 0.30,
        },
    )
    helmet_glb = sess.work_dir / "phase33_helmet.glb"
    sess.call("export_mesh", {"action": "export_glb", "path": str(helmet_glb)})
    assert helmet_glb.exists(), "expected exported Phase 33 helmet GLB"

    # 6. Compose 4 parts (body + tunic + helmet + hair) into ONE 2-draw-call unified skinned GLB + MOLDPAK1.
    composed_glb = sess.work_dir / "phase33_dressed_hero.glb"
    composed_pack = sess.work_dir / "phase33_dressed_hero.moldpack"
    comp = sess.call(
        "rig_and_skin",
        {
            "action": "compose_character",
            "body_glb_path": str(body_glb),
            "attachments": [
                {"name": "tunic", "glb_path": str(tunic_glb)},
                {
                    "name": "helmet",
                    "glb_path": str(helmet_glb),
                    "rigid_bone_name": "head",
                },
                {
                    "name": "hair",
                    "glb_path": str(hair_glb),
                    "rigid_bone_name": "head",
                    "allow_self_intersections": True,
                },
            ],
            "asset_name": "dressed_ranger_p33",
            "atlas_opaque_materials": True,
            "atlas_resolution": 256,
            "include_ragdoll": True,
            "include_sockets": True,
            "export_glb_path": str(composed_glb),
            "export_moldpack_path": str(composed_pack),
        },
    )["data"]
    assert comp.get("status") == "ok", f"compose_character failed: {comp}"
    draw_calls = int(comp.get("draw_calls", 0))
    opaque_slots = int(comp.get("opaque_slots", 0))
    alpha_mask_slots = int(comp.get("alpha_mask_slots", 0))
    moldpack_flags = int(comp.get("moldpack_flags", 0))
    assert int(comp.get("part_count", 0)) == 4, f"expected 4 parts: {comp}"
    assert draw_calls == 2, f"expected draw_calls == 2, got {draw_calls}: {comp}"
    assert opaque_slots == 1, f"expected opaque_slots == 1, got {opaque_slots}: {comp}"
    assert alpha_mask_slots == 1, f"expected alpha_mask_slots == 1, got {alpha_mask_slots}: {comp}"
    assert moldpack_flags == 3, f"expected moldpack_flags == 3, got {moldpack_flags}: {comp}"
    assert int(comp.get("clips", 0)) == 2, f"expected 2 clips in composed hero: {comp}"

    glb_bytes = composed_glb.read_bytes()
    assert len(glb_bytes) > 20 and glb_bytes[:4] == b"glTF", "invalid composed GLB"
    glb_json_len = struct.unpack_from("<I", glb_bytes, 12)[0]
    glb_doc = json.loads(glb_bytes[20 : 20 + glb_json_len].decode("utf-8"))
    assert len(glb_doc.get("materials") or []) == 2, f"expected 2 GLB materials: {glb_doc.get('materials')}"
    assert len((glb_doc.get("skins") or [{}])[0].get("joints") or []) == 22
    assert len(glb_doc.get("animations") or []) == 2

    pack_bytes = composed_pack.read_bytes()
    assert len(pack_bytes) > 32 and pack_bytes[:8] == b"MOLDPAK1", "invalid composed MOLDPAK1"
    p_ver, p_flags, _, _, _ = struct.unpack_from("<IIIIQ", pack_bytes, 8)
    assert p_ver == 1 and p_flags == 3, f"expected MOLDPAK1 v1 flags=3, got v={p_ver} flags={p_flags}"

    metrics = (
        f"quad_ratio={quad_ratio:.2f} clips={total_clips}(spring) "
        f"compose=4p->{draw_calls}dc({opaque_slots}op+{alpha_mask_slots}mask) "
        f"glb={len(glb_bytes)}B pack=flags{moldpack_flags}({len(pack_bytes)}B)"
    )
    return metrics, {
        "quad_ratio": quad_ratio,
        "quad_count": int(retopo.get("quad_count", 0)),
        "total_clips": total_clips,
        "part_count": int(comp["part_count"]),
        "draw_calls": draw_calls,
        "opaque_slots": opaque_slots,
        "alpha_mask_slots": alpha_mask_slots,
        "moldpack_flags": moldpack_flags,
        "glb_bytes": len(glb_bytes),
        "moldpack_bytes": len(pack_bytes),
    }


def bench_phase34_motion_library_and_cross_proportion_retarget(
    sess: BenchSession,
) -> tuple[str, dict[str, Any]]:
    """Workflow #34: Phase 34 game locomotion & combat motion library (run_cycle, sword_slash, bow_draw, jump_land) on a 22-bone Heroic character -> cross-proportion retarget_clip(retarget_all=True) onto a 1.40 m Stout 22-bone character -> skinned GLB export + sword_slash pose_sheet render."""
    # 1. Build 22-bone Heroic A-pose character and author 4 Phase 34 locomotion/combat clips.
    hero = sess.call(
        "rig_and_skin",
        {
            "action": "build_character_base",
            "archetype": "heroic",
            "pose": "a_pose",
            "resolution": 22,
            "auto_rig": True,
            "auto_rig_preset": "hero_biped",
        },
    )["data"]
    assert hero.get("status") == "ok", f"build_character_base(heroic) failed: {hero}"
    assert int(hero.get("bone_count", 0)) == 22, f"expected 22 hero_biped bones: {hero}"

    for preset, duration in (
        ("run_cycle", 0.75),
        ("sword_slash", 0.85),
        ("bow_draw", 1.1),
        ("jump_land", 1.0),
    ):
        clip_res = sess.call(
            "rig_and_skin",
            {
                "action": "add_procedural_clip",
                "anim_preset": preset,
                "duration": duration,
                "amplitude": 0.85,
            },
        )["data"]
        assert clip_res.get("status") == "ok", f"add_procedural_clip({preset}) failed: {clip_res}"

    hero_motions_glb = sess.work_dir / "hero_motions.glb"
    sess.call(
        "rig_and_skin",
        {"action": "export_skinned_glb", "path": str(hero_motions_glb)},
    )
    assert hero_motions_glb.exists(), "expected exported hero_motions.glb"
    hero_glb_bytes = hero_motions_glb.read_bytes()
    assert len(hero_glb_bytes) > 20 and hero_glb_bytes[:4] == b"glTF", "invalid hero_motions.glb"
    hero_json_len = struct.unpack_from("<I", hero_glb_bytes, 12)[0]
    hero_doc = json.loads(hero_glb_bytes[20 : 20 + hero_json_len].decode("utf-8"))
    assert len(hero_doc.get("animations") or []) == 4, (
        f"expected 4 animations in hero_motions.glb: {hero_doc.get('animations')}"
    )

    # 2. Reset and build 1.40 m Stout ally with 22-bone hero_biped rig.
    sess.call("undo_redo", {"action": "reset"})
    stout = sess.call(
        "rig_and_skin",
        {
            "action": "build_character_base",
            "archetype": "stout",
            "pose": "a_pose",
            "height": 1.40,
            "resolution": 22,
            "auto_rig": True,
            "auto_rig_preset": "hero_biped",
        },
    )["data"]
    assert stout.get("status") == "ok", f"build_character_base(stout) failed: {stout}"
    assert int(stout.get("bone_count", 0)) == 22, f"expected 22 stout hero_biped bones: {stout}"

    # 3. Retarget all 4 clips from Heroic (1.75 m) onto Stout (1.40 m).
    retarget = sess.call(
        "rig_and_skin",
        {
            "action": "retarget_clip",
            "source_glb_path": str(hero_motions_glb),
            "retarget_all": True,
        },
    )["data"]
    assert retarget.get("status") == "ok", f"retarget_clip failed: {retarget}"
    matched_bones = int(retarget.get("matched_bones", 0))
    root_height_scale = float(retarget.get("root_height_scale", 1.0))
    total_clips = int(retarget.get("total_clips", 0))
    assert matched_bones == 22, f"expected matched_bones == 22, got {matched_bones}: {retarget}"
    assert root_height_scale < 0.85, (
        f"expected root_height_scale < 0.85, got {root_height_scale:.4f}: {retarget}"
    )
    assert total_clips == 4, f"expected total_clips == 4, got {total_clips}: {retarget}"

    # 4. Export stout_retargeted.glb and render sword_slash pose_sheet.
    stout_glb = sess.work_dir / "stout_retargeted.glb"
    sess.call(
        "rig_and_skin",
        {"action": "export_skinned_glb", "path": str(stout_glb)},
    )
    assert stout_glb.exists(), "expected exported stout_retargeted.glb"
    stout_glb_bytes = stout_glb.read_bytes()
    assert len(stout_glb_bytes) > 20 and stout_glb_bytes[:4] == b"glTF", (
        "invalid stout_retargeted.glb"
    )
    stout_json_len = struct.unpack_from("<I", stout_glb_bytes, 12)[0]
    stout_doc = json.loads(stout_glb_bytes[20 : 20 + stout_json_len].decode("utf-8"))
    assert len((stout_doc.get("skins") or [{}])[0].get("joints") or []) == 22
    assert len(stout_doc.get("animations") or []) == 4

    pose_sheet_path = sess.work_dir / "phase34_stout_sword_slash_pose_sheet.png"
    sess.call(
        "render_preview",
        {
            "view": "pose_sheet",
            "clip_name": "sword_slash",
            "size": 256,
            "aa": False,
            "path": str(pose_sheet_path),
        },
    )
    pose_sheet_png = pose_sheet_path.read_bytes()
    assert len(pose_sheet_png) > 64 and pose_sheet_png.startswith(PNG_MAGIC), (
        "invalid Phase 34 sword_slash pose_sheet PNG"
    )

    if sess.preview_dir is not None:
        sess.preview_dir.mkdir(parents=True, exist_ok=True)
        (sess.preview_dir / "34_stout_sword_slash_pose_sheet.png").write_bytes(pose_sheet_png)

    metrics = (
        f"retarget=22b({matched_bones}) scale={root_height_scale:.3f} clips={total_clips} "
        f"stout_glb={len(stout_glb_bytes)}B pose_sheet={len(pose_sheet_png)}B"
    )
    return metrics, {
        "matched_bones": matched_bones,
        "root_height_scale": root_height_scale,
        "total_clips": total_clips,
        "hero_glb_bytes": len(hero_glb_bytes),
        "stout_glb_bytes": len(stout_glb_bytes),
        "pose_sheet_png_bytes": len(pose_sheet_png),
    }


BENCHMARKS: list[tuple[str, Callable[[BenchSession], tuple[str, dict[str, Any]]]]] = [
    ("enclosure_recessed_boss", bench_enclosure_recessed_boss),
    ("drilled_flange_bracket", bench_drilled_flange_bracket),
    ("stepped_collar_solid", bench_stepped_collar_solid),
    ("heatsink_fin_array", bench_heatsink_fin_array),
    ("subdivided_organic_pod", bench_subdivided_organic_pod),
    ("parallel_variant_trade_study", bench_parallel_variant_trade_study),
    ("multipart_asset_assembly", bench_multipart_asset_assembly),
    ("precision_f64_roundtrip", bench_precision_f64_roundtrip),
    ("high_density_4096tri_spatial", bench_high_density_4096tri_spatial),
    ("binary_checkpoint_persistence", bench_binary_checkpoint_persistence),
    ("revolved_stepped_vessel", bench_revolved_stepped_vessel),
    ("lofted_duct_transition", bench_lofted_duct_transition),
    ("swept_3d_pipe", bench_swept_3d_pipe),
    ("shelled_enclosure_cutaway", bench_shelled_enclosure_cutaway),
    ("angled_plane_cut_section", bench_angled_plane_cut_section),
    ("game_prop_pbr_uv_lod_collision_glb", bench_game_prop_pbr_uv_lod_collision_glb),
    ("world_kit_and_baked_pbr_asset", bench_world_kit_and_baked_pbr_asset),
    ("sculpted_rock_and_high_to_low_bake", bench_sculpted_rock_and_high_to_low_bake),
    ("multiparts_assembly_clearance_stl_3mf", bench_multiparts_assembly_clearance_stl_3mf),
    ("import_repair_and_reauthor_asset", bench_import_repair_and_reauthor_asset),
    ("rigged_skinned_animated_character_glb", bench_rigged_skinned_animated_character_glb),
    ("instanced_biome_scene_scatter_glb", bench_instanced_biome_scene_scatter_glb),
    ("procedural_pbr_material_synthesis_glb", bench_procedural_pbr_material_synthesis_glb),
    ("remesh_and_glb_skin_texture_roundtrip", bench_remesh_and_glb_skin_texture_roundtrip),
    (
        "rotated_boolean_decals_and_single_draw_call_atlas",
        bench_rotated_boolean_decals_and_single_draw_call_atlas,
    ),
    (
        "terrain_carve_vcolor_catenary_and_foliage_cards",
        bench_terrain_carve_vcolor_catenary_and_foliage_cards,
    ),
    (
        "moldpack_and_pbr_vcolor_render_preview",
        bench_moldpack_and_pbr_vcolor_render_preview,
    ),
    (
        "phase28_cardinal_roles_scene_moldpack_and_preview",
        bench_phase28_cardinal_roles_scene_moldpack_and_preview,
    ),
    (
        "phase29_tiled_terrain_modular_kit_ragdoll_ik",
        bench_phase29_tiled_terrain_modular_kit_ragdoll_ik,
    ),
    (
        "phase30_character_mirror_weld_hair_transfer_audit_turnaround",
        bench_phase30_character_mirror_weld_hair_transfer_audit_turnaround,
    ),
    (
        "phase31_parametric_character_sdf_garment_sheets_and_skinned_moldpack",
        bench_phase31_parametric_character_sdf_garment_sheets_and_skinned_moldpack,
    ),
    (
        "phase32_character_pbr_paint_hero_biped_and_non_invalidating_edits",
        bench_phase32_character_pbr_paint_hero_biped_and_non_invalidating_edits,
    ),
    (
        "phase33_quad_retopo_compose_2dc_hero_and_spring_chain",
        bench_phase33_quad_retopo_compose_2dc_hero_and_spring_chain,
    ),
    (
        "phase34_motion_library_and_cross_proportion_retarget",
        bench_phase34_motion_library_and_cross_proportion_retarget,
    ),
]


def run_single(
    name: str,
    fn: Callable[[BenchSession], tuple[str, dict[str, Any]]],
    *,
    binary: str,
    preview_dir: Path | None,
) -> tuple[BenchmarkResult, int]:
    """Run one benchmark workflow in an isolated ``mesh-cli mcp --reference`` session."""
    advertised_tools = 0
    with tempfile.TemporaryDirectory(prefix=f"bench-{name}-") as tmp:
        work_dir = Path(tmp)
        started = time.perf_counter()
        sess: BenchSession | None = None
        try:
            with McpClient(binary=binary, reference=True, timeout=60.0) as client:
                sess = BenchSession(
                    client,
                    work_dir=work_dir,
                    preview_dir=preview_dir,
                    binary=binary,
                )
                advertised_tools = len(sess.tools)
                metrics, details = fn(sess)
                elapsed_ms = (time.perf_counter() - started) * 1000.0
                return (
                    BenchmarkResult(
                        name=name,
                        passed=True,
                        latency_ms=elapsed_ms,
                        tool_calls=sess.tool_calls,
                        metrics=metrics,
                        details=details,
                    ),
                    advertised_tools,
                )
        except (McpError, MissingToolError, AssertionError, Exception) as exc:
            elapsed_ms = (time.perf_counter() - started) * 1000.0
            calls = sess.tool_calls if sess is not None else 0
            err_msg = " ".join(str(exc).split())
            if len(err_msg) > 140:
                err_msg = err_msg[:137] + "..."
            return (
                BenchmarkResult(
                    name=name,
                    passed=False,
                    latency_ms=elapsed_ms,
                    tool_calls=calls,
                    metrics=f"ERROR: {err_msg}",
                    error=str(exc),
                ),
                advertised_tools,
            )


def render_markdown_scorecard(
    results: list[BenchmarkResult],
    *,
    binary: str,
    advertised_tools: int,
) -> str:
    passed = sum(1 for r in results if r.passed)
    total = len(results)
    total_calls = sum(r.tool_calls for r in results)
    total_ms = sum(r.latency_ms for r in results)
    pass_rate = (100.0 * passed / total) if total else 0.0

    lines = [
        "# Agent Modeling Benchmark Scorecard",
        "",
        f"- **Binary**: `{binary}` (`mesh-cli mcp --reference`, {advertised_tools} MCP tools advertised)",
        f"- **Pass Rate**: **{passed}/{total} ({pass_rate:.1f}%)**",
        f"- **Total Tool Calls**: **{total_calls}**",
        f"- **Total Time**: **{total_ms:.1f} ms** ({total_ms / 1000.0:.2f} s)",
        "",
        "| # | Workflow | Status | Latency (ms) | Tool Calls | Validity / Metrics |",
        "|---:|---|---|---:|---:|---|",
    ]
    for idx, res in enumerate(results, start=1):
        status = "PASS" if res.passed else "FAIL"
        safe_metrics = res.metrics.replace("|", "\\|")
        lines.append(
            f"| {idx} | `{res.name}` | **{status}** | {res.latency_ms:.1f} | {res.tool_calls} | {safe_metrics} |"
        )
    lines.append("")
    return "\n".join(lines)


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Run the 34-part end-to-end agent modeling benchmark suite over mesh-cli mcp --reference."
    )
    parser.add_argument(
        "--binary",
        default=None,
        help="Path to mesh-cli binary (defaults to geometry_kernel.find_binary()).",
    )
    parser.add_argument(
        "--save-previews",
        dest="save_previews",
        default=None,
        help="Optional directory to write PNG contact sheets and comparison grids.",
    )
    parser.add_argument(
        "--json",
        dest="as_json",
        action="store_true",
        help="Emit machine-readable JSON output instead of a Markdown table.",
    )
    parser.add_argument(
        "--only",
        action="append",
        default=[],
        help="Run only the specified workflow name(s); repeatable or comma-separated.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    binary = find_binary(args.binary)
    preview_dir = Path(args.save_previews) if args.save_previews else None

    selected_names: set[str] = set()
    for entry in args.only:
        for token in entry.split(","):
            cleaned = token.strip()
            if cleaned:
                selected_names.add(cleaned)

    known_names = {name for name, _ in BENCHMARKS}
    unknown = sorted(selected_names - known_names)
    if unknown:
        print(
            f"Unknown benchmark name(s): {', '.join(unknown)}. Valid names: {', '.join(n for n, _ in BENCHMARKS)}",
            file=sys.stderr,
        )
        return 2

    suite = [
        (name, fn)
        for name, fn in BENCHMARKS
        if not selected_names or name in selected_names
    ]

    results: list[BenchmarkResult] = []
    advertised_tools = 0
    for name, fn in suite:
        res, tool_count = run_single(name, fn, binary=binary, preview_dir=preview_dir)
        advertised_tools = max(advertised_tools, tool_count)
        results.append(res)

    passed = sum(1 for r in results if r.passed)
    total = len(results)
    total_calls = sum(r.tool_calls for r in results)
    total_ms = sum(r.latency_ms for r in results)

    if args.as_json:
        payload = {
            "summary": {
                "binary": binary,
                "advertised_tools": advertised_tools,
                "passed": passed,
                "total": total,
                "pass_rate": round((100.0 * passed / total) if total else 0.0, 2),
                "total_tool_calls": total_calls,
                "total_latency_ms": round(total_ms, 2),
            },
            "results": [
                {
                    "name": r.name,
                    "passed": r.passed,
                    "latency_ms": round(r.latency_ms, 2),
                    "tool_calls": r.tool_calls,
                    "metrics": r.metrics,
                    "details": r.details,
                    "error": r.error,
                }
                for r in results
            ],
        }
        print(json.dumps(payload, indent=2))
    else:
        print(
            render_markdown_scorecard(
                results,
                binary=binary,
                advertised_tools=advertised_tools,
            )
        )

    return 0 if passed == total else 1


if __name__ == "__main__":
    raise SystemExit(main())
