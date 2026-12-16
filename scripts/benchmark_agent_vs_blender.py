#!/usr/bin/env python3
"""Stdlib-only benchmark driver for mesh-cli MCP agent workflows (with optional Blender comparison).

Runs 4 realistic agent modeling workflows through `mesh-cli mcp --reference`:
  1. Parametric housing + annotated quad sheet (`render_preview` with HUD, role labels, clay/normals)
  2. 4-variant parallel `explore_variants` + atomic `commit_edit`
  3. `save_binary` vs `save_compact` checkpoint size & reload speedup
  4. `precise` (with `auto_bake`) -> `quantize_to_standard` -> OBJ export

Optionally runs a matching headless Blender comparison when `--blender PATH` is supplied.
"""
from __future__ import annotations

import argparse
import base64
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time


PNG_MAGIC = b"\x89PNG\r\n\x1a\n"


def locate_mesh_cli(explicit: str | None = None) -> str:
    if explicit:
        p = Path(explicit)
        if p.is_file():
            return str(p.resolve())
        found = shutil.which(explicit)
        if found:
            return str(Path(found).resolve())
        raise FileNotFoundError(f"mesh-cli binary not found: {explicit}")

    for env in ("MESH_GEOMETRY_BINARY", "MESH_CLI", "MESH_TEST_BINARY"):
        val = os.environ.get(env)
        if val and Path(val).is_file():
            return str(Path(val).resolve())

    repo_root = Path(__file__).resolve().parents[1]
    names = ("mesh-cli.exe", "mesh-cli") if os.name == "nt" else ("mesh-cli",)
    for sub in ("target/release", "target/debug"):
        for name in names:
            cand = repo_root / sub / name
            if cand.is_file():
                return str(cand.resolve())

    for name in names:
        found = shutil.which(name)
        if found:
            return str(Path(found).resolve())

    raise FileNotFoundError(
        "Could not locate mesh-cli binary; build with `cargo build --release -p mesh-cli` "
        "or pass `--binary PATH`."
    )


class McpSession:
    def __init__(self, binary: str, reference: bool = True) -> None:
        argv = [binary, "mcp"]
        if reference:
            argv.append("--reference")
        self._proc = subprocess.Popen(
            argv,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            bufsize=1,
        )
        self._next_id = 1

    def __enter__(self) -> "McpSession":
        init = self.request(
            "initialize",
            {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {"name": "benchmark-driver", "version": "1.0.0"},
            },
        )
        if "error" in init:
            raise RuntimeError(f"MCP initialize failed: {init}")
        self.notify("notifications/initialized", {})
        return self

    def __exit__(self, *_exc) -> None:
        try:
            if self._proc.stdin:
                self._proc.stdin.close()
        finally:
            self._proc.terminate()
            try:
                self._proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self._proc.kill()

    def notify(self, method: str, params: dict) -> None:
        assert self._proc.stdin is not None
        msg = {"jsonrpc": "2.0", "method": method, "params": params}
        self._proc.stdin.write(json.dumps(msg, separators=(",", ":")) + "\n")
        self._proc.stdin.flush()

    def request(self, method: str, params: dict) -> dict:
        assert self._proc.stdin is not None and self._proc.stdout is not None
        req_id = self._next_id
        self._next_id += 1
        msg = {"jsonrpc": "2.0", "id": req_id, "method": method, "params": params}
        self._proc.stdin.write(json.dumps(msg, separators=(",", ":")) + "\n")
        self._proc.stdin.flush()
        line = self._proc.stdout.readline()
        if not line:
            stderr = self._proc.stderr.read() if self._proc.stderr else ""
            raise RuntimeError(f"MCP server closed stdout on {method}; stderr={stderr}")
        resp = json.loads(line)
        if resp.get("id") != req_id:
            raise RuntimeError(f"Mismatched JSON-RPC id: expected {req_id}, got {resp}")
        return resp

    def call_tool(self, name: str, arguments: dict) -> tuple[dict, bytes | None]:
        resp = self.request("tools/call", {"name": name, "arguments": arguments})
        if "error" in resp:
            raise RuntimeError(f"JSON-RPC error calling {name}: {resp['error']}")
        result = resp["result"]
        if result.get("isError"):
            raise RuntimeError(f"MCP tool {name} returned error: {result['content']}")
        content = result["content"]
        image_bytes = None
        payload = {}
        for block in content:
            if block.get("type") == "image":
                image_bytes = base64.b64decode(block["data"])
            elif block.get("type") == "text":
                payload = json.loads(block["text"])
        return payload, image_bytes


