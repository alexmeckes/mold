# Mold MCP Daily-Driver Setup Guide

Connect **Mold** (`mold` / `mesh-cli`), the pure-Rust exact 3D modeling kernel, to **Antigravity**, **Claude Desktop**, **Cursor**, **VS Code / Cline**, or Python in under 5 minutes.

## 5-Minute Quickstart

### 1. Build (or locate) the release binary

```bash
cargo build --locked --release -p mesh-cli
```

This produces `target/release/mold` (and compatibility alias `target/release/mesh-cli`) on macOS/Linux, or `target/release/mold.exe` (`target/release/mesh-cli.exe`) on Windows.

### 2. Run the one-command verifier & config generator

```bash
python3 scripts/install_mcp.py
```

Useful flags:
- `--build` — build `target/release/mold` automatically before running the self-test.
- `--with-python` — install the editable Python SDK (`pip install -e sdk/python`).
- `--live-port 8765` — start the embedded zero-disk-I/O HTTP/1.1 + SSE live WebGL 2 viewport (**Mold • Studio 3.0**) at `http://127.0.0.1:8765/` (preserves camera orbit, zoom, pan, shading, and wireframe across every edit; use `0` for an OS-assigned ephemeral port).
- `--live-preview artifacts/local/live.html` — write an auto-refreshing standalone HTML viewport after each edit.

The script runs a live stdio JSON-RPC 2.0 handshake (`initialize` → `tools/list` → `resources/list` → clean shutdown), confirms the MCP tool catalog and **5 live resources** are online, and prints ready-to-paste JSON with your exact absolute binary path.

### 3. Run manually (optional)

- **CPU reference mode** (zero GPU driver requirements, recommended default for daily driving):
  ```bash
  ./target/release/mold mcp --reference
  ```
- **With live camera-preserving HTTP + SSE 3D browser viewport (recommended)**:
  ```bash
  ./target/release/mold mcp --reference --live-port 8765
  ```
  Open `http://127.0.0.1:8765/` in any WebGL 2 browser. Every published edit streams over Server-Sent Events (`/events`) and hot-swaps GPU buffers in-memory while preserving camera orbit, pan, zoom, shading mode, and overlays. **Mold • Studio 3.0** supports PBR channel solos (`Lit PBR`, `Albedo`, `Roughness`, `Metallic`, `Normal`, `AO`, `Vertex Color`, `UV Checker`), GPU skinning & skeleton/clip playback, live morph target sliders, LOD switcher, `UCX_` collider wireframes, GPU section-plane cutaways, clickable `$role` face tags, and a 64-revision timeline scrubber.
- **Standalone pack/asset inspection**:
  ```bash
  ./target/release/mold preview artifacts/local/biome.moldpack
  ./target/release/mold preview artifacts/local/asset.glb
  ```
- **GPU execution mode**: omit `--reference` to execute supported WGSL vertex materialization recipes on `wgpu` (requires a compatible hardware adapter; never falls back silently).

---

## Client Configuration Snippets

Replace `<ABSOLUTE_PATH_TO_REPO>` with your local checkout path (or run `python3 scripts/install_mcp.py` to print pre-filled snippets for your machine).

### Antigravity (`mcp_config.json`)

```json
{
  "mcpServers": {
    "mold": {
      "command": "<ABSOLUTE_PATH_TO_REPO>/target/release/mold",
      "args": [
        "mcp",
        "--reference",
        "--live-port",
        "8765"
      ]
    }
  }
}
```

### Claude Desktop (`claude_desktop_config.json`)

- **Windows**: `%APPDATA%\Claude\claude_desktop_config.json`
- **macOS**: `~/Library/Application Support/Claude/claude_desktop_config.json`

```json
{
  "mcpServers": {
    "mold": {
      "command": "<ABSOLUTE_PATH_TO_REPO>/target/release/mold",
      "args": ["mcp", "--reference"]
    }
  }
}
```

### Cursor (`.cursor/mcp.json` or `~/.cursor/mcp.json`)

