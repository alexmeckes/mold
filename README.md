# Mold `v0.4.1` — Pure-Rust Exact 3D Modeling Kernel & Game Asset Compiler

> See [CONSTITUTION.md](CONSTITUTION.md) for engineering invariants and evidence standards, [AGENTS.md](AGENTS.md) for the AI-agent handbook, [docs/showcase/README.md](docs/showcase/README.md) for live deterministic renders, and [CHANGELOG.md](CHANGELOG.md) for `v0.1.0`–`v0.4.1` & Phase 1–33 history.

**Mold** is an owned, `#![forbid(unsafe_code)]`, zero-third-party-kernel 3D modeling kernel, procedural world compiler, and game-asset pipeline in Rust for:

1. **AI Agents (`mold mcp`, JSONL CLI, Python SDK):** 53 curated MCP tools with exact rational Booleans (including seam auto-filleting), smooth surface-projected characters, procedural foliage & terrain, semantic `$role` selections, atomic `prepare`/`commit`/rollback transactions, and built-in visual self-critique (`render_preview`, `mold lookdev`, `mold refine`, and **Mold • Studio 4.1**).
2. **Rust Game Engines (`crates/mold`, `crates/mold-runtime`):** pure-Rust asset & zone compilation (multi-LODs + impostors, tangents, `UCX_` / VHACD colliders, `COLOR_0` wind weights, `MaterialGraph` PBR + BC7/ETC2 KTX2, rigged/animated skins with Foot-IK, ragdolls, sockets & `ClipEvent`s, `TrimeshBvh`, `NavMesh`) packed into checksummed `MOLDPAK1` binary archives.

Blender and C/C++ geometry kernels (OpenCASCADE, CGAL, Assimp, Embree) are not runtime dependencies.

## Architecture (12 Workspace Crates)

| Crate | Role |
| --- | --- |
| `mesh-core` | 3-tier exact `orient2d` predicates (`f64` → `i128` → `BigInt`), triangle contracts |
| `mesh-reference` | Deterministic CPU reference evaluator for exact vertex/attribute materialization & `mesh-gpu` parity checks |
| `mesh-textures` | Pure-Rust mipmaps, BC1/BC4/BC5/BC7 & mobile ETC2/EAC texture compression, Khronos KTX2 writer/inspector (`wasm32`-clean) |
| `mesh-gpu` | Optional `wgpu` WGSL compute & PBR preview backend (`modeling.wgsl`, `precise.wgsl`, `pbr_synth.wgsl`, `bvh_ao_bake.wgsl`, `sdf_grid.wgsl`, `high_to_low_bake.wgsl`, `pbr_preview.wgsl`) |
| `mold-runtime` | Lightweight `wasm32`-clean runtime (`serde`, `thiserror`, `std` only): `MOLDPAK1` decoder/index/KTX2, HTTP `Range` streaming, `WorldStreamer`, `TrimeshBvh`, `NavMesh`, zero-alloc `CharacterAnimator` (`BlendSpace2D`, overlays, `LookAt`, 2-bone IK, spring chains, `ClipEvent`s) |
| `mold-presets` | Optional game-specific character & lookdev presets (`FrontierRanger`, `ArmoredKnight`, `StylizedHero`, `TimberWolf`, archetypes; `wasm32`-clean) |
| `mesh-model` | Exact local-arrangement & rational BSP Booleans (with seam auto-filleting), bevel/inset/NURBS/Bishop sweeps, smooth SDF character bases + Taubin-faired armor shells, multires sculpting, procedural foliage + `COLOR_0` wind baking, remeshing, LSCM/smart UV, QEM LODs, VHACD/convex colliders, `MaterialGraph`, voxel heat-diffusion rigging, Foot-IK, `OBJ/STL/3MF/GLB` I/O, `MOLDPAK1` builder (`wasm32`-clean) |
| `mesh-world` | Declarative zone compiler (`compile_zone`): chunked FBM+ridged terrain, grade-clamped Catmull-Rom spline roads, 4-channel RGBA splatmaps (`R=grass, G=dirt, B=cliff, A=road`), trim-sheet architecture & V-bleed audits, deterministic biome/foliage scatter with road exclusion (`wasm32`-clean) |
| `mesh-render` | Pure-Rust CPU software PBR rasterizer (GGX PBR, SSAO, 2× SSAA, cutaways, `$role` pins, critique sheets, bone/collider/socket overlays, gameplay readability & concept-art lookdev alignment) |
| `mesh-document` | Immutable revisions, atomic transactions, `$role` queries, transactional `DocumentSceneGraph`, parametric `Program` expressions, `GEOMBIN1` checkpoints (`wasm32`-clean) |
| `mold` | Ergonomic pure-Rust procedural authoring & asset-compilation facade (`wasm32`-clean) |
| `mesh-cli` | `mold` / `mesh-cli` binaries: 53-tool MCP server, JSONL CLI, **Mold • Studio 4.1** (`--live-port` & `mold preview`), `compile-zone`, `watch`, `remix`, `lookdev`, `refine`, `demo`, `verify-export` |

