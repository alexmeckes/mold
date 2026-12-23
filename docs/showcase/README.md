# Mold Visual Showcase & Benchmark Summary

All four renders below were generated deterministically in pure Rust (`#![forbid(unsafe_code)]`) by Mold's built-in PBR software rasterizer (`mesh-render`, 2×2 supersampled AA, screen-space crevice AO) from live kernel geometry via:

```sh
cargo run --locked --offline -p mesh-cli --example generate_showcase
```

## 1. Rigged `HeroBiped` Character Turnaround & Fitted Armor

4-panel turnaround (`FRONT` with `X=0` centerline and 8-head proportion ruler, `SIDE` with height ticks, `BACK`, and `3/4 HEAD` closeup) built via SDF parametric `build_character_base`, zero-poke-through `extract_garment_shell` steel cuirass and gilded pauldrons, and `HeroBiped` skeleton overlay (`113.0 KB`, `512×512`).

![HeroBiped 4-panel character turnaround with fitted cuirass, gilded pauldrons, and skeleton overlay](hero_character_turnaround.png)

## 2. Medieval Stone Archway (`MaterialGraph` PBR + Stamped Details)

Extruded gothic-archway gateway with tangent-frame stamped carved bronze keystone (`RunePlate`) and iron rivets (`Rivet`), smart UV0 packing, and procedural `MaterialGraph` DAG synthesis (`Fbm3D` + `Voronoi3D` `F2MinusF1` + `ColorRamp` + `AoMask` + height-derived tangent normal map; `82.7 KB`, `512×512`).

![Medieval stone archway with procedural ashlar MaterialGraph PBR maps and stamped bronze keystone and rivets](trim_sheet_archway.png)

## 3. Exact Arrangement Boolean Stepped Flange & Semantic Callouts

Precision mechanical stepped mounting flange built via exact local-arrangement Booleans (`Union` base disk + stepped boss, `Difference` central through-bore and 4 concentric counterbored bolt-circle holes), dual anodized cobalt / machined steel PBR materials, and non-overlapping `$role` callout pins (`37.1 KB`, `512×512`).

![Exact arrangement Boolean stepped mounting flange with counterbored bolt circle and semantic callout pins](boolean_bracket_cad.png)

## 4. Compiled `ribstone_reach` Zone Terrain, Ruins & Scatter Overview

Declarative `ZoneManifest::ribstone_reach_sample()` compiled end-to-end via `mesh-world::compile_zone` into a checksummed `MOLDPAK1` containing carved road/foundation/terrace/hollow terrain, socket-snapped modular stone ruins, seeded pine/boulder/tuft biome scatter, `TrimeshBvh` physics, and Recast-style `NavMesh` (`72.4 KB`, `512×512`).

![Compiled Ribstone Reach zone overview showing carved terrain, modular stone archway ruins, boulders, and evergreen pine scatter](ribstone_zone_overview.png)

## 5. Procedural Foliage Grove, Leaf-Card Atlas & Road Exclusion (`v0.4.0`)

Pure-Rust procedural vegetation (`PineTree`, `GnarledOak`, `Deadwood`, `Shrub`, `GrassClump`) with Bishop-frame branching, procedural alpha-cutout leaf-card atlases + tangent normal maps, per-vertex `COLOR_0` wind weights (`trunk_sway`, `branch_flutter`, `leaf_phase`, `canopy_ao`), LOD1 + 3-plane billboard impostors, and deterministic Halton/Poisson biome scatter respecting road exclusion corridors (`448.6 KB`, `512×512`).

![Procedural foliage grove with evergreen pines, gnarled oak, deadwood snag, shrubs, grass tufts, and carved exclusion trail](foliage_grove.png)

---

## Live 20/20 Blind Novel-Brief Benchmark (`v0.2.0`)

Across 20 non-preset briefs spanning precision CAD, trim-sheet architecture, curved surface-detail weapons/shields, foliage, multi-part vehicles/mechs, mini-zones with clearance corridors, and rigged/animated characters ([full report](../../benchmarks/blind_novel_briefs/MOLD_TRIAL_REPORT.md), [JSON scorecard](../../benchmarks/blind_novel_briefs/results/mold_v02_trial_scorecard.json)):

