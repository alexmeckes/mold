# Mold — an AI-first exact 3D modeling kernel in Rust

> **Guiding principles:** Read the [Mold Constitution](CONSTITUTION.md) for our mission, non-negotiable invariants, agent-first principles, non-goals, and pre-merge alignment gate.

**Mold** is an owned, `#![forbid(unsafe_code)]`, zero-third-party-kernel 3D modeling stack built for AI agents and automated CAD/game-asset pipelines: exact arithmetic predicates and solid Booleans, typed operations, semantic selections, editable construction programs, atomic preview/commit transactions, native MCP integration, and a live zero-disk-I/O WebGL viewport. Rust owns the geometry algorithms and document system; WGSL runs GPU computation with bit-exact CPU reference parity. Blender and external geometry kernels are not runtime dependencies.

### Performance Highlights (Verified `--release`, 100% Bit-Exact CPU ↔ GPU Parity)

| Benchmark | Latency | Notes |
| --- | ---: | --- |
| 15-part end-to-end agent modeling suite (74 MCP calls + PNG/GLB/OBJ/binary) | **0.42 s** | 15/15 PASS (`~150 ms` compute excluding 15 process launches); `scripts/agent_modeling_benchmark.py` now covers a **34/34** suite (50 MCP tools) adding Phase 34 game locomotion & combat motion library (8 new `AnimationPreset`s: `run_cycle`, `jump_land`, `crouch_idle`, `dodge_roll`, `sword_slash`, `bow_draw`, `hit_react`, `death_collapse`), cross-proportion & cross-tier skeletal clip retargeting (`retarget_clip` / `RetargetOptions` / `RetargetReport`), and zero-allocation Kiln `CharacterAnimator` 2D locomotion blendspaces (`BlendSpace2DSample`), masked upper-body overlays (`play_overlay_clip`), and live 4-bone head/neck/eye look-at (`LookAtConfig` / `apply_look_at` — `43.75 µs/frame` full-stack with spring chain & terrain IK), alongside Phase 33 quad-dominant organic retopology (`quad_retopo`: `71.5%` quads in `16 ms` with symmetry & automatic skin re-transfer), 2-draw-call unified skinned character composition (`compose_character`: `51 ms` packing opaque parts into 1 PBR atlas + 1 alpha-cutout hair slot, GLB 2.0 + `flags=3` `MOLDPAK1`), zero-alloc spring-bone secondary motion & clip baking (`bake_spring_chain` / `SpringChainConfig` / `bake_spring_chain_to_clip`), Kiln `WorldStreamer` (`0.09 µs/sample` 2D uniform-grid terrain height + lazy `.moldpack` streaming + LOD selection), and Deep Performance Pass #4 (**2.28×** bit-exact speedup on `build_character_base`), alongside Phase 32 multi-zone 3D-space character PBR painting (`FrontierRanger`, `ArmoredKnight`, `StylizedHero`, `TimberWolf`, `Custom` — single-draw-call 4-PNG set with painted eyes/brows/lips/cloth/leather/metal/fur), 22-bone `HeroBiped` rigging, non-invalidating post-rig attribute edits (`unwrap_and_pack_uvs`, `set_auto_smooth`, `assign_material`, `synthesize_material`, `bake_pbr_maps`), and zero-allocation `mold::runtime::CharacterAnimator` (C¹ crossfade + 2D blendspace + masked overlay + head/eye look-at + 2-bone foot IK + spring bone chains + socket matrices + synchronized ragdoll capsules), Phase 31 parametric organic SDF character bases (`build_character_base`: `heroic`/`stylized`/`athletic`/`stout`/`quadruped` in A-pose or T-pose with semantic anatomical `$role` selections & sockets), smooth-blended implicit SDF sculpting (`sdf_sculpt`), zero-poke-through garment shell extraction with automatic weight transfer (`extract_garment_shell`), 2×2 `expression_sheet` & `pose_sheet` + posed/morphed `render_preview` (`clip_name`, `clip_time`, `morph_weights`), and extended streaming `MOLDPAK1` (`MOLDPAK_FLAG_EXTENDED_SKIN` with ragdoll capsules & bone-local attachment sockets via `export_skinned_moldpack`), auto-published `$top`/`$side` primitive cardinal roles, PBR/UV/LOD (with localized exact QEM simplification), world-building (including seam-matched `N × M` streaming `tiled_heightfield` terrains, grid-snapping 7-piece 1-draw-call `modular_kit` level kits, spline road/river/plateau terrain carving with `COLOR_0` vertex color splatting, catenary cables/chains, and alpha-cutout RGBA PNG foliage cards), streaming indexed `MOLDPAK1` binary asset/assembly/scene packs (`export_moldpack`, `assemble_parts`/`build_scene` `export_moldpack_path`) & PBR/decal/alpha-cutout/`COLOR_0`/assembly/scene/4-panel `character_turnaround` software `render_preview` (`source="active"|"assembly"|"scene"`, `shading="material"` / `"vcolor"`), sculpting, assemblies (with flush `gap=0.0` single-draw-call texture atlas baking), rotated-primitive exact Booleans, full lossless OBJ/STL/3MF/GLB import (including `.glb` skins, morph targets, animation clips, embedded PNG textures & crossed-card double-sided `MASK` foliage roundtrip), watertight repair & sliver-safe isotropic surface remeshing (`remesh_mesh`), Phase 30 character modeling toolkit (symmetry `mirror_weld`, body→garment weight transfer, rigid bone attach, L/R weight & morph mirroring, 7 facial morph presets, 9-style surface-snapped alpha-card & stylized-clump hair/beard/eyebrows/fur generator, quantitative `character_audit`, and 4-panel `character_turnaround` critique sheets), automatic rigging/skinning/morph targets/procedural animation clips/ragdoll capsule fitting/SLERP clip blending/root-motion extraction/2-bone IK with skinned `.glb` export, instanced multi-asset scene/scatter with deduplicated `.glb` & `.moldpack` export, and procedural PBR texture synthesis with 3D-projected decals embedded in `.glb` export |
| Phase 34 motion library, retargeting & Kiln runtime (`retarget_clip` / `BlendSpace2D` + overlay + `look_at` + spring + IK) | **43.75 µs/frame** | 8 new game locomotion/combat `AnimationPreset`s (`run_cycle`, `jump_land`, `crouch_idle`, `dodge_roll`, `sword_slash`, `bow_draw`, `hit_react`, `death_collapse`), cross-proportion/cross-tier `retarget_clip` (`Heroic` → `1.40 m` `Stout`, `22b` → `13b`), zero-alloc `BlendSpace2D` + masked upper-body overlay + live 4-bone head/eye `look_at`, **34/34** benchmark across **50** MCP tools |
| Phase 33 organic character & Kiln runtime (`quad_retopo` / `compose_character` / `WorldStreamer` / `build_character_base`) | **16 ms / 51 ms / 0.09 µs** | `71.5%` quads (`quad_retopo`), 4-part → 2-draw-call skinned GLB+`MOLDPAK1` (`compose_character`), `0.09 µs/sample` terrain height + lazy streaming (`WorldStreamer`), **2.28×** bit-exact speedup on `build_character_base` (Deep Performance Pass #4) |
| Exact solid Booleans (`box − 24-seg cyl ∪ box`) | **17.25 ms** | Exact rational/i128 BSP + `0` self-intersections |
| 4-hole drilled flange (`boolean_op` + `bevel_edges` all) | **26.2 ms** | Single-pass batched difference (`9.05 ms`) + chamfer (`17.15 ms`) |
| 4-view `quad_sheet` PNG (256px, 2× SSAA + 8-dir SSAO + callouts) | **4.48 ms** | Pure-Rust multi-threaded software rasterizer (`13.21 ms` at 512px) |
| Streaming `get_mesh` JSONL (2,048 faces / 4,096 tris) | **1.98 ms** | Zero-DOM byte-exact serializer |
| `GEOMBIN1` deduplicated binary checkpoints | **5.4× faster** | `5.83 MB` vs `32.84 MB` JSON on multi-revision history |
| Exact multi-part assembly clearance (`assemble_parts`, 480-tri base + lid + boss) | **22.1 ms** | Dual-BVH best-first + certified `f64`/`i128` + `BigInt` fallback (**9.7× faster** than 214.5 ms, bit-exact) |
| Skinned character clip validation & `.glb` export (3,072-tri SubD-4 biped + morph) | **21.8 ms / 28.2 ms** | Shared `DeformContext` + parallel clip/morph verification (**11.1× / 13.0× faster**, bit-exact) |
| High-poly exact QEM LODs (2,208-tri sphere `0.5 → 0.25`) & smart UV unwrap (3,072-tri) | **220.6 ms / 34.7 ms** | Uniform 3D `SpatialGrid` + stack 2D UV overlap grid (**3.1× / 3.0× faster**, bit-exact) |
| 512px procedural PBR synthesis + snow top-coat (4 embedded PNGs) | **173.5 ms** | Batched 5-point noise/Voronoi + frontier dilation + 4-thread PNG encode (**1.75× faster**, bit-exact) |
| Zero-parse `MOLDPAK1` biome pack load (`examples/kiln_loader.rs`: 5 assets, 13 PNGs, 3 LODs, `COLOR_0`, 13-bone skin + 2 morphs + 2 clips, 12-instance scene, `509.8 KiB`) | **0.996 ms** | Pure little-endian `MoldPack::from_bytes` decode + FNV-1a64 integrity verification (`160.24 ms` full procedural build + pack) |
| Blind Head-to-Head #4 vs. Blender 4.0.2 (3-GLB Relic & Guardian Pack: rigged+morphed+2-clip character, 256px snow PBR+LOD+`UCX_` monolith, remeshed Boolean bracket) | **0.382 s** (`0.293 s` warm) | **11.6× faster** wall-clock (**7.5×** warm) than Blender 4.0.2 (`4.444 s` / `2.205 s`), **2.74× shorter** script (`240` vs `658` LOC), **3/3 PASS** independent glTF 2.0 grading |
| Blind Head-to-Head #5 vs. Blender 4.0.2 (5-GLB Playable Primitive Biome Pack: carved river `COLOR_0` terrain, alpha-cutout `MASK` fern cards, catenary chain, 1-draw-call 512px PBR atlas pedestal, rigged+3-morph+3-clip Guardian) | **1.229 s** (`0.904 s` warm) | **3.13× faster** wall-clock (**1.60×** warm) than Blender 4.0.2 (`3.844 s` / `1.447 s`) while generating 2.1× more PBR textures (`17` vs `8` PNGs), **3.49× shorter** script (`340` vs `1,186` LOC), **5/5 PASS** independent glTF 2.0 grading |
| Blind Head-to-Head #6 vs. Blender 4.0.2 (7-asset Organic Character & World Vertical Slice: 22-bone `HeroBiped` hero with multi-zone PBR paint + morphs + clips + ragdoll, zero-poke-through tunic, surface-snapped hair, rigid helmet, `TimberWolf` quadruped, tiled terrain & modular ruins) | **19.4× faster** | **7/7 PASS** independent glTF 2.0 grading, **19.4× faster** wall-clock and **4.78× shorter** script than Blender 4.0.2 |

For a first editable part, use the [Python housing builder](sdk/python/intent.md).
It turns a box, a wall thickness, corner radii and a hole pattern into one
native program. [Test alternative dimensions](sdk/python/advice.md#test-alternative-dimensions-on-a-live-program)
and [compare the preview](sdk/python/visual-review.md) before committing.
For assemblies, [attach parts to named faces](sdk/python/layouts.md#center-and-attach-parts).
For indexed geometry, [build a box, prism or loft with named dimensions](sdk/python/editable.md).
For saved parts, [inspect their controls and revise several files at once](sdk/python/edit-files.md)
with `mesh.describe_edits()` and `mesh.edit_files()`.
Use `mesh.help_surface()` for examples. To [edit the same vertices across revisions](sdk/python/surface-edit.md),
name them on the first move with `doc.surface().vertices(..., remember="rim")`.

**Current focus: geometric fidelity and mesh quality.** Use
[explicit quality limits](sdk/python/mesh-quality.md) to assess triangle shape
and sampled surface fidelity. [LOD fidelity controls](docs/lod-fidelity.md) add
normal/UV controls and optional whole-surface quality guards during reduction.
[Count-preserving triangle repair](docs/triangle-quality-repair.md) improves
planar triangle pairs through guarded edge flips without moving vertices.
[Bounded source repair](docs/quality-repair.md) handles initially failing shape
quality and reports success separately from its triangle floor. The
[quality-gated LOD pipeline](docs/quality-lod-pipeline.md) combines repair and reduction
with Rust acceptance checks against the original mesh. Opt-in `triangle_repair`
tries count-preserving flips before collapse repair, including during GLB export.
[Quality-gated GLB export](docs/quality-lod-export.md) writes an accepted LOD
directly to a new game-asset file after checking encoded geometry, exact corner
attributes, tangent frames and PBR material settings. Explicit `texture_files`
embeds bounded PNGs and verifies their exact bytes before publication.
`verify_quality_lod_export` checks an existing file against the same source,
quality policy and explicit texture inputs without rewriting it. [Plane-capped profiles](sdk/python/plane-capped-profiles.md)
offer an opt-in quality triangulation policy that preserves authored vertices.
The read-only [UV quality assessment](docs/uv-quality.md) applies explicit stretch,
texel-density, overlap and atlas limits to named faces, with bounded defect witnesses.
Pass a prepared edit's token to assess its candidate before committing it.
Use [planar UV straightening](docs/uv-quality.md#straighten-a-planar-uv-patch) to set a panel’s texel density and texture direction while pinning an existing UV corner.
To carry a texture across support loops on a cuff, [unfold a multi-row quad band](docs/uv-quality.md#unfold-a-developable-uv-strip) at a chosen seam and texel density.
Supply the same policy as `options.uv_quality` during [GLB export or saved-file verification](docs/quality-lod-export.md) to require acceptance across the final LOD.
Use the [protected-attribute guard](sdk/python/attribute-preservation.md) before
committing a prepared edit, and inspect the [two-asset visual review](artifacts/attribute-quality/README.md)
for the distinction between preserved attributes and finished surface quality.
The [overnight modeling benchmarks](benchmarks/overnight-modeling-2026-12-05/README.md) cover mounting plates, editable assemblies, spatial queries and exact profile construction. Earlier measurements are in the [runtime guide](docs/deep-runtime-performance.md).

Start with the reference session below, then
use the [agent guide](docs/agent-guide.md) to choose an API, select geometry and
recover edits. For assets with multiple parts, [prepare and commit an edit](docs/local-parts.md#prepare-and-commit-an-edit)
to publish the geometry you inspected. The [documentation index](docs/README.md)
organizes feature contracts; [current status](docs/current-status.md) separates
accepted workflows from open fidelity and precision gaps.

## Start here

Install [Rust through rustup](https://rustup.rs/). The checkout pins **Rust 1.98.1**
with rustfmt and Clippy; use the committed `Cargo.lock`. Run from the repository root.

```sh
cargo build --locked --release -p mesh-cli
target/release/mold run --reference < docs/examples/modeling.jsonl
```

(`target/release/mesh-cli` is built as a backwards-compatible binary alias alongside `target/release/mold`.)

### Native MCP server & Python SDK

For direct LLM / agent integration, `mold mcp` starts a zero-dependency stdio JSON-RPC 2.0
MCP server exposing **50 curated tools** — including **33 flat modeling, isotropic remeshing, procedural PBR material synthesis, import/repair, rigging/skinning, game-asset, sculpting, world-building, scene-scatter & assembly verbs**
(`select_geometry`, `extrude_faces`, `inset_faces` with optional chained `depth` pocket/boss,
`bevel_edges` supporting holed/drilled solids, single-pass batched and rotated-primitive hardened `boolean_op(tools=[...])`,
`sketch_extrude` with holes, `revolve_profile`, `loft_sections`, `sweep_profile`, `shell_solid`,
`plane_cut`, `transform_or_pattern` (including symmetry `mode="mirror_weld"` with automatic center-seam welding and interior cap removal), `subdivide_or_smooth`, `deform_mesh`, `set_auto_smooth`,
`assign_material`, `synthesize_material` with multi-core `std::thread::scope` parallel synthesis across 6 zero-dep procedural PBR presets (`painted_metal`,
`brushed_metal`, `weathered_stone`, `wood_grain`, `concrete`, `scifi_panel`) plus 5 multi-zone 3D-space character PBR painting presets (`character_preset`: `frontier_ranger`, `armored_knight`, `stylized_hero`, `timber_wolf`, `custom` — single-draw-call 4-PNG set with painted eyes/brows/lips/cloth/leather/metal/fur), optional directional `top_coat` layering (`snow`, `moss`, `dust`, `rust_streaks`), and 3D-projected PBR `decals` (`bolt_ring`, `vent_grille`, `warning_stripe`, `crack_impact`, `scorch_mark`, `carved_rune`, `panel_seam`) outputting embedded
albedo, glTF metallic-roughness, tangent-space normal, and AO PNGs (with non-invalidating post-rig attribute preservation across `unwrap_and_pack_uvs`, `set_auto_smooth`, `assign_material`, `synthesize_material`, and `bake_pbr_maps`), `unwrap_and_pack_uvs`,
`bake_pbr_maps` with multi-core `std::thread::scope` parallel high-poly → low-poly tangent-space
normal & AO baking plus per-corner `COLOR_0` vertex color baking (`ambient_occlusion`, `curvature`, `terrain_splat`, `packed_utility`), `generate_lods` (using localized exact QEM vertex-pair contraction for faster
high-poly simplification), `build_collision_hull`, `sculpt_stroke`, `sculpt_noise`,
`reshape_arap`, `build_architecture` (including gravity-sagging `catenary_cable` tubes & interlocking chains and grid-snapping 7-piece 1-draw-call `modular_kit` level kits with shared trim-sheet PBR textures, indexed `MOLDPAK1`, and 1-draw-call `.glb` export), `build_foliage` (including alpha-cutout `foliage_cards` with embedded RGBA PNG + `MASK` double-sided material), `build_terrain` (including seam-matched `N × M` streaming `tiled_heightfield` chunks with continuous border normals/`COLOR_0`/LODs/colliders/indexed `MOLDPAK1` export and spline `carve_path` road/river/plateau carving with optional `COLOR_0` terrain splat painting), `build_scene` for
instanced multi-asset worlds with heightfield grounding, Bridson Poisson-disk slope/height/exclusion
scatter, and deduplicated instanced `.glb` & indexed `MOLDPAK1` export (`export_moldpack_path`), `assemble_parts` for
multi-part mating (including flush `gap=0.0`), exact clearance audits, multi-node `.glb`/`.3mf`/indexed `MOLDPAK1` export (`export_moldpack_path`), and flush-safe single-draw-call texture-atlased `.glb` baking (`export_atlas_glb_path`), `import_mesh` for
OBJ, binary/ASCII STL, stored & DEFLATE-compressed 3MF (PrusaSlicer, Bambu Studio, Blender), and
lossless glTF 2.0 `.glb` roundtrip ingestion (full 4-format `OBJ / STL / 3MF / GLB` roundtrip
preserving PBR materials, embedded PNG textures, skeletal skins, animation clips, morph targets,
and auto-allowed double-sided `MASK` crossed-card foliage GLBs)
with automatic watertight repair, `repair_mesh` for vertex welding, degenerate/duplicate face
removal, consistent outward winding orientation, and planar hole capping with dry-run & undo
support, `remesh_mesh` for deterministic sliver-safe Botsch-Kobbelt isotropic surface remeshing (edge split,
collapse, valence-6 flip, tangential smoothing & surface re-projection with sharp feature-crease
preservation and undo/redo),
and `rig_and_skin` for parametric organic SDF character base generation (`action="build_character_base"`: `heroic`/`stylized`/`athletic`/`stout`/`quadruped` in A-pose or T-pose with semantic `$head`/`$torso`/`$pelvis`/`$arm_*`/`$leg_*` face roles & sockets), quad-dominant organic retopology (`action="quad_retopo"` with X-symmetry coupling and automatic skin re-transfer), 2-draw-call unified multi-part skinned character composition (`action="compose_character"` packing opaque parts into 1 PBR atlas + 1 alpha-cutout hair slot with GLB 2.0 & `flags=3` `MOLDPAK1` export), secondary-motion spring-bone clip baking (`action="bake_spring_chain"`), smooth-blended implicit SDF sculpting (`action="sdf_sculpt"`), zero-poke-through garment shell extraction with automatic body weight transfer (`action="extract_garment_shell"`), bone-local attachment sockets (`action="add_socket"`), automatic Laplacian bone weighting with `biped`/`hero_biped` (22-bone hero skeleton)/`spine_chain`/`hinge`
presets or custom skeletons, weight smoothing, body→garment weight transfer (`action="transfer_weights"`),
rigid armor/helmet bone attachment (`action="attach_rigid"`), L/R skin-weight & morph mirroring
(`action="mirror_weights"`, `action="mirror_morph"`), 9-style surface-snapped alpha-cutout card &
watertight stylized-clump hair/beard/eyebrows/fur generation (`action="add_hair"`), pose/morph deformation
validation, authored STEP and procedural animation clips (`AnimationPreset`: `idle_breathe`,
`walk_cycle`, `wind_sway`, `hinge_swing`, `attack_swing`, plus Phase 34 locomotion/combat presets `run_cycle`, `jump_land`, `crouch_idle`, `dodge_roll`, `sword_slash`, `bow_draw`, `hit_react`, `death_collapse`), cross-proportion/cross-tier clip retargeting (`action="retarget_clip"`), procedural (including 7 facial presets:
`blink_l`, `blink_r`, `smile`, `snarl`, `shock`, `mouth_open`, `cheek_puff`) or sparse morph targets / blend
shapes (`MorphPreset`, `action="add_morph_target"`), per-bone ragdoll/hitbox capsule fitting (`action="fit_ragdoll"`),
continuous SLERP clip blending (`action="blend_clips"`), root-motion extraction (`action="extract_root_motion"`),
exact analytic 2-bone IK (`action="solve_two_bone_ik"`), glTF 2.0 `skins` + `JOINTS_0`/`WEIGHTS_0` + `targets` + animated
`weights` skinned `.glb` export, and extended streaming `MOLDPAK1` character export (`action="export_skinned_moldpack"` with ragdoll capsules & attachment sockets)), plus `discover_operations`,
`describe_tool_contract`, `inspect_scene`, `measure_geometry`, `check_quality` (including `mode="character_audit"` for Z=0 grounding, X=0 symmetry, watertightness, skin-weight coverage, and clip stress auditing), `build_primitive`
(auto-publishing `$top`/`$bottom`/`$front`/`$back`/`$right`/`$left` on boxes and `$top`/`$bottom`/`$side` on cylinders/cones),
`apply_operations`, `prepare_edit`, `commit_edit`, `discard_edit`, `undo_redo` (with instant `action="reset"` for multi-asset sessions without server restart),
`define_or_edit_program`, `manage_asset_or_precise` (with `auto_bake` and `quantize_to_standard`),
`render_preview` (`source="active"|"assembly"|"scene"`, CAD-grade 2× SSAA + SSAO cavity shading, perspective/orthographic cameras,
coral cross-section `section_plane` cutaways, margin-routed semantic role callout pins, 2×2 quad
sheets, 4-panel `view="character_turnaround"` critique sheets with FRONT/SIDE/BACK/3/4 HEAD + 8-head ruler & X=0 centerline, 2×2 `view="expression_sheet"` & `view="pose_sheet"` character critique sheets, posed/morphed preview via `clip_name`/`clip_time`/`morph_weights`, `lod_level` inspection, and `clay`/`normals`/`material`/`vcolor` shading — including
embedded PBR albedo/metallic-roughness/normal/AO PNG texture sampling, 3D-projected decals,
alpha-cutout `AlphaMode::Mask` foliage cards, and `COLOR_0` vertex colors), `explore_variants`
(one-call parallel variant grids with flat `steps` and commit-ready tokens), `export_mesh`
(engine-ready bundled `.glb` with deduplicated PBR materials, MikkTSpace tangents, named LODs,
and `UCX_` collision hulls, zero-parse streaming indexed `MOLDPAK1` `.moldpack` binary asset packs via
`action="export_moldpack"`, binary/ASCII `.stl` and `.3mf` manufacturing exports, plus
deduplicated `GEOMBIN1` binary checkpoints), and `kernel_raw` —
plus 5 live session resources, standalone `mold preview <file.moldpack|.glb>` interactive pack/asset
inspection, and optional `--live-preview PATH` auto-refreshing HTML viewport or
`--live-port PORT` zero-dependency camera-preserving HTTP/SSE live WebGL server:

```sh
target/release/mold mcp --reference --live-port 8765
target/release/mold preview artifacts/local/primitive_biome.moldpack
```

**Mold • Studio 3.0 (`--live-port`):** streams edits over zero-disk-I/O HTTP/SSE while
preserving camera orbit and adds interactive Studio controls — a GPU section-plane cutaway
(X/Y/Z axis + slider), live LOD switcher (`LOD0..LODn`), `UCX_*` collider wireframe overlay,
real-time WebGL 2 GPU linear-blend mesh skinning (`GPU Skinning` / `#skin-deform`) with skeleton
overlay (`Bones` toggle + live Play/Pause clip playback via `clip_tracks` + `skin_matrices`),
interactive live morph target sliders (`#morph-panel`) with animated clip weight playback,
synthesized PBR texture swatches, live albedo preview & solo
PBR/diagnostic channel inspection (`Lit PBR`, `Albedo`, `Roughness`, `Metallic`, `Normal`, `AO`,
`Vertex Color` for `COLOR_0`, and `UV Checker`) from `embedded_textures` & `corner_colors`,
selectable Studio IBL lighting presets (`Studio`, `Outdoor Sun`, `Dusk Rim`), PBR metallic/roughness & emissive shading,
click-to-copy `$role` semantic face tags, and a live revision timeline scrubber (`/revisions.json`,
`/snapshot/{seq}.json`, and live-lock).

See [docs/mcp-setup.md](docs/mcp-setup.md) or run `python scripts/install_mcp.py --live-port 8765`
for Antigravity, Claude Desktop, Cursor, and VS Code configs.

For Python workflows, install the packaged SDK (zero core third-party dependencies):

```sh
pip install -e sdk/python
```

Use `import mold` (or `import geometry_kernel`) for the curated namespace (`transport`, `modeling`, `edits`,
`checks`, `drawings`, `review`), or `import mesh` for backward-compatible flat imports.
Query `{"command":"capabilities","detail":"core_v2"}` for the 37-operation canonical core
vocabulary and domain-pack index.

`run` consumes one JSON request per line and returns one JSON response per line.
`--reference` explicitly chooses CPU diagnostic execution. Without it, commands use
GPU execution and require a compatible compute adapter. Retained GPU checks validate
bit-exact CPU-reference parity on **Apple M5 Pro / Metal** and **Windows / NVIDIA GeForce RTX 3060 Ti / Vulkan**.

For a demo with an editable checkpoint, OBJ, report and standalone HTML viewer,
choose a fresh directory under ignored `artifacts/local/`:

```sh
cargo run --locked --release -p mesh-cli -- demo --reference --out artifacts/local/my-demo
```

Open `artifacts/local/my-demo/viewer.html` in a WebGL 2 browser. **Material**
uses supplied base color, metallic and roughness under studio lighting and can
display an [embedded PNG on the authored UVs](docs/agent-guide.md#inspect-a-rendered-material).
Use **UV checker** to see where a texture stretches or changes scale at a seam.
Use **Clay** to inspect bevels and **Normals** to see the authored surface
directions (X, Y and Z map to red, green and blue). **Topology** shows logical
mesh edges. Click a face or assembly instance and choose **Frame selection** to
orbit that detail. Shift-drag to pan and use **Fit** to frame the whole model.
The standalone file works offline. See the [viewer interaction benchmark](docs/viewer-performance.md)
for measured picking and orbit costs. The demo report names the geometry executor.
Omit `--reference` for GPU execution. Session exports require existing parent
directories; `demo --out` creates its directory.

## Embed Mold in Rust (`crates/mold`)

Rust game engines (such as **Kiln**) and CAD/3D-printing pipelines can embed Mold directly via the
`mold` library crate (`crates/mold`) to author procedural game assets with multi-core
`std::thread::scope` parallel PBR baking and zero-dependency procedural PBR texture synthesis
(`Model::synthesize_material` with optional directional `top_coat` layering — `snow`, `moss`,
`dust`, `rust_streaks` — and 3D-projected PBR decals via `DecalKind`/`DecalSpec` for albedo + glTF metallic-roughness +
tangent normal + AO PNGs), procedural `COLOR_0` vertex color baking (`Model::bake_vertex_colors`),
spline terrain path carving (`Model::carve_terrain_path`), seam-matched `N × M` streaming tiled terrain (`build_tiled_terrain`), grid-snapping 7-piece 1-draw-call modular level kits (`build_modular_kit`), gravity-sagging catenary cables/chains (`Model::catenary_cable`),
and alpha-cutout RGBA PNG foliage cards (`Model::foliage_cards`), character authoring, painting, rigging & zero-alloc runtime animation
(`Model::character_base`, `Model::quad_retopo` / `quad_retopo_mesh`, `compose_skinned_character`, `Model::synthesize_character_pbr` across `FrontierRanger`/`ArmoredKnight`/`StylizedHero`/`TimberWolf`/`Custom`, `Model::sdf_sculpt`, `Model::extract_garment_shell`, `Model::deform_for_preview`, `Model::mirror_weld`, `Model::character_hair` across 9 hair/beard/eyebrow/fur styles in `AlphaCards` or
watertight `StylizedClumps`, `Model::auto_rig` / `RigPreset::HeroBiped` 22-bone skeleton, `Model::transfer_skin_weights_from`,
`Model::attach_rigid_to_bone`, `Model::mirror_skin_weights`, `Model::mirror_morph_target`,
`Model::audit_character`, `Model::add_procedural_clip` with `AnimationPreset`, `Model::blend_clips`,
`Model::extract_root_motion`, `Model::fit_ragdoll`, `solve_two_bone_ik`,
`Model::add_procedural_morph_target` with 7 facial `MorphPreset` expressions,
`Model::add_morph_target_from_mesh` / `morph_target_from_meshes`,
`Model::to_skinned_glb_bytes`, `MoldPackBuilder::add_skinned_asset_extended` / `to_bytes_indexed`, `mold::SkinnedEngineAsset` + `mold::EngineMorphTarget`, cross-proportion/cross-tier `mold::runtime::retarget_clip` (`RetargetOptions`, `RetargetReport`), zero-allocation `mold::runtime::CharacterAnimator` with `animator_from_moldpack_asset` / `animator_from_moldpack_file` + `BlendSpace2DSample` + masked upper-body overlays + `LookAtConfig`/`LookAtResult` live head/eye look-at + `SpringChainConfig` / `bake_spring_chain_to_clip` for smooth crossfades, 2D locomotion blending, secondary spring-bone motion, analytic 2-bone foot IK, bone/socket world matrices, and synchronized ragdoll world capsules, and Kiln `mold::runtime::WorldStreamer` / `world_streamer_from_moldpack_file` for lazy `.moldpack` streaming, distance LOD selection, and `0.09 µs/sample` 2D uniform-grid terrain height queries),
instanced multi-asset worlds (`mold::Scene` with heightfield grounding, Bridson Poisson-disk
slope/height/exclusion scatter, `mold::EngineScene`, and deduplicated instanced `.glb` export), and
multi-part assemblies (`Model` and `mold::Assembly` with part mating, exact clearance audits, and single-draw-call `Assembly::bake_atlas`/`write_atlas_glb` texture atlas baking) or
ingest, repair, and isotropically remesh external or authored meshes in-process across the full
4-format `OBJ / STL / 3MF / GLB` roundtrip (`Model::import_bytes`/`import_file`, `Model::from_obj_*`,
`Model::from_stl_*`, stored & DEFLATE-compressed `Model::from_3mf_*` supporting PrusaSlicer, Bambu
Studio, and Blender, `Model::from_glb_*` preserving PBR materials, embedded PNG textures, skeletal
skins, animation clips, and morph targets, `Model::repair` for welding, degenerate/duplicate cleanup,
outward winding, and hole capping, and `Model::remesh` / `Model::remesh_with_report` for uniform
feature-preserving isotropic surface remeshing), consuming either **zero-parse GPU-ready buffers** (`EngineAsset` with per-LOD
`EngineMesh` vertex/normal/UV/tangent/`COLOR_0` color/index arrays, `PbrMaterial` definitions, and `ColliderMesh` hulls,
`SkinnedEngineAsset` with bone hierarchies, vertex weights, dense `EngineMorphTarget` deltas, and
animation clips, or `EngineScene`
with deduplicated prototype meshes and per-instance transforms), zero-parse little-endian streaming
indexed `MOLDPAK1` binary asset & scene packs (`MoldPackBuilder`, `MoldPack`, `MoldPackIndex`,
`PackEntryRef`, `MOLDPAK_FLAG_INDEXED`, `read_moldpack`, `inspect_moldpack`,
`inspect_moldpack_index`, `load_moldpack_asset`, `load_moldpack_scene` with FNV-1a64 payload
checksum verification and zero-decode lazy asset streaming), bundled glTF 2.0
`.glb` / skinned `.glb` / instanced scene `.glb` bytes, or binary/ASCII `.stl` and `.3mf` manufacturing exports:

```toml
# Cargo.toml
[dependencies]
mold = { path = "../mold/crates/mold" }
```

```rust
use mold::{ColliderMesh, EngineAsset, EngineMesh, Model, PbrMaterial};

fn build_crate_asset() -> mold::Result<EngineAsset> {
    let mut model = Model::new();
    model
        .sketch_extrude_rounded_rect([1.2, 0.8], 0.08, 4, 0.7, "crate")?
        .bevel_edges("$crate.edges.top_outer", 0.04, 1)?
        .assign_material(
            "all",
            PbrMaterial::new("armor_steel")
                .base_color([0.22, 0.26, 0.30, 1.0])
                .metallic(0.85)
                .roughness(0.35),
        )?
        .select_normal("top_faces", [0.0, 0.0, 1.0], 0.9)?
        .assign_material(
            "$top_faces",
            PbrMaterial::new("beacon_trim")
                .base_color([0.10, 0.75, 0.95, 1.0])
                .emissive([0.15, 0.75, 1.0]),
        )?
        .unwrap_and_pack_uvs_smart()?
        .generate_lods(&[0.6, 0.35])?
        .build_convex_collider("crate")?;

    // Path A: Zero-parse GPU vertex/normal/UV/tangent/index buffers + colliders for direct upload (e.g. Kiln).
    let asset: EngineAsset = model.to_engine_asset("sci_fi_crate")?;
    let _lod0: &EngineMesh = &asset.lods[0];
    let _hull: &ColliderMesh = &asset.colliders[0];

    // Path B: Bundled glTF 2.0 .glb bytes (or write directly to disk).
    let _glb_bytes: Vec<u8> = model.to_glb_bytes("sci_fi_crate")?;
    // model.write_glb("sci_fi_crate", "artifacts/local/sci_fi_crate.glb")?;

    Ok(asset)
}
```

Run the end-to-end **Kiln / Primitive** zero-parse examples — the biome showcase (256×256 procedural PBR crate + convex hull, 4-bone rigged animated totem, and 38-instance 30×30 biome scene in **`180.4 ms`** release), the GLB asset pack demo (rigged+morphed+2-clip `guardian.glb`, decaled+snow+LOD+`UCX_` `rune_monolith.glb`, single-draw-call 3-part `relic_pedestal_atlas.glb`, and `manifest.json`), the zero-parse `MOLDPAK1` runtime loader demo (5 biome assets + instanced `EngineScene` packed into one `.moldpack` binary with timed header inspection and checksum-verified buffer decode), the Phase 29 streaming world & character physics demo (2×2 river-carved tiled terrain + 7-piece 1-draw-call modular ruin kit + 13-capsule ragdoll + SLERP clip blending + analytic 2-bone foot-grounding IK, backed by Deep Perf Pass #3 bit-exact optimizations), or the Phase 30 character authoring demo (half-torso `mirror_weld`, biped rig + facial morphs + L/R mirroring, tunic weight transfer, rigid helmet attachment, surface-snapped alpha-card hair & stylized beard clumps, and quantitative `audit_character`), or the Phase 34 **Primitive** vertical-slice compiler & **Kiln** zero-allocation runtime harness (`primitive_slice_pack`: 2×2 tiled terrain + 7-piece modular ruin kit + 22-bone `HeroBiped` `FrontierRanger`-painted hero with 3 morphs/4 clips (`idle_breathe`, `walk_cycle`, `run_cycle`, `sword_slash`)/22 ragdoll capsules/6 sockets + tunic/hair/helmet + 2-draw-call composed hero + `TimberWolf` quadruped + `1.40 m` `Stout` ally `stout_scout` with cross-proportion retargeted clips packed into one indexed `flags=3` `.moldpack` and stepped for 1,000 frames of 3-sample `BlendSpace2D` + masked upper-body `sword_slash` overlay + live 4-bone `apply_look_at` + spring chain + terrain-sampled 2-bone foot IK at `43.75 µs/frame`):

```sh
cargo run --locked --release -p mold --example primitive_biome -- artifacts/local/primitive_biome
cargo run --locked --release -p mold --example primitive_pack -- artifacts/local/primitive_pack
cargo run --locked --release -p mold --example kiln_loader -- artifacts/local/primitive_biome.moldpack
cargo run --locked --release -p mold --example kiln_world_demo -- artifacts/local/kiln_world_demo
cargo run --locked --release -p mold --example kiln_character_demo -- artifacts/local/kiln_character_demo
cargo run --locked --release -p mold --example primitive_slice_pack -- artifacts/local/primitive_slice_pack
```

## Model from Python

Production export checks and measurement gates run in Rust; Python supplies
caller-authored expectations and file orchestration. The [verification boundary](docs/rust-geometry-checks.md)
exposes the same checks through JSONL and a CPU-only standalone command.

Use the standard-library [Python SDK](sdk/python/README.md) to drive the same
kernel. Choose the model source according to the edit you expect to make.

| Source you want to edit | Interface |
| --- | --- |
| Rounded character or helmet cage with directional quad patches | [Quad sphere with editable axis radii](docs/game-assets.md#quad-sphere-helmets) |
| Dome with a fixed circular mount and editable rise | [Spherical cap](docs/game-assets.md#spherical-cap-sensors) |
| Oval-to-rounded-square outline with fixed width and height | [Superellipse profile](docs/modeling-primitives.md#superellipse-sensor-bezels) |
| Spring or coiled cable with editable pitch and turn count | [Helix path and swept wire](docs/path-shaping.md#helix-paths) |
| Hollow pipe elbow, curved trim or arch with a fixed bend radius | [Circular arc path](docs/path-shaping.md#circular-arc-paths) |
| Derive a detached service cover from an existing curved patch | [Face-region copy](docs/copy-face-region.md) |
| Cut a service pocket while preserving independent lightmap charts | [Attributed solid Boolean](docs/attributed-boolean-solid.md) |
| Inset local bands around multiple curved vents | [Perforated surface inset](docs/inset-perforated-surface-region.md) |
| Raise a warped vent bezel while preserving its through-opening | [Perforated-region extrusion](docs/extrude-perforated-region.md) |
| Cut two mating housing halves with a physical kerf | [Parting cut](docs/parting-cut.md) |
| Thicken a logical sheet while retaining named ports and profiled rims | [Holed sheet shell](docs/shell-holed-sheet.md) |
| Close a planar housing while keeping selected ports open | [Cap a boundary with named holes](docs/cap-boundary-region.md) |
| Join an existing bellows and duct while keeping the duct rim fixed | [Stitch two anchored boundary loops](docs/stitch-boundary-loops.md) |
| Trim a painted housing on an inclined plane and keep its through-port open | [Trim selected components](docs/plane-trim.md) |
| Measure a through-port or derive a gasket profile from a prepared edit | [Inspect an ordinary cross-section](docs/inspect-section.md) |
| Build a detached spacer that updates when its source bore changes | [Extrude a world-space section](docs/extrude-section.md) |
| Symmetric housing modeled as one open half with a shared center seam | [Mirror and weld the boundary](docs/mirror-weld.md) |
| Hatch bead or edge trim that follows edits to its source panel | [Sweep along selected boundary edges](docs/edge-path-sweep.md) |
| Rounded housing with flat panels for later cuts | [Rounded box with editable dimensions and radius](docs/game-assets.md#rounded-box-housings) |
| Cross-section, hole, extrusion, revolution or loft | [Named sketch solids](sdk/python/solids.md) |
| Fused box faces, rectangular pockets or intersecting passages | [Edit literal planes together](sdk/python/boxes.md#edit-several-literal-box-planes) or [cut boxes from stock](sdk/python/boxes.md#cut-boxes-from-stock) |
| Tapered solid defined by rectangular cross-sections | [Draw and edit section dimensions](sdk/python/drawings.md#rectangular-sections) |
| Polygon footprint with holes and tilted top or bottom | [Plane-capped solids](sdk/python/plane-capped-profiles.md) |
| Literal knots of a grid with additive X and Y height curves | [Separable height drawings](sdk/python/reliefs.md) |
| Extreme XYZ points defining a convex polyhedron | [Convex solid construction and local edits](sdk/python/convex-solids.md) |
| Dimensions in a surface formula | [Editable field programs](sdk/python/fields.md) |
| Authored polygon cage with retained geometry checks and local coordinate edits | [Indexed cage drawings](sdk/python/drawings.md#authored-indexed-cages) |
| Vertex coordinates or sampled profile rows | [Native vertex edits](sdk/python/polygons.md) and [surface constructors](sdk/python/surfaces.md) |
| Sizes and placement of independent boxes | [Parametric layout and GLB checks](sdk/python/layouts.md) |

For two saved ordinary program checkpoints, [compare retained revision fields](sdk/python/revision-compare.md)
with `python3 -m mesh compare-revisions`. It reopens both files and reports source,
parameter and saved drawing-target changes; use independent geometry checks to
establish physical correctness.

## Discover before editing

In a fresh `target/release/mesh-cli run --reference` session, send:

```jsonl
{"command":"capabilities"}
{"command":"describe_task","task":"profile_with_holes"}
{"command":"search_operations","query":"circle"}
{"command":"describe_operation","operation":"extrude"}
{"command":"describe_command","command_name":"prepare"}
```

`capabilities` identifies the backend and available operations. `describe_task` gives a short construction route and exact
follow-up requests for the tasks listed in `capabilities.task_discovery`.
`describe_operation`
returns geometry request shapes, limits and output roles. `describe_command`
returns a JSONL command envelope; `{"command":"schema"}` returns the complete
typed bundle. Read the feature guide for geometric semantics and
rejection conditions. Runtime discovery is the source for current request shapes.

Use named outputs or count-checked semantic targets instead of generated numeric
IDs. References belong to a revision; resolve them again after editing and preserve
u64 IDs losslessly in clients. The [agent guide](docs/agent-guide.md) covers preview,
commit, replay and recovery; the [Python workflow](docs/agent-workflow.md) provides
guarded client examples.

## What works

| Task | Start with |
| --- | --- |
| Construct geometry | [Primitives, profiles, sweeps and solids](docs/README.md#construction-and-solid-operations) |
| Edit topology or subdivision cages | [Topology and shaping](docs/README.md#topology-and-shaping), [boundaries and shells](docs/README.md#boundaries-patches-and-shells) |
| Build mechanical features | [Bevels and support loops](docs/README.md#bevels-and-support-loops), [openings and panels](docs/README.md#openings-panels-and-integrated-details) |
| Model characters or finish assets | [Characters](docs/README.md#characters), [game assets](docs/README.md#game-assets-and-finishing) |
| Build terrain, buildings or plants | [Environment tools and workflows](docs/README.md#game-assets-and-finishing) |
| Keep construction editable | [Programs and named outputs](docs/parameterized-modeling.md), [reusable curves and profiles](docs/reusable-curves-profiles.md) |
| Compose reusable independent parts | [Local part documents](docs/local-parts.md), [reusable subassemblies](docs/subassemblies.md), [shared parameters](docs/parametric-assets.md), [patterns and rotations](docs/asset-patterns.md), [curve-following instances](docs/curve-asset-patterns.md), [closed-loop patterns](docs/closed-asset-patterns.md), [surface attachments and sockets](docs/surface-asset-attachments.md) |
| Inspect, recover or export | [Mesh quality](docs/mesh-quality.md), [JSONL and native checkpoints](docs/modeling-foundation.md), [GLB, shading and LODs](docs/game-assets.md), [assembly clearance](docs/assembly-clearance.md) |

The [curved balcony game example](docs/examples/curved-guardrail/README.md)
combines two swept parts with shared upright instances. It includes an editable
seed, a one-control revision, a downloadable GLB and a Blender import check.

[Placement-only subassembly edits](docs/incremental-placement.md) can reuse
validated sources and regenerate affected root subtrees, including
[group-pattern parameter changes](docs/incremental-parameters.md).
[Instance/socket parameter updates](docs/incremental-bindings.md) can also reuse
validated sources in warm grouped assets, with complete hierarchy recomposition.
[Prototype-pattern parameter updates](docs/incremental-patterns.md) extend that
source reuse to linear, grid, radial, path, closed-path and surface patterns,
regenerating changed pattern frames and rebuilding the complete hierarchy.
Fully validated native loading retains current grouped preparation for the first
supported edit after reopening; undo/redo invalidate it. See the
[runtime guide](docs/deep-runtime-performance.md) for its lifetime and validation
boundaries.

Each operation has bounded topology, precision, attribute and resource contracts.
Ordinary polygons must be planar; warped quads require explicit bounded folds.
Opt-in [surface subdivision](docs/face-subdivision.md#explicit-quad-surfaces) preserves
their physical triangles; [vertex paths](docs/knife-path.md#exact-existing-vertices-and-ordered-connections)
connect exact source vertices within a bounded planar face domain.
[Surface cuts](docs/surface-triangle-cutting.md) split edges and trace authored
paths across stored physical triangles, including closed cuts with named inside
and outside regions.
[Local topology cleanup](docs/local-topology-cleanup.md) provides authored-target
edge contraction and bounded curved triangle rotation with explicit shape changes.
Booleans require closed oriented inputs. Sampled surfaces are not analytic limit
surfaces, and bounded quad templates are not general automatic retopology.

Choose the precision and editing path explicitly:

- **Ordinary modeling** uses represented f32 positions and supports native editable
  programs. Authored f64 calculations still face checked conversion and geometry guards.
- **[Precise modeling](docs/precise-modeling.md)** is a separate opt-in document with
  f64 logical positions, anchored GPU recipes and `precise_*` recovery commands.
  It has a narrower operation set; ordinary geometry edits reject while it is active.
  [Precise shelling, rigid placement and local-coordinate GLB export](docs/precise-surface-solids.md)
  require an explicit boundary after baking ordinary programs.
- **[Precise feature stacks](docs/precise-feature-stack.md)** retain
  [authored f64 profile-solid parameters](docs/precise-profile-solids.md), shell
  thickness/weights, rigid placement, [planar solid details](docs/precise-solid-detailing.md),
  [sampled rounded details](docs/precise-rounded-detailing.md),
  [revolutions, sweeps and matched lofts](docs/precise-constructors.md),
  [bounded boundary connections](docs/precise-connections.md), and
  [plane and convex profile cuts](docs/precise-cutting.md), plus
  [convex solid unions](docs/precise-solid-union.md) with private tool placement,
  regenerating atomically from immutable sources. Bounded parameter batches update
  coupled controls in one regeneration. They are separate from ordinary Scalar programs.

The original enclosure combined wall/height/draft cycle also passes with integrated
openings, a recessed panel, mounting pads and physical chamfers or bounded rounded
profiles/fillets on the precise path;
its ordinary f32 volume limit and original panel/Y surface-fidelity gaps remain.
See [current status and exact reports](docs/current-status.md) for acceptance boundaries.

## Execution boundaries

The design is GPU-first, but modeling currently plans topology on the CPU, executes
construction recipes on the configured executor, then reads back and validates on
the CPU before publication. Subdivision stencils, Boolean clipping, operand placement and
fitting/clearance diagnostics also have CPU work. There is no silent CPU executor
fallback and no established general GPU scaling advantage.

The [architecture](docs/architecture.md) distinguishes this implementation from the
proposed resident document workflow. Separate [triangle/candidate experiments](docs/prototype-usage.md)
do not establish polygon-modeling latency. “AI-first” describes the command and
recovery interface. The [agent modeling benchmarks](docs/agent-modeling-benchmark.md)
measure independent builds and reopened revisions in the kernel and Blender. The
[Blender comparison](docs/blender-comparison.md)
checks bounded native BMesh behavior, without claiming Blender parity.

## Repository map

| Location | Responsibility |
| --- | --- |
| `crates/mold` | Embeddable Rust library API (`Model`, `Model::synthesize_material` with `DecalKind`/`DecalSpec` projected decals, `Model::synthesize_character_pbr` multi-zone 3D-space character PBR painter, `Model::bake_vertex_colors`, `Model::carve_terrain_path`, `build_tiled_terrain`, `build_modular_kit`, `Model::catenary_cable`, `Model::foliage_cards`, `Model::mirror_weld`, `Model::character_hair`, `Model::import_bytes`/`from_obj_*`/`from_stl_*`/`from_3mf_*`/`from_glb_*` with full `.glb` skin/morph/clip/texture & crossed-card roundtrip, `Model::repair`, `Model::remesh`/`remesh_with_report`, `Model::auto_rig` (`RigPreset::HeroBiped` 22-bone)/`transfer_skin_weights_from`/`attach_rigid_to_bone`/`mirror_skin_weights`/`mirror_morph_target`/`audit_character`/`add_procedural_clip`/`blend_clips`/`extract_root_motion`/`fit_ragdoll`/`solve_two_bone_ik`/`add_procedural_morph_target`/`add_morph_target_from_mesh`/`to_skinned_glb_bytes`, `mold::runtime::CharacterAnimator`/`animator_from_moldpack_asset`/`animator_from_moldpack_file` zero-alloc runtime animation/crossfade/2-bone IK/socket/ragdoll controller, `Scene`, `EngineScene`, `Assembly` with flush `gap=0.0` `bake_atlas`/`write_atlas_glb`, `PbrMaterial`, `EngineAsset`, `SkinnedEngineAsset`, `EngineMorphTarget`, `EngineMesh` with `COLOR_0`, `ColliderMesh`, `MoldPackBuilder`/`MoldPack`/`MoldPackIndex`/`read_moldpack`/`inspect_moldpack`/`inspect_moldpack_index`/`load_moldpack_asset`/`load_moldpack_scene` streaming `MOLDPAK1` binary packs, `.glb`/skinned `.glb`/instanced scene `.glb`/`.stl`/`.3mf` export) |
| [`mesh-model`](crates/mesh-model/README.md) | Logical polygons, geometry planning, queries, validation, OBJ and CPU recipe oracle |
| [`mesh-document`](crates/mesh-document/README.md) | Selections, transactions, parameters, replay, history and persistence |
| [`mesh-cli`](crates/mesh-cli/src/protocol.rs) | GPU-default JSONL interface, inspection, exports and demo |
| [`mesh-gpu`](crates/mesh-gpu/README.md) | GPU modeling recipes and separate resident triangle/candidate experiments |
| [`mesh-core`](crates/mesh-core/src/lib.rs), [`mesh-reference`](crates/mesh-reference/src/lib.rs), [`mesh-prototype`](crates/mesh-prototype/src/main.rs) | Triangle prototype contracts, CPU controls and historical experiment runners |
| [`docs/`](docs/README.md), [`artifacts/`](artifacts/), [`benchmarks/`](benchmarks/) | Contract guides, retained fixtures and recorded evidence |

## Verify a change

Use focused checks from [CONTRIBUTING.md](CONTRIBUTING.md). `python3 scripts/check.py quick`
runs formatting, runner tests, Clippy, a release build and reference protocol smoke;
`reference` adds CPU tests and `gpu` adds the workspace suite and actual GPU smoke.
Docs-only changes need local-link and changed-example checks. GPU claims require
an actual adapter; report the executor and checks actually run.

Preserve retained `artifacts/` and `benchmarks/`. Put disposable output in a fresh
ignored `artifacts/local/` directory. The [verification history](docs/verification-history.md)
links recorded results by milestone; those results apply to their retained revisions.