## Visual Showcase

See [docs/showcase/README.md](docs/showcase/README.md) for all **5 deterministic pure-Rust PBR renders** generated live from kernel geometry (`cargo run --locked --offline -p mesh-cli --example generate_showcase`):

- **[`hero_character_turnaround.png`](docs/showcase/hero_character_turnaround.png)** — Smooth surface-projected `HeroBiped` 4-panel turnaround with sleek Taubin-faired steel cuirass, gilded pauldrons, and aligned `weapon_hand_r` socket
- **[`foliage_grove.png`](docs/showcase/foliage_grove.png)** — Procedural vegetation (`PineTree`, `GnarledOak`, `Deadwood`, `Shrub`, `GrassClump`), alpha-cutout leaf-card atlases, `COLOR_0` wind weights, LOD1/impostors, and road-excluding biome scatter
- **[`trim_sheet_archway.png`](docs/showcase/trim_sheet_archway.png)** — Medieval stone archway with `MaterialGraph` PBR maps and tangent-frame stamped bronze keystone & iron rivets
- **[`boolean_bracket_cad.png`](docs/showcase/boolean_bracket_cad.png)** — Exact local-arrangement Boolean stepped mounting flange with semantic `$role` callout pins
- **[`ribstone_zone_overview.png`](docs/showcase/ribstone_zone_overview.png)** — Declaratively compiled `ribstone_reach` zone (`MOLDPAK1` terrain, ruins, scatter, `TrimeshBvh`, `NavMesh`)

## Quickstarts

Uses the pinned Rust toolchain (`rust-toolchain.toml`) and committed `Cargo.lock`.

**1. Native MCP Server + Mold • Studio 4.1 Live Viewport (AI Agents)**

```sh
cargo build --locked --release -p mesh-cli
target/release/mold mcp --reference --live-port 8765
python3 scripts/install_mcp.py --live-port 8765   # Antigravity, Claude Desktop, Cursor, VS Code
```

Open `http://127.0.0.1:8765/` for **Mold • Studio 4.1** (camera-preserving SSE updates, live GPU `COLOR_0` wind sway, 4-channel terrain splatmap inspector, `LOD0`/`LOD1`/`LOD2` impostor switcher, 3D bone-socket gizmos + projected labels, GPU skinning, morph/clip scrubbing, NavMesh & off-mesh links, clipping heatmap, trim-sheet UV & readability HUD, cutaways, clickable `$role` tags). See [docs/mcp-setup.md](docs/mcp-setup.md) and the [Python SDK](sdk/python/README.md) (`pip install -e sdk/python`).

**2. Asset, Zone & Lookdev CLI Workflows**

```sh
target/release/mold preview path/to/asset_or_zone.moldpack          # Studio 4.1 interactive inspector
target/release/mold compile-zone zone.json --out zone.moldpack      # Terrain + roads + foliage + BVH + NavMesh
target/release/mold watch zone.json --out-dir packs/                # Hot-reload daemon (.reload.json manifests)
target/release/mold lookdev asset.glb --reference concept.png       # Silhouette/proportion/palette alignment
target/release/mold refine asset.glb --reference concept.png        # Closed-loop lookdev & readability refinement
target/release/mold remix base.glb --out variant.glb                # Non-destructive mesh remix pipeline
```

