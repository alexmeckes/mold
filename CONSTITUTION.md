# The Mold Constitution

> **What we are building, who it serves, what we refuse to compromise, and how every decision is judged.**
>
> Read this before proposing architecture, adding a tool, relaxing a geometry guard, or starting a new phase. Pair with [AGENTS.md](AGENTS.md) (workspace rules) and [CONTRIBUTING.md](CONTRIBUTING.md) (verification procedure).

---

## Preamble — The Mission

**Mold** is an **AI-first, exact, zero-third-party-kernel 3D modeling engine in pure safe Rust**, built for two tightly coupled goals:

1. **Be the best 3D authoring backend for AI agents — decisively outperforming traditional DCCs** in determinism, geometric validity, transactional safety, visual self-critique, and programmatic ergonomics.
2. **Be the native procedural modeling and asset-packaging engine (`crates/mold` + `crates/mold-runtime`) for Rust game engines** — built alongside **Kiln** (engine) and **Primitive** (game) — delivering GPU-ready buffers and sub-millisecond zero-text-parse binary asset packs (`MOLDPAK1`) with zero external C/C++ runtime dependencies.

Traditional DCCs (Blender, Maya, Houdini) were built around human mouse-and-viewport workflows. When AI agents drive them via Python scripts, they pay multi-second cold starts, fragile active-object/mode/context state, silent non-manifold corruption, boilerplate shader-node plumbing, and hundreds of lines of glue code.

**Mold reverses that inversion.** Every primitive, semantic selection, Boolean, remesh, PBR texture synthesizer, rig, morph target, animation clip, instanced scene, software preview, live viewport, and binary pack is engineered from day one for **deterministic, inspectable, atomic, millisecond-scale programmatic and agentic authoring**.

---

## Article I — Our Two First-Class Users

Every feature must directly serve at least one of these two users — ideally both through the exact same kernel primitives:

1. **AI Agents (`mold mcp`, JSONL CLI, Python SDK)**
   - Author mechanical CAD parts, hard-surface props, organic sculpted/remeshed shapes, procedural PBR materials with decals and directional top-coats, rigged/morphed/animated actors, multi-part assemblies, and instanced biomes.
   - Receive structured diagnostics, actionable recovery hints, atomic rollback on failure, and instant self-contained visual feedback (`render_preview` + `Mold • Studio 3.0`) so agents can inspect and refine their own work in milliseconds.

2. **Rust Game Engines (`crates/mold` at author time; `crates/mold-runtime` at runtime)**
   - Embed `mold` directly in Rust to generate game-ready geometry, `LOD0..LODn`, `UCX_` convex collision hulls, `COLOR_0` vertex colors, MikkTSpace tangents, 4-PNG PBR texture sets, 1-draw-call atlases, skeletons, dense morph targets, looping animation clips, and instanced worlds.
   - Consume assets at runtime through lightweight `mold-runtime` (`serde`, `thiserror`, `std` only — no modeling kernel, `num-bigint`, or `wgpu`) via checksummed, indexed `MOLDPAK1` binary packs, `WorldStreamer`, and zero-allocation `CharacterAnimator` without ever parsing glTF/OBJ/FBX text at runtime.

---

## Article II — Non-Negotiable Engineering Invariants (Hard Laws)

These are **hard constraints**, not preferences. Any change that violates them is blocked until fixed:

1. **`#![forbid(unsafe_code)]` across the entire workspace.**
   Zero `unsafe`, zero C/C++ FFI, and zero third-party geometry kernels (no OpenCASCADE, CGAL, Assimp, Embree, or Blender runtime dependencies). Mold owns its geometry algorithms end-to-end. Every workspace crate root and binary target must declare `#![forbid(unsafe_code)]`.
2. **Zero dependency bloat.**
   Never add external crates when stdlib or owned Rust math suffices. Respect the pinned Rust toolchain (`rust-toolchain.toml`) and committed `Cargo.lock`. Keep `mold-runtime` free of heavy compiler/math/GPU crates.