- **Pass Rate:** **20/20 (100.0%)** against the independent zero-dependency binary `.glb` & perceptual grader ([`grade_glb.py`](../../benchmarks/blind_novel_briefs/grade_glb.py))
- **Total Wall-Clock (20 isolated `target/release/mold mcp --reference` sessions):** **24.72 s** (`1.24 s/asset` average across **295** MCP tool calls)
- **Verified Invariants:** 0 non-manifold edges, 0 boundary leaks on watertight briefs, clean UV0/UV1 tiles, valid embedded PBR PNGs, `0` cross-limb skinning bleed across `X=0`, clear navigation corridors, and perceptual silhouette/shading/proportion gates

## Verified `--release` & Apple M5 Pro Metal GPU Highlights

Measured on Apple M5 Pro (`CARGO_PROFILE_RELEASE_LTO=off`) with verified CPU-reference / Apple Metal parity across `mesh-gpu` WGSL pipelines (`modeling.wgsl`, `precise.wgsl` Knuth `TwoSum`, `sdf_grid.wgsl`, `bvh_ao_bake.wgsl`, `pbr_synth.wgsl`, `high_to_low_bake.wgsl`):

| Benchmark | Measured (`--release`, Apple M5 Pro) | Scope & Reproducible Command |
| --- | ---: | --- |
| Live 20-brief blind novel-brief MCP trial (295 calls + binary GLB grading) | **24.72 s** (`1.24 s/asset`) | **20/20 PASS**: `python3 benchmarks/blind_novel_briefs/run_mold_trial.py --binary target/release/mold` |
| 33-workflow MCP agent modeling suite (306 calls + PNG/GLB/STL/3MF/MOLDPAK1) | **3.41 s** (`5.68 s` cold) | **33/33 PASS** (`53` MCP tools): `python3 scripts/agent_modeling_benchmark.py --binary target/release/mold` |
| Exact arrangement Boolean — 12,480-tri curved sphere `Difference` / `Union` | **157.5 ms** / **225.9 ms** | `cargo test --locked --release -p mesh-model --test arrangement_booleans -- --nocapture` |
| Exact arrangement N-ary Boolean — 16-tool single-pass `Difference` | **197.1 ms** | 16 through-holes in 1 arrangement pass (`arrangement_booleans`, 8/8 PASS) |
| `MOLDPAK1` 5-asset biome build + checksummed decode (`510.0 KiB`, 13 PNGs) | **150.4 ms** build / **1.11 ms** decode | `0.08 µs` header · `22.3 µs` index · `58.3 µs` lazy asset: `cargo run --locked --release -p mold --example kiln_loader` |
| HTTP `Range` streaming + `TrimeshBvh` + `NavMesh` (`mold-runtime` standalone) | **311 B (0.11%)** header+index | `cargo run --locked --release -p mold-runtime --example kiln_range_streamer` |

---

## Concept-Art & Reference Lookdev Loop (`mold lookdev` & MCP `render_preview`)

Compare any candidate render or `.glb`/`.obj`/`.stl`/`.3mf` asset against a 2D concept-art or turnaround reference PNG to score bounding-box-normalized **Silhouette IoU**, **Proportion Similarity**, **Value Histogram Similarity**, and **Color Palette Alignment** (`0..=100`), while extracting deterministic linear/sRGB `ColorRamp` stops directly consumable by `MaterialGraph`:

```sh
# CLI: score a 3D asset or PNG render against 2D concept art and write a JSON report
mold lookdev path/to/asset.glb --reference path/to/concept.png --palette-k 5 --out-report lookdev_report.json
```

Inside `mold mcp`, pass `reference_png_path` and optional `extract_palette_colors` (`2..=12`) directly to `render_preview` to receive `lookdev_alignment`, `extracted_palette.color_ramp_stops`, `extracted_palette.material_graph_stops`, and actionable art-direction hints in a single round trip.

See the main [Documentation Guide](../README.md) for all modeling contracts, architecture guides, and runtime integration docs.