**3. Embed in Rust (`crates/mold` + `crates/mold-runtime`)**

```rust
use mold::{EngineAsset, Model, PbrMaterial};

fn build_crate() -> mold::Result<EngineAsset> {
    let mut model = Model::new();
    model
        .sketch_extrude_rounded_rect([1.2, 0.8], 0.08, 4, 0.7, "crate")?
        .bevel_edges("$crate.edges.top_outer", 0.04, 1)?
        .assign_material("all", PbrMaterial::new("steel").metallic(0.85).roughness(0.35))?
        .unwrap_and_pack_uvs_smart()?
        .generate_lods(&[0.6, 0.35])?
        .build_convex_collider("crate")?;
    model.to_engine_asset("sci_fi_crate")
}
```

```sh
cargo run --locked --release -p mold --example kiln_loader -- artifacts/local/biome.moldpack
cargo run --locked --release -p mold --example primitive_slice_pack -- artifacts/local/slice
cargo run --locked --release -p mesh-cli -- demo --reference --out artifacts/local/my-demo
```

## Capability & CPU-vs-GPU Scope (`v0.4.1`)

| Domain | Execution | Honest Scope |
| --- | --- | --- |
| **Hard-surface CAD, Booleans, bevels, sweeps, NURBS** | CPU (`mesh-model`) | **Core strength.** Exact `i128`/`BigInt` rational BSP & local-arrangement Booleans, seam auto-filleting (`seam_fillet_width`), auto-clamping bevels, Bishop 3D sweeps, NURBS/Coons/Gordon patches, 0 self-intersections, atomic rollback. |
| **Asset finishing, `MaterialGraph` & KTX2 (`BC7`/`ETC2`)** | Multi-threaded CPU (`mesh-model`, `mesh-textures`) | **Core strength.** Quality-gated GLB export, sparse CG LSCM + smart UV0/UV1, QEM LODs, VHACD/convex colliders, 22-node `MaterialGraph`, 4K dirty-sculpt baking, pure-Rust BC1/BC4/BC5/BC7 & ETC2/EAC KTX2, `OBJ/STL/3MF/GLB` roundtrip. |
| **Smooth characters, armor & rigging** | CPU (`mesh-model` + `mold-presets`) | **Stylized game-ready tier.** Surface-projected SDF `build_character_base` with Taubin fairing (mean dihedral `33.77° → 17.15°`), sleek Taubin-faired `extract_garment_shell` armor with pose-swept zero-clipping, voxel heat-diffusion auto-skinning, Dual-Quaternion Skinning, Foot-IK, `ClipEvent`s, aligned upright `weapon_hand_r` sockets, and 2-draw-call `compose_character`. |
| **Living worlds, terrain, roads & botanical foliage** | CPU (`mesh-world` + `mesh-model`) | **Core strength.** Chunked FBM+ridged heightfields, grade-clamped Catmull-Rom spline roads, 4-channel RGBA splatmaps, procedural species (`PineTree`, `GnarledOak`, `Deadwood`, `Shrub`, `GrassClump`) with leaf-card atlases, `COLOR_0` wind weights, LOD1 + 3-plane impostors, road-excluding scatter, trim-sheet kits, and `compile-zone`. |
| **Visual lookdev (`mesh-render`, `Studio 4.1`, `lookdev`/`refine`)** | CPU (`mesh-render`) + WebGL 2 + optional `mesh-gpu` | **Core strength.** Deterministic PBR/SSAO/SSAA PNGs, concept-art alignment (`mold lookdev`), closed-loop `mold refine`, and Studio 4.1 live wind sway, splatmap channel inspector, LOD switcher, socket 3D gizmos + labels, NavMesh, clipping heatmap, trim-sheet UV & readability HUD. |
| **GPU compute & preview (`mesh-gpu`)** | WGSL via `wgpu` | **Scoped compute + PBR preview.** Verified CPU/Apple Metal parity for affine (`modeling.wgsl`), Knuth `TwoSum` (`precise.wgsl`), `256³` SDF grid (`sdf_grid.wgsl`), BVH AO bake (`bvh_ao_bake.wgsl`), tiled PBR (`pbr_synth.wgsl`), high-to-low bake, and WGSL PBR preview (`pbr_preview.wgsl`); explicit `GpuError::NoAdapter` without silent fallback. |
| **Engine streaming runtime (`mold-runtime`)** | CPU / `wasm32` (`mold-runtime`) | **Core strength.** Checksummed `MOLDPAK1` (`INDEXED`, `EXTENDED_SKIN`, `EXTENDED_MATERIALS`, `WORLD_PHYSICS_NAV`, `COMPRESSED_TEXTURES`, `CLIP_EVENTS`), HTTP `Range` streaming, `<1 µs` terrain height queries, `TrimeshBvh`, `NavMesh`, and zero-alloc `CharacterAnimator`. |