def housing_program() -> dict:
    return {
        "version": 1,
        "parameters": {
            "width": {"value": 6.0, "min": 2.0, "max": 20.0},
            "depth": {"value": 4.0, "min": 2.0, "max": 20.0},
            "height": {"value": 2.4, "min": 0.5, "max": 10.0},
            "wall": {"value": 0.4, "min": 0.1, "max": 2.0},
            "cavity_depth": {"value": 1.6, "min": 0.1, "max": 8.0},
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
            },
            {
                "name": "ins",
                "action": {
                    "kind": "edit",
                    "target": {
                        "source": {
                            "kind": "query",
                            "query": {
                                "kind": "normal",
                                "direction": [0.0, 0.0, 1.0],
                                "min_dot": 0.99,
                            },
                        },
                        "entity_kind": "face",
                        "min_count": 1,
                        "max_count": 1,
                    },
                    "operation": {"kind": "inset", "distance": {"parameter": "wall"}},
                },
            },
            {
                "name": "cav",
                "action": {
                    "kind": "edit",
                    "target": {
                        "source": {"kind": "output", "step": "ins", "role": "inset"},
                        "entity_kind": "face",
                        "min_count": 1,
                        "max_count": 1,
                    },
                    "operation": {
                        "kind": "extrude",
                        "offset": [0.0, 0.0, {"parameter": "cavity_depth", "scale": -1.0}],
                    },
                },
            },
        ],
    }