3. **Bit-exact determinism & honest CPU ↔ GPU scope.**
   Use deterministic ordered structures (`BTreeMap`, `BTreeSet`, deterministic seeds, canonical floating-point quantization, and explicit sorting before reduction whenever internal hash maps are used on hot paths) so repeated geometry, export, and `MOLDPAK1` builds produce identical bytes (session-scoped `document_id` UUIDs are explicitly excluded from geometry/export identity). Where `mesh-gpu` WGSL compute recipes execute vertex materialization (`modeling.wgsl` affine recipes and `precise.wgsl` Knuth `TwoSum`), GPU output must be **bit-exact identical** to CPU reference (`--reference`) on verified hardware; never silently fall back from GPU to CPU and report it as GPU execution, and never claim CPU-only algorithms (exact Booleans, remeshing, PBR synthesis, rigging, streaming) run on GPU.
4. **Mathematical honesty & atomic transactions.**
   Use exact arithmetic (`BigRational` / `BigInt` / `i128` predicates and exact BSP) wherever topological correctness depends on it. Enforce strict watertightness, manifoldness, outward winding, finite normals/UVs/tangents, normalized skin weights, and non-intersection by default; relax a guard **only** via explicit, typed opt-ins justified by domain semantics (such as `allow_self_intersections` for open alpha-cutout foliage cards or flush non-penetrating `gap = 0.0` assembly contact). Every failed edit rolls back atomically with a typed diagnostic and recovery hint — never silently corrupt a mesh.
5. **Warning-free compilation & clean formatting.**
   `cargo fmt --all --check` and strict `cargo clippy --locked --workspace --all-targets -- -D warnings` must pass with **0 warnings** across all workspace crates, examples, and tests before merge.

---

## Article III — Agent-First Product & API Principles

1. **Focused, single-domain MCP tools (no mega-tool dumping grounds).**
   Avoid both an unbounded tool zoo *and* artificial tool-count caps that force unrelated domains into bloated mega-tools with dozens of colliding actions. Design **focused, single-domain tools with strict per-tool JSON Schema validation and compact Turn-1 token cost** so an LLM can validate required parameters from the schema without trial-and-error runtime rejections.
2. **Zero-boilerplate semantic defaults.**
   Eliminate every needless step an agent has to memorize:
   - Publish intuitive semantic roles automatically (`$top`, `$bottom`, `$front`, `$back`, `$left`, `$right` on boxes; `$top`, `$bottom`, `$side` on cylinders/cones; named output roles on modeling operations).
   - Make common pipelines succeed on the first try under default settings (e.g., auto-unwrapping partial UVs in `synthesize_material`, allowing flush `gap = 0.0` `mate_above` in single-draw-call atlas baking, collapsing boolean-seam micro-slivers in default `remesh_mesh` before rigging, and auto-allowing double-sided `AlphaMode::Mask` card GLBs in `import_mesh`).
   - Document exact coordinate conventions and value ranges (`[0.0, 1.0]` vs. world meters, center vs. corner origin) directly in every JSON schema.
3. **Every authored thing must be visually inspectable.**
   Any attribute Mold can author (`clay`, `normals`, embedded PBR albedo/MR/normal/AO maps, 3D-projected decals, `AlphaMode::Mask` cutouts, `COLOR_0` vertex colors, LODs, `UCX_` colliders, skeletons, ragdoll capsules, attachment sockets, morph targets, animation clips, assemblies, and instanced scenes) must be inspectable both programmatically by agents (`render_preview` with flexible framing and debug overlays) and interactively by humans (`Mold • Studio 3.0` via `--live-port` and standalone `mold preview <file.moldpack | file.glb>`).
4. **One kernel, strict layering (zero duplicated geometry or rendering logic).**
   - `mesh-core`, `mesh-model`: owned exact geometry, Booleans, bevel/inset planners, remeshing, UV/LOD/collision, PBR synthesis/baking, rigging/skinning/morphs/clips, unified `OBJ/STL/3MF/GLB` I/O, and `MOLDPAK1` authoring.
   - `mesh-document`: immutable revisions, atomic prepare/commit/rollback transactions, undo/redo, and `GEOMBIN1` checkpoints.
   - `mesh-render`: standalone pure-Rust software PBR/SSAO/SSAA rasterizer and diagnostic overlay renderer.
   - `mesh-gpu`: WGSL compute execution (`modeling.wgsl` / `precise.wgsl`) with bit-exact CPU reference parity (`mesh-reference` retained only as internal parity dev-oracle if needed).
   - `mold-runtime`: lightweight, zero-heavy-dep runtime decoder & simulation crate (`MOLDPAK1` reader/index, `WorldStreamer`, `CharacterAnimator`, 2-bone IK, spring chains).
   - `mold-presets`: optional game-specific content presets (`FrontierRanger`, `ArmoredKnight`, `StylizedHero`, `TimberWolf`, character archetypes) separated cleanly from general kernel mechanisms.
   - `mold` (Rust authoring facade) and `mesh-cli` (MCP server, JSONL CLI, `mold preview`, Studio 3.0): thin, ergonomic front-ends — never re-implementing geometry planners, exporters, or rasterizers in front-end layers.

