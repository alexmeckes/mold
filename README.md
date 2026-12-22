# Mold — Pure-Rust Exact 3D Modeling Kernel & Asset Compiler

> See [CONSTITUTION.md](CONSTITUTION.md) for engineering invariants and evidence standards, and [CHANGELOG.md](CHANGELOG.md) for Phase 1–33 history.

**Mold** is an owned, `#![forbid(unsafe_code)]`, zero-third-party-kernel 3D modeling stack in Rust for:

1. **AI Agents (`mold mcp`, JSONL CLI, Python SDK):** deterministic modeling with exact rational Booleans, semantic `$role` selections, atomic `prepare`/`commit`/rollback transactions, and built-in visual self-critique (`render_preview` + `Mold • Studio 3.0`).
2. **Rust Game Engines (`crates/mold`, `crates/mold-runtime`):** pure-Rust asset compilation (LODs, tangents, `UCX_` colliders, `COLOR_0`, PBR PNGs, skins/morphs/clips) and lightweight `MOLDPAK1` binary packs.

Blender and C/C++ geometry kernels (OpenCASCADE, CGAL, Assimp, Embree) are not runtime dependencies.

## Architecture

| Crate | Role |
| --- | --- |
| `mesh-core` | 3-tier exact `orient2d` predicates (`f64` → `i128` → `BigInt`), triangle contracts |
| `mesh-model` | Exact local-arrangement & rational BSP Booleans, bevel/inset/NURBS/Bishop planners, remeshing, UV/LOD/collision, PBR synthesis/baking, KTX2/BCn, rigging & retargeting, `OBJ/STL/3MF/GLB` I/O, `MOLDPAK1` builder |
| `mesh-document` | Immutable revisions, atomic transactions, `$role` queries, transactional `SceneGraph`, parametric programs, `GEOMBIN1` v3 checkpoints |
| `mesh-render` | Pure-Rust software rasterizer (GGX PBR, SSAO, 2× SSAA, cutaways, `$role` pins, critique sheets, bone/collider/socket overlays) |
| `mesh-gpu` | Optional `wgpu` WGSL compute backend (`modeling.wgsl`, `precise.wgsl`, `pbr_synth.wgsl`, `bvh_ao_bake.wgsl`, `sdf_grid.wgsl`) |
| `mold` | Ergonomic pure-Rust procedural authoring & asset-compilation facade |
| `mold-runtime` | Lightweight `wasm32`-clean runtime (`serde`, `thiserror`, `std` only): `MOLDPAK1` decoder/index/KTX2, `WorldStreamer`, `TrimeshBvh`, `NavMesh`, zero-alloc `CharacterAnimator` (`BlendSpace2D`, overlays, `LookAt`, 2-bone IK, spring chains) |
| `mold-presets` | Optional game-specific presets (`FrontierRanger`, `ArmoredKnight`, `StylizedHero`, `TimberWolf`, archetypes) |
| `mesh-cli` | `mold` / `mesh-cli` binaries: 53-tool MCP server, JSONL CLI, `Mold • Studio 3.0` (`--live-port`), `mold preview` |

## Quickstarts

Uses the pinned Rust toolchain (`rust-toolchain.toml`) and committed `Cargo.lock`.

**1. Native MCP Server + Live WebGL Studio (AI Agents)**

```sh
cargo build --locked --release -p mesh-cli
target/release/mold mcp --reference --live-port 8765
python3 scripts/install_mcp.py --live-port 8765   # Antigravity, Claude Desktop, Cursor, VS Code
```

Open `http://127.0.0.1:8765/` for **Mold • Studio 3.0** (camera-preserving SSE updates, PBR/UV/vcolor channels, GPU skinning, morph/clip scrubbing, cutaways, overlays, clickable `$role` tags). See [docs/mcp-setup.md](docs/mcp-setup.md) and the [Python SDK](sdk/python/README.md) (`pip install -e sdk/python`).

