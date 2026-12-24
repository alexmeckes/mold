# Working in this repository (`mold` `v0.4.1`)

- Read [CONSTITUTION.md](CONSTITUTION.md) first for Mold's mission, non-negotiable invariants (`#![forbid(unsafe_code)]`, `BTreeMap`/`BTreeSet` determinism, zero external C/C++ geometry kernels), agent-first principles, non-goals, and pre-merge alignment gate.
- Read [README.md](README.md) for current `v0.4.1` capabilities and [docs/agent-guide.md](docs/agent-guide.md) for API choices, semantic `$role` selections, and transaction recovery. Performance work requires explicit task authorization and paired comparisons with unchanged quality policies.
- Use the pinned Rust toolchain (`rust-toolchain.toml`) and committed `Cargo.lock`; run commands from the workspace root.

## Workspace Architecture & Layer Boundaries (12 Crates)

Keep every change strictly in its owning layer (no upward dependencies, no cross-layer leakage):

| Crate | Layer & Ownership |
| --- | --- |
| `mesh-core` | 3-tier exact `orient2d` predicates (`f64` → `i128` → `BigInt`), triangle contracts, core numeric foundations |
| `mesh-reference` | CPU reference evaluator for exact vertex/attribute materialization & parity checking against `mesh-gpu` |
| `mesh-textures` | Pure-Rust mipmaps, texture baking utilities, BC1/BC4/BC5/BC7 & mobile ETC2/EAC encoders/decoders, Khronos KTX2 writer/inspector (`wasm32`-clean) |
| `mesh-gpu` | Optional `wgpu` WGSL compute & render backend (`modeling.wgsl`, `precise.wgsl`, `pbr_synth.wgsl`, `bvh_ao_bake.wgsl`, `sdf_grid.wgsl`, `high_to_low_bake.wgsl`, `pbr_preview.wgsl`) with explicit `GpuError::NoAdapter` (never silent CPU fallback) |
| `mold-runtime` | Lightweight zero-heavy-dep runtime (`serde`, `thiserror`, `std` only; `wasm32`-clean): `MOLDPAK1` decoder/index/KTX2, HTTP `Range` `PackSource`, `WorldStreamer`, `TrimeshBvh`, `NavMesh`, zero-alloc `CharacterAnimator` (`BlendSpace2D`, overlays, `LookAt`, 2-bone IK, spring chains, `ClipEvent`s) |
| `mold-presets` | Optional game-specific character & lookdev presets (`FrontierRanger`, `ArmoredKnight`, `StylizedHero`, `TimberWolf`, archetypes; `wasm32`-clean) |
| `mesh-model` | Core geometry kernel (`wasm32`-clean): exact local-arrangement & rational BSP Booleans (with seam auto-filleting), bevel/inset/NURBS/Bishop sweeps, smooth surface-projected SDF character bases, sleek Taubin-faired garment shells, multires sculpting, procedural foliage + `COLOR_0` wind weights, remeshing, LSCM/smart UV, QEM LODs, VHACD/convex colliders, `MaterialGraph`, voxel heat-diffusion rigging, Foot-IK, `OBJ/STL/3MF/GLB` I/O, `MOLDPAK1` builder |
| `mesh-world` | Declarative world & level compiler (`wasm32`-clean): chunked FBM+ridged heightfield terrain, grade-clamped Catmull-Rom spline roads, 4-channel RGBA splatmaps (`R=grass, G=dirt, B=cliff, A=road`), trim-sheet architecture & V-bleed auditing, deterministic biome/foliage scatter with road exclusion, `compile_zone` |
| `mesh-render` | Pure-Rust CPU PBR/SSAO/SSAA software rasterizer (`render_preview`, turnaround/expression/pose sheets, cutaways, `$role` callouts, bone/collider/socket overlays, gameplay readability audit, concept-art lookdev alignment) |
| `mesh-document` | Immutable revision graph, atomic `prepare`/`commit`/`discard` transactions, idempotent `request_id` replay, `$role` queries, transactional `DocumentSceneGraph`, parametric `Program` expressions, `GEOMBIN1` checkpoints (`wasm32`-clean) |
| `mold` | Ergonomic pure-Rust procedural authoring & asset-compilation facade (`wasm32`-clean) |
| `mesh-cli` | `mold` / `mesh-cli` binaries: **53-tool** stdio JSON-RPC 2.0 MCP server, JSONL CLI, **Mold • Studio 4.1** WebGL 2 live viewport (`--live-port` & `mold preview`), and asset/zone CLI commands |

## CLI Commands & 53-Tool MCP Contract

All user- and agent-facing workflows enter through `target/release/mold` (`crates/mesh-cli`):