---

## Article IV — Evidence Over Claims (How We Measure Success)

1. **Separate procedural pipeline throughput from blind novel-brief agent trials.**
   - *Pipeline/compiler throughput* (e.g. `scripts/agent_modeling_benchmark.py`, `scripts/benchmark_kernel_v2.py`, `crates/mold/examples/{kiln_loader,primitive_slice_pack}.rs`) measures deterministic Rust execution latency and must never be conflated with LLM authoring efficiency.
   - *Blind Head-to-Head agent trials against Blender* measure independent, blinded agents given novel briefs (not bespoke single-call Mold presets) and graded by an independent geometry/glTF validator — comparing **pass rate**, **authoring & revision time**, **cold/warm execution latency**, and **honest friction logs**.
2. **Real blind-agent friction outranks speculative features.**
   Whenever a blind trial exposes an unexpected rejection, schema ambiguity, missing roundtrip attribute, or parameter inconsistency, fixing that friction cleanly (with regression tests) takes top priority.
3. **No unverified or unreproducible claims.**
   Never publish a speedup, parity claim, hardware coverage claim, or Blender comparison in `README.md` or docs unless the exact benchmark scripts, inputs, graders, and reproducible commands are checked into the repository and backed by passing `--release` runs and CI tests. Report limitations and losses (including historical Blender wins in `docs/agent-modeling-benchmark.md`) with the same honesty as wins.

---

## Article V — Explicit Non-Goals (What Mold Refuses to Become)

Staying sharp means saying **no** clearly:

- **Not a desktop GUI DCC clone of Blender, Maya, or ZBrush.** `Mold • Studio 3.0` and `mold preview` are fast, zero-dependency visual *inspectors* for reviewing agent and procedural output — not mouse-driven interactive modeling GUIs.
- **Not a wrapper around headless Blender or C++ geometry libraries.** Everything builds and runs from one self-contained pure-Rust workspace.
- **Not a fast-but-sloppy "mesh soup" generator.** Speed never excuses flipped normals, NaN tangents, unnormalized skin weights, overlapping UV atlases, or silent self-intersections.
- **Not a single monolithic crate forcing runtime engines to compile CAD Booleans.** Runtime loading/animation stays isolated in `mold-runtime`, and game-specific art presets stay isolated in `mold-presets`.

---

## Article VI — Pre-Merge Alignment Gate

Before opening or merging any PR, confirm all seven checks:

1. **Mission fit:** Does this make AI agents faster/more reliable, or make `mold` / `mold-runtime` stronger for Rust game engines?
2. **Hard laws intact:** Still `#![forbid(unsafe_code)]` on every crate/target, zero unnecessary crates, deterministic `BTreeMap`/`BTreeSet` ordering, and strict geometric honesty?
3. **Layering clean:** Does geometry live in `mesh-model`, transactions in `mesh-document`, software rendering in `mesh-render`, runtime loading/animation in `mold-runtime`, game presets in `mold-presets`, and thin APIs in `mold` / `mesh-cli`?
4. **Agent ergonomics:** Are MCP tools focused and single-domain, with strict per-tool JSON Schema validation, compact Turn-1 token cost, clear bounds/defaults, and actionable recovery hints?
5. **Visual parity:** If it produces visible geometry, attributes, rigs, colliders, sockets, or compositions, can both `render_preview` and `Mold • Studio 3.0` / `mold preview` inspect it?
6. **Verified in CI & release:** Do `cargo fmt --all --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, `--release` tests across all crates (including `mold`, `mold-runtime`, `mold-presets`, `mesh-render`, `mesh-cli`, and `mold --examples`), `scripts/agent_modeling_benchmark.py`, and (when GPU recipes are touched) verified CPU ↔ GPU parity all pass?
7. **Honest reporting:** Are all timings, pass counts, execution boundaries (CPU vs. GPU), and limitations backed by checked-in reproducible artifacts — never extrapolated or cherry-picked?