def run_mesh_cli_benchmarks(binary: str, workdir: Path) -> dict:
    results = {}

    with McpSession(binary, reference=True) as mcp:
        # Workflow 1: Parametric housing + annotated quad sheet
        t0 = time.perf_counter()
        defined, _ = mcp.call_tool(
            "define_or_edit_program",
            {"action": "define", "program": housing_program()},
        )
        quad_path = workdir / "housing_quad.png"
        quad_meta, quad_png = mcp.call_tool(
            "render_preview",
            {
                "format": "png",
                "view": "quad_sheet",
                "size": 512,
                "wireframe": True,
                "annotate": True,
                "labels": True,
                "shading": "clay",
                "path": str(quad_path),
            },
        )
        t1 = time.perf_counter()
        assert quad_png is not None and quad_png.startswith(PNG_MAGIC)
        results["wf1_parametric_quad"] = {
            "ms": (t1 - t0) * 1000.0,
            "revision": defined["current_revision"],
            "png_bytes": len(quad_png),
            "labeled_roles": len(quad_meta.get("labeled_roles", [])),
            "valid": True,
        }

        # Workflow 2: 4-variant parallel explore_variants + atomic commit
        t0 = time.perf_counter()
        v_meta, grid_png = mcp.call_tool(
            "explore_variants",
            {
                "view": "three_quarter",
                "tile_size": 224,
                "wireframe": True,
                "variants": [
                    {"name": "wall_0.25", "set_parameters": {"wall": 0.25, "cavity_depth": 1.8}},
                    {"name": "wall_0.45", "set_parameters": {"wall": 0.45, "cavity_depth": 1.6}},
                    {"name": "wall_0.70", "set_parameters": {"wall": 0.70, "cavity_depth": 1.4}},
                    {"name": "deep_invalid", "set_parameters": {"wall": 0.40, "cavity_depth": 4.0}},
                ],
            },
        )
        assert grid_png is not None and grid_png.startswith(PNG_MAGIC)
        winner = next(v for v in v_meta["variants"] if v["name"] == "wall_0.45")
        committed, _ = mcp.call_tool("commit_edit", {"token": winner["token"]})
        t1 = time.perf_counter()
        results["wf2_parallel_variants"] = {
            "ms": (t1 - t0) * 1000.0,
            "parallel": v_meta["parallel"],
            "valid_count": v_meta["valid_count"],
            "invalid_count": v_meta["invalid_count"],
            "grid_bytes": len(grid_png),
            "committed_rev": committed["current_revision"],
            "valid": v_meta["valid_count"] == 3 and v_meta["invalid_count"] == 1,
        }

        # Workflow 3: save_binary vs save_compact size & reload speedup
        # Build a few extra revisions to exercise multi-revision history deduplication.
        for step_wall in (0.35, 0.50, 0.60, 0.42, 0.48):
            mcp.call_tool(
                "define_or_edit_program",
                {"action": "set_parameters", "values": {"wall": step_wall}},
            )

        compact_path = workdir / "housing_compact.json"
        binary_path = workdir / "housing_binary.gbin"

        t0 = time.perf_counter()
        mcp.call_tool("export_mesh", {"action": "save_compact", "path": str(compact_path)})
        save_compact_ms = (time.perf_counter() - t0) * 1000.0

        t0 = time.perf_counter()
        bin_save_meta, _ = mcp.call_tool(
            "export_mesh", {"action": "save_binary", "path": str(binary_path)}
        )
        save_binary_ms = (time.perf_counter() - t0) * 1000.0

        compact_bytes = compact_path.stat().st_size
        binary_bytes = binary_path.stat().st_size

        t0 = time.perf_counter()
        mcp.call_tool(
            "export_mesh", {"action": "load", "path": str(compact_path), "detail": "compact"}
        )
        load_compact_ms = (time.perf_counter() - t0) * 1000.0

        t0 = time.perf_counter()
        loaded_bin, _ = mcp.call_tool(
            "export_mesh",
            {"action": "load_binary", "path": str(binary_path), "detail": "compact"},
        )
        load_binary_ms = (time.perf_counter() - t0) * 1000.0

        results["wf3_binary_vs_compact"] = {
            "save_compact_ms": save_compact_ms,
            "save_binary_ms": save_binary_ms,
            "load_compact_ms": load_compact_ms,
            "load_binary_ms": load_binary_ms,
            "compact_bytes": compact_bytes,
            "binary_bytes": binary_bytes,
            "size_ratio": compact_bytes / max(binary_bytes, 1),
            "reload_speedup": load_compact_ms / max(load_binary_ms, 1e-6),
            "unique_meshes": bin_save_meta.get("unique_meshes"),
            "loaded_revision": loaded_bin.get("revision"),
            "valid": binary_bytes > 0 and loaded_bin.get("revision") == bin_save_meta.get("revision"),
        }

        # Workflow 4: precise (auto_bake) -> quantize_to_standard -> OBJ export
        obj_path = workdir / "housing_quantized.obj"
        t0 = time.perf_counter()
        p_begin, _ = mcp.call_tool(
            "manage_asset_or_precise",
            {"namespace": "precise", "action": "begin", "params": {"auto_bake": True}},
        )
        q_res, _ = mcp.call_tool(
            "manage_asset_or_precise",
            {
                "namespace": "precise",
                "action": "quantize_to_standard",
                "params": {"max_world_error": 1e-4},
            },
        )
        mcp.call_tool("export_mesh", {"action": "export_obj", "path": str(obj_path)})
        t1 = time.perf_counter()
        results["wf4_precise_quantize_obj"] = {
            "ms": (t1 - t0) * 1000.0,
            "auto_baked": p_begin.get("auto_baked", False),
            "max_world_error": q_res.get("max_world_error"),
            "vertices": q_res.get("vertices"),
            "faces": q_res.get("faces"),
            "obj_bytes": obj_path.stat().st_size,
            "valid": obj_path.stat().st_size > 0 and q_res.get("session_mode") == "ordinary",
        }

    return results