```json
{
  "mcpServers": {
    "mold": {
      "command": "<ABSOLUTE_PATH_TO_REPO>/target/release/mold",
      "args": [
        "mcp",
        "--reference",
        "--live-port",
        "8765"
      ]
    }
  }
}
```

### VS Code / Cline

- **VS Code MCP (`.vscode/mcp.json`)**:
  ```json
  {
    "servers": {
      "mold": {
        "type": "stdio",
        "command": "<ABSOLUTE_PATH_TO_REPO>/target/release/mold",
        "args": [
          "mcp",
          "--reference",
          "--live-port",
          "8765"
        ]
      }
    }
  }
  ```
- **Cline (`cline_mcp_settings.json`)**: uses the `"mcpServers"` schema identical to Antigravity / Cursor above.

> **Windows note**: Use either forward slashes (`C:/path/to/target/release/mold.exe`) or escaped backslashes (`C:\\path\\to\\target\\release\\mold.exe`) in JSON config files.

---

## MCP Tool Surface Overview

Mold exposes **focused, single-domain MCP tools** with strict per-tool JSON Schema validation and actionable error recovery hints (query `tools/list` at runtime for the live schema of your binary). All modeling verbs support atomic rollback on failure.

### 1. Core CAD & Polygon Modeling Verbs
- `build_primitive` — starting solids (`box`, `cylinder`, `sphere`, `cone`, `frustum`, `torus`, `capsule`, `plane`, `profile`) with auto-published `$top`/`$bottom`/`$front`/`$back`/`$left`/`$right`/`$side` cardinal roles.
- `select_geometry` — select faces/edges by normal, bounds, or predicate into named `$role` selections.
- `extrude_faces`, `inset_faces` (optional chained `depth` boss/pocket), `bevel_edges` (chamfer/fillet including holed solids), `boolean_op` (single-pass batched exact rational `union`/`difference`/`intersection`), `sketch_extrude` (2D profiles with holes), `revolve_profile`, `loft_sections`, `sweep_profile`, `shell_solid`, `plane_cut`, `transform_or_pattern` (incl. `mirror_weld`), `subdivide_or_smooth`, `deform_mesh`.

### 2. Game-Asset Finishing, PBR Synthesis, Import & Remeshing
- `set_auto_smooth`, `assign_material`, `unwrap_and_pack_uvs` (non-invalidating post-rig attribute edits).
- `synthesize_material` — multi-threaded procedural PBR texture synthesis (6 surface presets + directional `top_coat` + 3D-projected decals + multi-zone character PBR painting).
- `bake_pbr_maps` — high-to-low normal/AO baking and `COLOR_0` vertex color baking.
- `generate_lods` (localized exact QEM), `build_collision_hull` (`UCX_` hulls).
- `import_mesh` (lossless `OBJ / STL / 3MF / GLB` roundtrip), `repair_mesh` (welding, orientation, hole capping), `remesh_mesh` (feature-preserving Botsch-Kobbelt isotropic remeshing).

### 3. Sculpting, World-Building, Assemblies & Scenes
- `sculpt_stroke`, `sculpt_noise`, `reshape_arap`.
- `build_terrain` (heightfields, spline `carve_path`, seam-matched `tiled_heightfield`), `build_architecture` (`modular_kit`, `catenary_cable`, walls/stairs), `build_foliage` (trees, alpha-cutout `foliage_cards`), `build_scene` (terrain-grounded Bridson Poisson-disk scatter + deduplicated `.glb`/`MOLDPAK1`), `assemble_parts` (flush `gap=0.0` mating, exact clearance audits, 1-draw-call atlas `.glb` + `MOLDPAK1`).

