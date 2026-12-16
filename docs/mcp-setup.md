# Mold MCP Daily-Driver Setup Guide

Connect **Mold** (`mold` / `mesh-cli`), the native Rust exact 3D modeling kernel, to **Antigravity**, **Claude Desktop**, **Cursor**, **VS Code / Cline**, or Python in under 5 minutes.

## 5-Minute Quickstart

### 1. Build (or locate) the release binary

```bash
cargo build --release -p mesh-cli
```

This produces `target/release/mold.exe` (and compatibility alias `target/release/mesh-cli.exe`) on Windows, or `target/release/mold` (`target/release/mesh-cli`) on macOS/Linux.

### 2. Run the one-command verifier & config generator

```bash
python scripts/install_mcp.py
```

Useful flags:
- `--build` — build `target/release/mold` automatically before running the self-test.
- `--with-python` — install the editable Python SDK (`pip install -e sdk/python`).
- `--live-port 8765` — start the embedded zero-disk-I/O HTTP/1.1 + SSE live WebGL viewport at `http://127.0.0.1:8765/` (preserves camera orbit, zoom, pan, shading, and wireframe across every edit; use `0` for an OS-assigned ephemeral port).
- `--live-preview artifacts/local/live.html` — include file-based live browser viewport auto-refresh in the generated MCP config snippet.

The script runs a live stdio JSON-RPC 2.0 handshake (`initialize` → `tools/list` → `resources/list` → clean shutdown), confirms all **30 tools** and **5 resources** are online, and prints ready-to-paste JSON with your exact absolute binary path.

### 3. Run manually (optional)

- **CPU reference mode** (zero GPU driver requirements, recommended default for daily driving):
  ```bash
  ./target/release/mold mcp --reference
  ```
- **With live camera-preserving HTTP + SSE 3D browser viewport (recommended)**:
  ```bash
  ./target/release/mold mcp --reference --live-port 8765
  ```
  Open `http://127.0.0.1:8765/` in any browser. Every published edit streams over Server-Sent Events (`/events`) and hot-swaps the WebGL buffers in-memory with zero disk I/O while preserving your orbit camera, pan target, zoom, shading mode, and wireframe toggle. The active URL is logged to `stderr` and exposed as `live_url` in `initialize` (`serverInfo`) and `geometry://session/status`. Pass `--live-port 0` to bind an OS-assigned ephemeral port.
- **With file-based auto-refreshing 3D browser viewport**:
  ```bash
  ./target/release/mold mcp --reference --live-preview artifacts/local/live.html
  ```
  Open `artifacts/local/live.html` in any browser. Every published edit atomically updates the interactive WebGL viewer (complete with a floating **Auto-refresh: ON / PAUSED** toggle that pauses while orbiting).
- **GPU execution mode**: omit `--reference` to use the default `wgpu` GPU executor.

---

## Client Configuration Snippets