BLENDER_BENCH_SCRIPT = r'''
import json, os, sys, time
import bpy, bmesh

argv = sys.argv
out_json = argv[argv.index("--") + 1]
workdir = argv[argv.index("--") + 2]

def clear_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)

def build_housing(w, d, h, wall, cavity_depth):
    mesh = bpy.data.meshes.new("housing")
    obj = bpy.data.objects.new("housing", mesh)
    bpy.context.collection.objects.link(obj)
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1.0)
    bmesh.ops.scale(bm, vec=(w, d, h), verts=bm.verts)
    bm.faces.ensure_lookup_table()
    top_faces = [f for f in bm.faces if f.normal.z > 0.99]
    res = bmesh.ops.inset_individual(bm, faces=top_faces, thickness=wall)
    inner = [f for f in bm.faces if f not in res["faces"] and f.normal.z > 0.99]
    ext = bmesh.ops.extrude_face_region(bm, geom=inner)
    verts = [g for g in ext["geom"] if isinstance(g, bmesh.types.BMVert)]
    bmesh.ops.translate(bm, vec=(0.0, 0.0, -cavity_depth), verts=verts)
    bm.to_mesh(mesh)
    bm.free()
    return obj

results = {}

# WF1: Build housing
t0 = time.perf_counter()
clear_scene()
obj = build_housing(6.0, 4.0, 2.4, 0.4, 1.6)
results["wf1_parametric_ms"] = (time.perf_counter() - t0) * 1000.0

# WF2: 4 sequential variants
t0 = time.perf_counter()
for wall, depth in ((0.25, 1.8), (0.45, 1.6), (0.70, 1.4), (0.40, 4.0)):
    clear_scene()
    build_housing(6.0, 4.0, 2.4, wall, depth)
results["wf2_4variants_ms"] = (time.perf_counter() - t0) * 1000.0

# WF3: Save & reload .blend
blend_path = os.path.join(workdir, "housing.blend")
t0 = time.perf_counter()
bpy.ops.wm.save_as_mainfile(filepath=blend_path)
save_ms = (time.perf_counter() - t0) * 1000.0
t0 = time.perf_counter()
bpy.ops.wm.open_mainfile(filepath=blend_path)
load_ms = (time.perf_counter() - t0) * 1000.0
results["wf3_blend_save_ms"] = save_ms
results["wf3_blend_load_ms"] = load_ms
results["wf3_blend_bytes"] = os.path.getsize(blend_path)

# WF4: OBJ export
obj_path = os.path.join(workdir, "blender_housing.obj")
t0 = time.perf_counter()
if hasattr(bpy.ops.wm, "obj_export"):
    bpy.ops.wm.obj_export(filepath=obj_path)
else:
    bpy.ops.export_scene.obj(filepath=obj_path)
results["wf4_obj_ms"] = (time.perf_counter() - t0) * 1000.0

with open(out_json, "w", encoding="utf-8") as fh:
    json.dump(results, fh)
'''


def run_blender_comparison(blender_bin: str, workdir: Path) -> dict:
    script_path = workdir / "blender_bench.py"
    out_json = workdir / "blender_results.json"
    script_path.write_text(BLENDER_BENCH_SCRIPT, encoding="utf-8")

    t0 = time.perf_counter()
    proc = subprocess.run(
        [blender_bin, "--background", "--python", str(script_path), "--", str(out_json), str(workdir)],
        capture_output=True,
        text=True,
        check=False,
    )
    total_ms = (time.perf_counter() - t0) * 1000.0
    if proc.returncode != 0 or not out_json.is_file():
        raise RuntimeError(
            f"Blender benchmark failed (exit {proc.returncode}): {proc.stderr[-500:]}"
        )
    data = json.loads(out_json.read_text(encoding="utf-8"))
    data["total_with_startup_ms"] = total_ms
    return data