See [docs/current-status.md](docs/current-status.md) for acceptance boundaries and open precision/fidelity gaps.

## Benchmarks & Verification

Mold distinguishes **deterministic procedural pipeline throughput** from **blind novel-brief AI agent trials**:

### Verified `--release` Performance & Trial Highlights (`CARGO_PROFILE_RELEASE_LTO=off`, Apple M5 Pro)

| Benchmark | Measured (`--release`) | Scope & Reproducible Command |
| --- | ---: | --- |
| **Live 20-brief blind novel-brief MCP trial (`v0.2.0`)** | **24.72 s** (`1.24 s/asset`) | **20/20 PASS (100%)** across 295 MCP calls & independent binary `.glb` grader ([report](benchmarks/blind_novel_briefs/MOLD_TRIAL_REPORT.md)): `python3 benchmarks/blind_novel_briefs/run_mold_trial.py --binary target/release/mold` |
| 33-workflow MCP agent modeling suite (306 calls + PNG/GLB/STL/3MF/MOLDPAK1) | **3.41 s** (`5.68 s` cold) | **33/33 PASS** (`53` MCP tools, 33 isolated sessions): `python3 scripts/agent_modeling_benchmark.py --binary target/release/mold` |
| Exact arrangement Boolean — 12,480-tri curved sphere `Difference` / `Union` | **157.5 ms** / **225.9 ms** | `cargo test --locked --release -p mesh-model arrangement_booleans -- --nocapture` |
| Exact arrangement N-ary Boolean — 16-tool single-pass `Difference` | **197.1 ms** | 16 through-holes in 1 arrangement pass (`arrangement_booleans`, 8/8 PASS) |
| `MOLDPAK1` 5-asset biome build + checksummed decode (`510.0 KiB`, 13 PNGs) | **150.4 ms** build / **1.11 ms** decode | `0.08 µs` header · `22.3 µs` index · `58.3 µs` lazy `guardian`: `cargo run --locked --release -p mold --example kiln_loader` |
| HTTP `Range` streaming + frustum/physics/nav (`mold-runtime` standalone) | **311 B (0.11%)** header+index | `275.0 KiB` pack, `TrimeshBvh` raycast/capsule + `NavMesh` path: `cargo run --locked --release -p mold-runtime --example kiln_range_streamer` |

- **Other in-repo suites:** `scripts/benchmark_kernel_v2.py` (paired A/B CPU self-benchmark), `scripts/blender_compare.py` ([docs/blender-comparison.md](docs/blender-comparison.md), BMesh differential correctness vs. Blender 5.1.1), and [benchmarks/blind_novel_briefs/README.md](benchmarks/blind_novel_briefs/README.md). Historical Era-1 blind trials are preserved in [docs/agent-modeling-benchmark.md](docs/agent-modeling-benchmark.md).

```sh
python3 scripts/check.py quick       # fmt, Python tests, Clippy, release build, reference smoke
python3 scripts/check.py reference   # + CPU workspace tests
python3 scripts/check.py gpu         # + full workspace & actual GPU parity smoke
```

Guides: [AGENTS.md](AGENTS.md) · [CONTRIBUTING.md](CONTRIBUTING.md) · [docs/README.md](docs/README.md) · [docs/agent-guide.md](docs/agent-guide.md) · [docs/showcase/README.md](docs/showcase/README.md) · [scripts/README.md](scripts/README.md)

## License

Mold is released under the [MIT License](LICENSE).