Replace `<ABSOLUTE_PATH_TO_REPO>` with your local checkout path (or run `python scripts/install_mcp.py` to print pre-filled snippets for your machine).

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
        "--live-preview",
        "<ABSOLUTE_PATH_TO_REPO>/artifacts/local/live.html"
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
          "--live-preview",
          "<ABSOLUTE_PATH_TO_REPO>/artifacts/local/live.html"
        ]
      }
    }
  }
  ```
- **Cline (`cline_mcp_settings.json`)**: uses the `"mcpServers"` schema identical to Antigravity / Cursor above.

> **Windows note**: Use either forward slashes (`C:/path/to/target/release/mold.exe`) or escaped backslashes (`C:\\path\\to\\target\\release\\mold.exe`) in JSON config files.

---

## MCP Tool Cheat Sheet (30 Tools)

### 1. Flat Modeling Verbs (13)

Zero-friction, LLM-native CAD and polygon modeling verbs. All support `prepare_only: true`, `output_prefix`, `expected_revision`, and atomic rollback.

| Tool | Purpose |
| --- | --- |
| `select_geometry` | Select faces by `normal` + `min_dot` into a named selection (`$name`). |
| `extrude_faces` | Extrude a named selection or face IDs by 3D `offset` or signed normal `distance`. |
| `inset_faces` | Inset planar face(s) by `distance`, with optional chained boss (`+depth`) or pocket (`-depth`). |
| `bevel_edges` | Chamfer (`segments=1`) or round-bevel (`segments=2..=16`) a selection or `'all'` sharp edges. |
| `boolean_op` | Exact solid `union`, `difference`, or `intersection` with a single `tool` or batched `tools` (1..=32). |
| `sketch_extrude` | Extrude a 2D `outer` profile (`rectangle`, `circle`, `rounded_rectangle`, `polygon`, `slot`, `regular_polygon`) + optional `holes` into a solid. |
| `transform_or_pattern` | `translate`, `rotate`, `scale`, `mirror`, `linear_array`, or `radial_array` on the mesh or a `target`. |
| `subdivide_or_smooth` | Run `1..=3` chained Catmull-Clark subdivision passes in one atomic transaction. |
| `revolve_profile` | Revolve an ordered 2D `[radius, z]` contour around `+Z` (`angle_deg`, `segments`, `axis_origin`). |
| `loft_sections` | Loft across `2..=32` positioned 2D cross-sections with automatic vertex-count resampling. |
| `sweep_profile` | Sweep a 2D `profile` along an open or `closed` 3D polyline `path` with twist-free frames. |
| `shell_solid` | Hollow out a solid or thicken an open sheet to wall `thickness`, optionally removing `open_faces`. |
| `plane_cut` | Slice the active solid with a plane `(origin, normal)`, keeping `'negative'` or `'positive'` with optional capping. |

### 2. Inspection, Measurement, Quality & Visual Preview (4)

| Tool | Purpose |
| --- | --- |
| `inspect_scene` | Inspect scene `status`, `full`, `region`, `face`, `section`, `program`, `path`, `history`, `preview`, or `resolve_target`. |
| `measure_geometry` | Run read-only lossless `spec` measurements, `ray_cast`, `nearest` surface point, or exact `intersections`. |
| `check_quality` | Run `preflight`, `mesh_quality`, `uv_quality`, `lod_feasibility`, `attribute_preservation`, or `verify_export`. |
| `render_preview` | Render a native `image/png` (`three_quarter`, ortho views, `quad_sheet`; `aa`, `ao`, `perspective`, `section_plane`, `labels`, `clay`/`normals`/`material`) or standalone interactive `html`. |

### 3. Transactions, History & Parallel Variants (5)

| Tool | Purpose |
| --- | --- |
| `prepare_edit` | Validate and stage document commands into a private preview `token` without mutating published state. |
| `commit_edit` | Atomically publish a verified preview `token` (auto-routed across ordinary, asset, and precise sessions). |
| `discard_edit` | Discard a staged preview `token` without touching published state. |
| `undo_redo` | Step `undo` or `redo` across published revisions. |
| `explore_variants` | Evaluate `2..=8` variants in parallel (via flat `steps`, `set_parameters`, or `commands`), returning a PASS/FAIL comparison grid PNG and committable tokens. |

### 4. Primitives, Programs, Session Modes & Export (5)

| Tool | Purpose |
| --- | --- |
| `build_primitive` | Create a starting primitive (`box`, `cylinder`, `sphere`, `cone`, `frustum`, `torus`, `capsule`, `plane`, `profile`). |
| `apply_operations` | Atomically apply a batch of low-level `DocumentCommand`s with optional `goals` assertions. |
| `define_or_edit_program` | `define`, `replace`, `set_parameters`, `bake`, or `inspect` a parametric modeling program. |
| `manage_asset_or_precise` | Enter and operate multi-part `asset` (`local_parts_v1`) or `f64` `precise` (`precise_polygon_mesh_v1`, including `quantize_to_standard`) sessions. |
| `export_mesh` | Export `export_obj`/`export_glb`, import `import_obj`, or save/load native JSON and binary (`save_binary`/`load_binary`) checkpoints. |

### 5. Discovery & Raw Escape Hatch (3)

| Tool | Purpose |
| --- | --- |
| `discover_operations` | Search canonical operations, task routes, and compact `core_v2` capabilities without mutating state. |
| `describe_tool_contract` | Fetch typed JSON schemas, semantic constraints, and runnable examples for any operation or command. |
| `kernel_raw` | Lossless escape hatch executing any typed JSONL kernel request object directly. |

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

## Python SDK Quickstart (`geometry_kernel.McpClient`)

Install once with `pip install -e sdk/python` (or `python scripts/install_mcp.py --with-python`), then drive the MCP server directly from Python with zero external dependencies:

```python
from geometry_kernel import McpClient

with McpClient(reference=True) as mcp:
    mcp.call_tool("build_primitive", {"kind": "box", "size": [4.0, 3.0, 1.0]})
    mcp.call_tool("select_geometry", {"name": "top", "normal": [0, 0, 1]})
    mcp.call_tool("inset_faces", {"target": "top", "distance": 0.4, "depth": -0.5, "output_prefix": "pocket"})
    mcp.call_tool("bevel_edges", {"target": "all", "width": 0.08, "segments": 2})
    mcp.save_preview("artifacts/local/part_quad.png", view="quad_sheet", size=512, labels=True)
    mcp.call_tool("export_mesh", {"action": "export_glb", "path": "artifacts/local/part.glb"})
```