### 4. Character Authoring, Rigging, Animation & Composition
Domain-focused character & rigging tools (split cleanly by responsibility rather than jammed into one mega-tool):
- **Character mesh & clothing/hair:** parametric SDF character bases (`build_character_base`), smooth-blended `sdf_sculpt`, `quad_retopo` (triangle-pair quad dissolution with skin re-transfer), `extract_garment_shell`, surface-snapped `add_hair`, and multi-part `compose_character` (2-draw-call unified skinned `.glb` + `flags=3` `MOLDPAK1`).
- **Rigging & skinning:** automatic `biped`/`hero_biped`/`spine_chain`/`hinge` skeletons, weight smoothing/mirroring, body-to-garment `transfer_weights`, `attach_rigid`, `add_socket`, and `fit_ragdoll` capsules.
- **Animation, IK, morphs & secondary motion:** procedural/authored clips, `blend_clips`, `extract_root_motion`, `solve_two_bone_ik`, `bake_spring_chain`, procedural & sparse morph targets, and skinned `.glb`/`MOLDPAK1` export.

### 5. Inspection, Quality, Visual Self-Critique (`render_preview`) & Transactions
- `inspect_scene`, `measure_geometry` (`spec`, `ray_cast`, `nearest`, exact `intersections`), `check_quality` (`preflight`, `mesh_quality`, `uv_quality`, `lod_feasibility`, `attribute_preservation`, `verify_export`, `character_audit`).
- `render_preview` — pure-Rust software PBR/SSAO/SSAA PNG renderer (`crates/mesh-render`) supporting:
  - Views: `three_quarter`, ortho views, `quad_sheet`, `character_turnaround`, `expression_sheet`, `pose_sheet`, posed/morphed snapshots (`clip_name`, `clip_time`, `morph_weights`), and `source="active"|"assembly"|"scene"`.
  - Shading & cutaways: `clay`, `normals`, `material` (embedded PBR/decals/alpha-cutout), `vcolor` (`COLOR_0`), `section_plane` cutaways, `$role` callout labels.
  - **Custom camera framing & debug overlays:** arbitrary `camera_eye`/`camera_target` or `focus_role` framing for zooming into local seams/joints/pockets, plus `show_bones`, `show_colliders`, and `show_sockets` overlays so agents can visually verify rigs, hitboxes, and sockets directly in PNG output.
- `prepare_edit`, `commit_edit`, `discard_edit`, `undo_redo` (incl. `reset`), `explore_variants` (parallel PASS/FAIL comparison grid PNG with commit-ready tokens), `define_or_edit_program`, `manage_asset_or_precise`, `export_mesh` (`.glb`, `.moldpack`, `.stl`, `.3mf`, `.obj`, `GEOMBIN1`), `discover_operations`, `describe_tool_contract`, `kernel_raw`.

---

## Live MCP Resources (5)

| URI | MIME Type | Contents |
| --- | --- | --- |
| `geometry://session/status` | `application/json` | Active mode (`ordinary`/`asset`/`precise`), `document_id`, `revision`, mesh counts, pending preview tokens, and `live_url` when `--live-port` is enabled. |
| `geometry://session/capabilities` | `application/json` | Compact Agent Kernel v2 (`core_v2`) operation catalog, domain packs, and discovery entry points. |
| `geometry://session/program` | `application/json` | Active parametric program summary, parameter values, and step list. |
| `geometry://session/history` | `application/json` | Revision history, undo/redo cursor, and availability flags. |
| `geometry://docs/workflow` | `text/markdown` | Built-in agent modeling workflow guide covering flat verbs, staging, rendering, and error recovery. |

---

## Python SDK Quickstart (`mold` / `geometry_kernel.McpClient`)

Install once with `pip install -e sdk/python` (or `python3 scripts/install_mcp.py --with-python`), then drive the MCP server directly from Python with zero external dependencies:

```python
from geometry_kernel import McpClient

with McpClient(reference=True) as mcp:
    mcp.call_tool("build_primitive", {"kind": "box", "size": [4.0, 3.0, 1.0]})
    mcp.call_tool("inset_faces", {"target": "$top", "distance": 0.4, "depth": -0.5, "output_prefix": "pocket"})
    mcp.call_tool("bevel_edges", {"target": "all", "width": 0.08, "segments": 2})
    mcp.save_preview("artifacts/local/part_quad.png", view="quad_sheet", size=512, labels=True)
    mcp.call_tool("export_mesh", {"action": "export_glb", "path": "artifacts/local/part.glb"})
```
