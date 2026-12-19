# The Mold Constitution

> **What we are building, who it serves, what we refuse to compromise, and how every decision is judged.**
>
> Read this before proposing architecture, adding a tool, relaxing a geometry guard, or starting a new phase. Pair with [AGENTS.md](AGENTS.md) (workspace rules) and [CONTRIBUTING.md](CONTRIBUTING.md) (verification procedure).

---

## Preamble — The Mission

**Mold** is an **AI-first, exact, zero-third-party-kernel 3D modeling engine in pure safe Rust**, built for two tightly coupled goals:

1. **Be the best 3D authoring backend for AI agents — decisively outperforming Blender** in speed, determinism, geometric validity, visual self-critique, and script brevity.
2. **Be the native procedural modeling and asset-packaging engine (`crates/mold`) for Rust game engines** — built alongside **Kiln** (engine) and **Primitive** (game) — delivering GPU-ready buffers and sub-millisecond zero-parse binary asset packs (`MOLDPAK1`) with zero external runtime dependencies.

Traditional DCCs (Blender, Maya, Houdini) were built around human mouse-and-viewport workflows. When AI agents drive them via Python scripts, they pay multi-second cold starts, fragile active-object/mode/context state, silent non-manifold corruption, boilerplate shader-node plumbing, and hundreds of lines of glue code.

**Mold reverses that inversion.** Every primitive, semantic selection, Boolean, remesh, PBR texture synthesizer, rig, morph target, animation clip, instanced scene, software preview, live viewport, and binary pack is engineered from day one for **deterministic, inspectable, atomic, millisecond-scale programmatic and agentic authoring**.

---

## Article I — Our Two First-Class Users

Every feature must directly serve at least one of these two users — ideally both through the exact same kernel primitives:

1. **AI Agents (`mold mcp`, JSONL CLI, Python SDK)**
   - Author mechanical CAD parts, hard-surface props, organic sculpted/remeshed characters, procedural PBR materials with decals and directional top-coats, rigged/morphed/animated actors, multi-part assemblies, and instanced biomes.
   - Receive structured diagnostics, actionable recovery hints, atomic rollback on failure, and instant self-contained visual feedback (`render_preview` + `Mold • Studio 3.0`) so agents can inspect and refine their own work in milliseconds.

2. **Rust Game Engines (`crates/mold`, starting with Kiln & Primitive)**
   - Embed `mold` directly in Rust to generate game-ready geometry, `LOD0..LODn`, `UCX_` convex collision hulls, `COLOR_0` vertex colors, MikkTSpace tangents, 4-PNG PBR texture sets, 1-draw-call atlases, skeletons, dense morph targets, looping animation clips, and instanced worlds.
   - Consume assets via zero-parse GPU buffers (`EngineAsset`, `SkinnedEngineAsset`, `EngineScene`) or stream them directly from checksummed, indexed `MOLDPAK1` binary packs (`< 1 ms` full biome decode, `< 100 µs` lazy single-asset streaming) without ever parsing glTF/OBJ/FBX at runtime.

---

## Article II — Non-Negotiable Engineering Invariants (Hard Laws)

These are **hard constraints**, not preferences. Any change that violates them is blocked until fixed:

1. **`#![forbid(unsafe_code)]` across the entire workspace.**
   Zero `unsafe`, zero C/C++ FFI, and zero third-party geometry kernels (no OpenCASCADE, CGAL, Assimp, Embree, or Blender runtime dependencies). Mold owns its geometry algorithms end-to-end.
2. **Zero dependency bloat.**
   Never add external crates when stdlib or owned Rust math suffices. Respect the pinned Rust toolchain (`rust-toolchain.toml`) and committed `Cargo.lock`.
3. **Bit-exact determinism & CPU ↔ GPU parity.**
   Use deterministic ordered structures (`BTreeMap`, `BTreeSet`, deterministic seeds, canonical floating-point quantization) so repeated runs produce identical bytes. CPU reference (`--reference`) and GPU compute (Vulkan / Metal via `wgpu`) must produce **bit-exact identical** outputs, verified on real GPU hardware. Never silently fall back from GPU to CPU and report it as GPU execution.
4. **Mathematical honesty & atomic transactions.**
   Use exact arithmetic (`BigRational` / `i128` predicates and exact BSP) wherever topological correctness depends on it. Enforce strict watertightness, manifoldness, outward winding, finite normals/UVs/tangents, normalized skin weights, and non-intersection by default; relax a guard **only** via explicit, typed opt-ins justified by domain semantics (such as `allow_self_intersections` for open alpha-cutout foliage cards or flush non-penetrating `gap = 0.0` assembly contact). Every failed edit rolls back atomically with a typed diagnostic and recovery hint — never silently corrupt a mesh.
5. **Warning-free compilation & clean formatting.**
   `rustfmt --edition 2024 --check` and strict `cargo clippy ... -- -D warnings` must pass with **0 warnings** across all workspace crates, examples, and tests before merge.

---

## Article III — Agent-First Product & API Principles

1. **Defend the MCP tool budget (no tool zoo).**
   Keep the MCP surface compact, flat, and discoverable (**50 curated tools**). Extend existing domain tools through typed actions/modes rather than adding redundant single-purpose tools that crowd LLM context windows.