**2. Embed in Rust (`crates/mold` + `crates/mold-runtime`)**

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
```

**3. Interactive Inspector & Offline Demo**

```sh
target/release/mold preview artifacts/local/biome.moldpack
cargo run --locked --release -p mesh-cli -- demo --reference --out artifacts/local/my-demo
```

## Capability & CPU-vs-GPU Scope

| Domain | Execution | Honest Scope |
| --- | --- | --- |
| **Hard-surface CAD, Booleans, bevels, profiles, sweeps** | CPU (`mesh-model`) | **Core strength.** Exact `i128`/`BigInt` rational BSP, 0 self-intersections, atomic rollback, bounded CAD budgets (`<= 4,096` source tris). |
| **Asset finishing (UV, QEM LODs, `UCX_`, PBR, 4-format I/O)** | Multi-threaded CPU | **Core strength.** Quality-gated GLB export, BVH ray-traced AO, decals, 1-draw-call atlases, Botsch-Kobbelt remeshing, `OBJ/STL/3MF/GLB` roundtrip. |
| **Visual inspection (`render_preview`, `Studio 3.0`)** | CPU (`mesh-render`) + WebGL 2 | **Core strength.** Fast PBR/SSAO/SSAA PNG sheets with custom framing and bone/collider/socket overlays. |
| **`MOLDPAK1`, `WorldStreamer`, `CharacterAnimator`** | CPU (`mold-runtime`) | **Core strength.** Checksummed binary packs, `<1 µs` terrain height queries, zero-alloc animation/IK/springs (*zero-text-parse*, allocates buffers on decode). |
| **Procedural organic characters (SDF, hair, rig, paint, retopo)** | CPU (`mesh-model` + `mold-presets`) | **Prototyping tier.** Coarse SDFs (default 26 voxels), distance-based weights, height-band zone paint, greedy triangle-pair quad dissolution. |
| **GPU compute (`mesh-gpu`)** | WGSL via `wgpu` | **Scoped vertex materialization only.** Bit-exact affine (`modeling.wgsl`) & Knuth `TwoSum` (`precise.wgsl`) parity verified on Apple Metal; general GPU scaling and cross-vendor parity remain unestablished. |

See [docs/current-status.md](docs/current-status.md) for acceptance boundaries and open precision/fidelity gaps.

## Benchmarks & Verification

Mold distinguishes **deterministic procedural pipeline throughput** from **blind novel-brief AI agent trials**:

### Verified `--release` Performance Highlights (`CARGO_PROFILE_RELEASE_LTO=off`, Apple M5 Pro)

| Benchmark | Measured (`--release`) | Scope & Reproducible Command |
| --- | ---: | --- |
| 33-workflow MCP agent modeling suite (306 calls + PNG/GLB/STL/3MF/MOLDPAK1) | **3.41 s** (`5.68 s` cold) | **33/33 PASS** (`53` MCP tools, 33 isolated sessions): `python3 scripts/agent_modeling_benchmark.py --binary target/release/mold` |
| Exact arrangement Boolean — 12,480-tri curved sphere `Difference` / `Union` | **157.5 ms** / **225.9 ms** | `cargo test --locked --release -p mesh-model --test arrangement_booleans -- --nocapture` |
| Exact arrangement N-ary Boolean — 16-tool single-pass `Difference` | **197.1 ms** | 16 through-holes in 1 arrangement pass (`arrangement_booleans`, 8/8 PASS) |
| `MOLDPAK1` 5-asset biome build + checksummed decode (`510.0 KiB`, 13 PNGs) | **150.4 ms** build / **1.11 ms** decode | `0.08 µs` header · `22.3 µs` index · `58.3 µs` lazy `guardian`: `cargo run --locked --release -p mold --example kiln_loader` |
| HTTP `Range` streaming + frustum/physics/nav (`mold-runtime` standalone) | **311 B (0.11%)** header+index | `275.0 KiB` pack, `TrimeshBvh` raycast/capsule + `NavMesh` path: `cargo run --locked --release -p mold-runtime --example kiln_range_streamer` |

- **Other in-repo suites:** `scripts/benchmark_kernel_v2.py` (paired A/B CPU self-benchmark) and `scripts/blender_compare.py` ([docs/blender-comparison.md](docs/blender-comparison.md), BMesh differential correctness vs. Blender 5.1.1).
- **Blind AI agent trials vs. Blender:** Recorded Era-1 blind trials on novel briefs are in [docs/agent-modeling-benchmark.md](docs/agent-modeling-benchmark.md) (headless Blender 5.1.1 won 10 of 12 batches). For reproducible future blind trials on 6 non-preset briefs with an independent binary GLB grader, see [benchmarks/blind_novel_briefs/README.md](benchmarks/blind_novel_briefs/README.md). Unchecked external head-to-head numbers are omitted until reproducible scripts and graders are committed.

```sh
python3 scripts/check.py quick       # fmt, Python tests, Clippy, release build, reference smoke
python3 scripts/check.py reference   # + CPU workspace tests
python3 scripts/check.py gpu         # + full workspace & actual GPU parity smoke
```

Guides: [CONTRIBUTING.md](CONTRIBUTING.md) · [docs/README.md](docs/README.md) · [docs/agent-guide.md](docs/agent-guide.md) · [scripts/README.md](scripts/README.md)