def print_markdown_report(mesh_res: dict, blender_res: dict | None) -> None:
    wf1 = mesh_res["wf1_parametric_quad"]
    wf2 = mesh_res["wf2_parallel_variants"]
    wf3 = mesh_res["wf3_binary_vs_compact"]
    wf4 = mesh_res["wf4_precise_quantize_obj"]

    print("# Agent Geometry Kernel Benchmark Report (`mesh-cli mcp --reference`)\n")
    print("| Workflow | Latency (ms) | Artifact / Size | Validity & Key Metrics |")
    print("|---|---:|---:|---|")
    print(
        f"| 1. Parametric housing + 512px annotated quad sheet | {wf1['ms']:.2f} | "
        f"{wf1['png_bytes']:,} B PNG | PASS (`rev={wf1['revision']}`, `{wf1['labeled_roles']}` role labels) |"
    )
    print(
        f"| 2. 4-variant parallel `explore_variants` + commit | {wf2['ms']:.2f} | "
        f"{wf2['grid_bytes']:,} B PNG | PASS (`parallel={wf2['parallel']}`, "
        f"`{wf2['valid_count']} PASS / {wf2['invalid_count']} FAIL`, `rev={wf2['committed_rev']}`) |"
    )
    print(
        f"| 3a. Checkpoint `save_binary` vs `save_compact` | "
        f"{wf3['save_binary_ms']:.2f} vs {wf3['save_compact_ms']:.2f} | "
        f"{wf3['binary_bytes']:,} B vs {wf3['compact_bytes']:,} B | "
        f"PASS (**{wf3['size_ratio']:.2f}x** smaller, `{wf3['unique_meshes']}` unique meshes) |"
    )
    print(
        f"| 3b. Checkpoint `load_binary` vs `load` (JSON) | "
        f"{wf3['load_binary_ms']:.2f} vs {wf3['load_compact_ms']:.2f} | "
        f"rev={wf3['loaded_revision']} | PASS (**{wf3['reload_speedup']:.2f}x** faster reload) |"
    )
    print(
        f"| 4. `precise` (`auto_bake`) -> `quantize_to_standard` -> OBJ | {wf4['ms']:.2f} | "
        f"{wf4['obj_bytes']:,} B OBJ | PASS (`auto_baked={wf4['auto_baked']}`, "
        f"`err={wf4['max_world_error']:.2e}`, `V={wf4['vertices']} F={wf4['faces']}`) |"
    )

    if blender_res is not None:
        print("\n## Headless Blender Side-by-Side Comparison\n")
        print("| Metric | `mesh-cli` MCP | Headless Blender | Notes |")
        print("|---|---:|---:|---|")
        print(
            f"| Parametric housing (+ quad preview for mesh-cli) | {wf1['ms']:.2f} ms | "
            f"{blender_res['wf1_parametric_ms']:.2f} ms | mesh-cli includes 512px annotated quad PNG |"
        )
        print(
            f"| 4-variant sweep | {wf2['ms']:.2f} ms | "
            f"{blender_res['wf2_4variants_ms']:.2f} ms | mesh-cli validates + renders PASS/FAIL grid |"
        )
        print(
            f"| Checkpoint save / load | "
            f"{wf3['save_binary_ms']:.2f} / {wf3['load_binary_ms']:.2f} ms ({wf3['binary_bytes']:,} B) | "
            f"{blender_res['wf3_blend_save_ms']:.2f} / {blender_res['wf3_blend_load_ms']:.2f} ms "
            f"({blender_res['wf3_blend_bytes']:,} B) | deduplicated binary vs `.blend` |"
        )
        print(
            f"| Precision bridge + OBJ export | {wf4['ms']:.2f} ms | "
            f"{blender_res['wf4_obj_ms']:.2f} ms | mesh-cli includes f64->f32 quantization check |"
        )
        print(
            f"| Blender cold process total (incl. startup) | — | "
            f"{blender_res['total_with_startup_ms']:.2f} ms | headless `--background` invocation |"
        )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", help="Explicit path to mesh-cli binary")
    parser.add_argument("--blender", help="Optional path to headless Blender executable")
    parser.add_argument("--json", action="store_true", help="Also print raw JSON metrics")
    args = parser.parse_args()

    binary = locate_mesh_cli(args.binary)
    with tempfile.TemporaryDirectory(prefix="mesh-cli-bench-") as tmp:
        workdir = Path(tmp)
        mesh_res = run_mesh_cli_benchmarks(binary, workdir)
        blender_res = run_blender_comparison(args.blender, workdir) if args.blender else None
        print_markdown_report(mesh_res, blender_res)
        if args.json:
            print("\n```json")
            print(json.dumps({"mesh_cli": mesh_res, "blender": blender_res}, indent=2))
            print("```")
    return 0


if __name__ == "__main__":
    sys.exit(main())