2. **Zero-boilerplate semantic defaults.**
   Eliminate every needless step an agent has to memorize:
   - Publish intuitive semantic roles automatically (`$top`, `$bottom`, `$front`, `$back`, `$left`, `$right` on boxes; `$top`, `$bottom`, `$side` on cylinders/cones; named output roles on modeling operations).
   - Make common pipelines succeed on the first try under default settings (e.g., auto-unwrapping partial UVs in `synthesize_material`, allowing flush `gap = 0.0` `mate_above` in single-draw-call atlas baking, collapsing boolean-seam micro-slivers in default `remesh_mesh` before `rig_and_skin`, and auto-allowing double-sided `AlphaMode::Mask` card GLBs in `import_mesh`).
   - Document exact coordinate conventions and value ranges (`[0.0, 1.0]` vs. world meters, center vs. corner origin) directly in every JSON schema.
3. **Every authored thing must be visually inspectable.**
   Any attribute Mold can author (`clay`, `normals`, embedded PBR albedo/MR/normal/AO maps, 3D-projected decals, `AlphaMode::Mask` cutouts, `COLOR_0` vertex colors, LODs, `UCX_` colliders, skeletons, morph targets, animation clips, assemblies, and instanced scenes) must be inspectable both programmatically by agents (`render_preview` with `source="active" | "scene" | "assembly"`) and interactively by humans (`Mold • Studio 3.0` via `--live-port` and standalone `mold preview <file.moldpack | file.glb>`).
4. **One kernel, strict layering (zero duplicated geometry logic).**
   - `mesh-core`, `mesh-reference`, `mesh-model`: owned exact geometry, Booleans, remeshing, UV/LOD/collision, PBR synthesis/baking, rigging/skinning/morphs/clips, import/export, and `MOLDPAK1`.
   - `mesh-document`: immutable revisions, atomic prepare/commit/rollback transactions, undo/redo, and `GEOMBIN1` checkpoints.
   - `mesh-gpu`: WGSL compute execution with bit-exact CPU reference parity.
   - `mold` (Rust engine facade) and `mesh-cli` (MCP server, JSONL CLI, `mold preview`, Studio 3.0): thin, ergonomic interfaces over the kernel — never re-implementing geometry algorithms in front-end layers.

---

## Article IV — Evidence Over Claims (How We Measure Success)

1. **Blind Head-to-Head trials against Blender are ground truth.**
   Every major capability wave is tested by independent, blinded Mold vs. Blender artists given the exact same multi-asset specification and graded by an independent binary glTF 2.0 validator — comparing **pass rate**, **cold & warm wall-clock latency**, **script brevity (LOC)**, and **honest friction logs**.
2. **Real blind-agent friction outranks speculative features.**
   Whenever a blind trial exposes an unexpected rejection, schema ambiguity, missing roundtrip attribute, or parameter inconsistency, fixing that friction cleanly (with regression tests) takes top priority.
3. **No unverified claims.**
   Never claim a speedup, parity result, or capability without a paired `--release` benchmark (`scripts/agent_modeling_benchmark.py`, `crates/mold/examples/kiln_loader.rs`, `scripts/benchmark_kernel_v2.py`), bit-exact SHA-256 parity verification across CPU and GPU, and passing automated tests.

---

## Article V — Explicit Non-Goals (What Mold Refuses to Become)

Staying sharp means saying **no** clearly:

- **Not a desktop GUI DCC clone of Blender, Maya, or ZBrush.** `Mold • Studio 3.0` and `mold preview` are fast, zero-dependency visual *inspectors* for reviewing agent and procedural output — not mouse-driven interactive modeling GUIs.
- **Not a wrapper around headless Blender or C++ geometry libraries.** Everything builds and runs from one self-contained pure-Rust workspace.
- **Not a fast-but-sloppy "mesh soup" generator.** Speed never excuses flipped normals, NaN tangents, unnormalized skin weights, overlapping UV atlases, or silent self-intersections.
- **Not an unbounded collection of disconnected one-off tools.** Every capability must integrate cleanly across `mesh-model`, `crates/mold`, the 50-tool MCP surface, visual previewing, and the end-to-end benchmark suite.

---

## Article VI — Pre-Merge Alignment Gate

Before opening or merging any PR, confirm all seven checks:

1. **Mission fit:** Does this make AI agents faster/more reliable than Blender, or make `crates/mold` / `MOLDPAK1` stronger for Rust game engines (Kiln / Primitive)?
2. **Hard laws intact:** Still `#![forbid(unsafe_code)]`, zero new unnecessary crates, deterministic `BTreeMap`/`BTreeSet` ordering, and strict geometric honesty?
3. **Layering clean:** Does geometry live in `mesh-model`, transactions in `mesh-document`, and thin APIs in `mold` / `mesh-cli`?
4. **Agent ergonomics:** Are MCP tool count (50), schemas, bounds, defaults, and recovery hints crystal-clear for a blind agent with zero prior context?
5. **Visual parity:** If it produces visible geometry, attributes, or compositions, can both `render_preview` and `Mold • Studio 3.0` / `mold preview` inspect it?
6. **Verified on release + GPU:** Do `rustfmt --check`, strict Clippy (`-D warnings`), `--release` unit/integration tests, the full end-to-end agent benchmark (`scripts/agent_modeling_benchmark.py`), and bit-exact CPU ↔ GPU parity all pass?
7. **Honest reporting:** Are all timings, pass counts, and limitations reported from actual runs — never extrapolated?