- `mold mcp` — Native stdio JSON-RPC 2.0 MCP server with **53 curated tools** (do not casually inflate the tool count; keep schemas strict and compact), optional `--reference` CPU executor and `--live-port <PORT>` Studio 4.1 viewport.
- `mold preview <PATH>` — Standalone **Mold • Studio 4.1** WebGL 2 inspector (`--dump-summary`, `--clip-audit`, `--port`, `--no-open`) featuring live GPU `COLOR_0` wind sway, 4-channel terrain splatmap inspector, `LOD0`/`LOD1`/`LOD2` impostor switcher, 3D bone-socket gizmos + projected labels, NavMesh & off-mesh links, clipping heatmap, trim-sheet UV band audit, and gameplay readability HUD.
- `mold compile-zone` — Compiles declarative `.zone.json` manifests (heightfield terrain, roads, splatmaps, botanical foliage LODs/impostors, ruins, `TrimeshBvh`, `NavMesh`, KTX2) into checksummed `MOLDPAK1` archives.
- `mold watch` — Hot-reload daemon watching `.zone.json` / asset sources and atomically emitting `.moldpack` + `.reload.json` manifests for live engine reload.
- `mold remix` — Non-destructive mesh remixing & variation pipeline over existing `.glb`/`.moldpack` assets.
- `mold lookdev` — Concept-art / reference image alignment scoring (silhouette IoU, proportion, value histogram, color palette + `MaterialGraph` `ColorRamp` stop extraction).
- `mold refine` — Closed-loop automated critique & refinement driver over renders and readability/lookdev metrics.
- `mold demo` — Offline self-contained multi-asset demonstration generator.
- `mold verify-export` — Read-only fidelity verifier comparing saved `.glb` exports against exact candidate geometry, UVs, tangents, PBR factors, and embedded PNGs.
- `mold run` — Headless JSONL command-stream runner for deterministic scripted sessions.

## Modeling & Protocol Contracts

- Use `describe_operation` for geometry, `describe_command` for JSONL requests, and `schema` for the typed bundle. Direct operations, selection edits, program actions, and `precise_*` feature-stack commands have distinct envelopes; use [docs/agent-guide.md](docs/agent-guide.md#choose-an-interface) for routing.
- Choose ordinary or explicit `precise_*` sessions before editing; precise operations are not `Scalar` program actions. A live precise feature stack accepts only its parameter edits as modeling commands; history/recovery use the precise API.
- Prefer named `$role` outputs or count-checked program targets over raw numeric IDs. Treat references as revision-scoped and require lossless `u64` handling in clients.
- Preserve authored `f64` arithmetic, source coordinates, and frozen target domains; never round targets or loosen validation guards to turn a rejection into a pass.
- Preserve topology/precision/resource bounds, attributes, and named output roles. Use exact retained reports for verification claims.

## Agent Build & Verification Hygiene

Always run build and verification commands from the workspace root with deterministic, disk-friendly flags:

```sh
# 1. Fast disk-friendly cargo environment (avoids multi-GB incremental/debug bloat)
export CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0

# 2. Agent hygiene & markdown link gates (fast, zero-compile, CI-enforced)
python3 scripts/check_agent_hygiene.py --json
python3 scripts/check_markdown_links.py

# 3. Standard repository verification tiers
python3 scripts/check.py quick       # fmt, Python tests, Clippy, release build, reference smoke
python3 scripts/check.py reference   # + CPU workspace tests
python3 scripts/check.py gpu         # + full workspace & actual GPU parity smoke

# 4. Strict Rust formatting, Clippy & targeted tests (--locked --offline)
cargo fmt --all --check
cargo clippy --locked --offline --workspace --all-targets -- -D warnings
cargo test --locked --offline -p <changed-crate>

# 5. WebAssembly verification across all 7 WASM-compatible crates
cargo check --locked --offline --target wasm32-unknown-unknown --no-default-features -p mold-runtime -p mold-presets
cargo check --locked --offline --target wasm32-unknown-unknown -p mesh-textures -p mesh-model -p mesh-world -p mesh-document -p mold
```

- **Docs-only changes** need `python3 scripts/check_markdown_links.py` (and example checks if code snippets changed), not the full GPU suite. Always report the exact checks run, their executor, and any unavailable GPU checks honestly.
- **Disk & artifact hygiene:** Keep `artifacts/` and `benchmarks/` slim—commit only fixtures referenced by automated tests. Write disposable runs to ignored `artifacts/local/` or `/tmp/`, and remove disposable worktree `target/` directories before finishing a task. Never infer performance claims without paired, unchanged-policy benchmarks (`scripts/benchmark_kernel_v2.py`).

## Parallel Agent Coordination

- Split independent deliverables across separate git worktrees with explicit, disjoint file ownership so two agents never edit the same file concurrently.
- Keep tightly coupled changes with one agent; size parallel workers strictly to independent tasks.
- The coordinator owns shared interfaces, assigns clear file boundaries and verification commands, integrates completed branches, and runs focused integration checks. Coordinate builds so parallel workers reuse a single release binary (`target/release/mold`) where possible.
- For blind modeling trials, keep authors independent and withhold grading feedback until submissions are sealed. Follow the trial's timing and concurrency rules.
