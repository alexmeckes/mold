# Changelog

All notable capability milestones and releases for **Mold** are recorded here.

---

## `v0.4.1` — Smooth Stylized Characters, Studio 4.1 Lookdev Viewport & Oblique Boolean Hardening (PR `#45`)

- **Smooth Surface-Projected Anatomical Characters & Sleek Armor Fairing (`mesh-model`):**
  - Replaced unconstrained 3D edge relaxation in `sdf_blend.rs` / `character_base.rs` with SDF-tangent-projected relaxation and locally-guarded surface-projected Taubin smoothing (`guarded_taubin_smooth`, `fair_character_base_mesh`), cutting Heroic `res=30` mean adjacent dihedral roughness from **`33.77°` → `17.15°`** while preserving `X=0` symmetry, grounded soles (`min_z == 0`), `$role` tags, and strict `validate()`.
  - Added interior-wall Taubin fairing + smooth wall shading (with crisp flat rim borders) in `extract_garment_shell` while maintaining strict zero-poke-through clearance across swept poses.
  - Added aligned upright+forward `weapon_hand_r` / `hand_r_grip` sockets (`UPRIGHT_WEAPON_SOCKET_QUAT`, world-to-bone-local conversion in `modeling_rig.rs`) so polearms and weapons mount cleanly upright in `hand_r`.
  - Regenerated [docs/showcase/hero_character_turnaround.png](docs/showcase/hero_character_turnaround.png) showing smooth character anatomy and continuous metallic cuirass highlights.
- **Mold • Studio 4.1 Lookdev Viewport (`mesh-cli`):**
  - Extended `PreviewPayload` (`preview_cmd.rs`, `preview_studio4.rs`, `mcp/live_server.rs`) to export per-vertex `COLOR_0` wind weights (`colors` + `studio4.wind_sway`), multi-LOD/impostor summaries and meshes (`LOD0`/`LOD1`/`LOD2`), `PackSocket` 3D `world_position` coordinates, and detected terrain splatmap metadata (`*_terrain_splatmap*` dimensions and `Grass (R)`/`Dirt (G)`/`Cliff (B)`/`Road (A)` coverage).
  - Upgraded the WebGL 2 viewport (`assets/viewer.html`) with a **Wind Sway** toggle & strength slider (`COLOR_0` GPU displacement + canopy AO in main & shadow shaders), **Splatmap Channel Inspector** (`Shaded` / `Grass (R)` / `Dirt (G)` / `Cliff (B)` / `Road (A)`), quick `LOD0`/`LOD1`/`LOD2` switcher pills with textured/wind-animated LODs, and projected floating 3D bone-socket gizmo labels (`hand_r`, `weapon_grip`, `head`).
- **Boolean Arrangement Fallback Fix (`mesh-model`):** Preserved fallback-eligible `f32` collision errors across BSP retries in `boolean.rs` and gated strictly-disjoint source-face preservation so both oblique countersink (`angled_modeling`) and enclosure (`mechanical_modeling`) suites pass simultaneously.

---

## `v0.4.0` — Living-World Terrain, Procedural Foliage Engine, WGSL PBR Preview, `mold refine` & `mold watch` (PRs `#43`, `#44`)

- **Chunked Heightfield Terrain, Grade-Clamped Spline Roads & Splatmaps (`mesh-world`):** Added FBM+ridged chunked heightfield terrain compiler, grade-clamped Catmull-Rom spline road carving, triplanar cliff-rock tagging, and normalized 4-channel RGBA8 terrain splatmap PNG baking (`R=grass, G=dirt, B=cliff_rock, A=road_cobble`) wired into `compile_zone`.
- **Procedural Botanical Foliage Engine & Biome Scatter (`mesh-model`, `mesh-world`):** Added pure-Rust procedural vegetation (`PineTree`, `GnarledOak`, `Deadwood`, `Shrub`, `GrassClump`) with Bishop-frame branching, procedural alpha-cutout leaf-card atlases + tangent normal maps, per-vertex `COLOR_0` wind weights (`trunk_sway`, `branch_flutter`, `leaf_phase`, `canopy_ao`), LOD1 + 3-plane billboard impostors, deterministic road-excluding scatter, and `docs/showcase/foliage_grove.png` (PR `#44` packed foliage LODs/impostors cleanly in `zone_compiler.rs` alongside the `mechanical_modeling` disjoint-face BSP fix).
- **WGSL PBR Preview Renderer & Closed-Loop `mold refine` (`mesh-gpu`, `mesh-render`, `mesh-cli`):** Added `pbr_preview.wgsl` GPU PBR preview rendering and automated closed-loop `mold refine` iteration over visual & readability diagnostics.
- **Hot-Reload Daemon & CI/Release Hardening (`mesh-cli`, `.github/workflows/`):** Added `mold watch` hot-reload daemon emitting atomic `.moldpack` + `.reload.json` manifests and hardened cross-platform release workflows.

---

## `v0.3.0` — Concept-Art Lookdev, Boolean Seam Auto-Fillet, Multires Sculpting & Mobile ETC2/EAC (PR `#42`)

- **Concept-Art Lookdev Alignment & Visual Showcase (`mesh-render`, `mesh-cli`, `docs/showcase/`):** Added `mold lookdev` CLI and `render_preview(reference_png_path=..., extract_palette_colors=...)` scoring bounding-box-normalized silhouette IoU, proportion, value histogram, and color palette alignment with direct `MaterialGraph` `ColorRamp` stop extraction; fixed `MaterialGraph` V-axis flip and committed deterministic `docs/showcase/` renders.
- **Boolean-Seam Auto-Filleting & Subdivision Multires Sculpting (`mesh-model`, `mesh-cli`):** Added `seam_fillet_width` / `seam_fillet_segments` / `seam_fillet_profile` automatic seam beveling on exact Boolean intersection edges (`boolean_op`) and `deform_mesh(mode="multires_sculpt")` with Catmull-Clark brush strokes and tangent-space normal/height/AO baking onto level-0 meshes.
- **Pure-Rust Mobile ETC2/EAC KTX2 Compression (`mesh-textures`, `mold-runtime`):** Added pure-safe-Rust ETC2 RGB8/RGBA8 and EAC R11/RG11 encoders/decoders in `mesh-textures` with KTX2 container support for mobile/WebGL targets.

---

## `v0.2.0` — 20/20 Blind Novel-Brief Trial, Foot-IK & `ClipEvent`s, `mold remix` & Studio 4.0 (PR `#41`)

- **20/20 Blind Novel-Brief Authoring Trial:** Fixed `character_base.rs` chirality and `assembly_export` embedded texture preservation, achieving **20/20 (100%) PASS** in **`24.72 s`** across 295 MCP calls against the independent binary `.glb` grader (`benchmarks/blind_novel_briefs/`).
- **Foot-IK Locking, `ClipEvent`s & Cloth/Secondary Motion (`mesh-model`, `mold-runtime`, `mesh-cli`):** Added `animate_character(action="lock_feet_ik")` eliminating foot sliding with automatic footstep event emission, `MOLDPAK_FLAG_CLIP_EVENTS` (`1 << 5`) storing `Footstep` / `HitFrame` / `VfxTrigger` / `SoundCue` / `Custom` events (`add_clip_events`), and deterministic cloth/secondary motion support.
- **`mold remix` Pipeline & Studio 4.0 Inspector (`mesh-cli`):** Added non-destructive `mold remix` CLI and upgraded Studio 4.0 (`preview_studio4.rs` + `assets/viewer.html`) with NavMesh & off-mesh link overlays, pose-swept clipping heatmaps, trim-sheet UV band/V-bleed inspector, and 12m gameplay readability HUD.

---

## `v0.1.0` — Modular Crate Architecture, Zone Compiler, Modular Wardrobe, Perceptual Quality Gate & BC7 KTX2 (PRs `#39`, `#40`)

- **Modular 12-Crate Architecture:** Extracted `crates/mesh-world` (declarative zone compiler, trim-sheet architecture), `crates/mesh-textures` (pure-Rust BC1/BC4/BC5/BC7 & KTX2), `crates/mesh-render`, `crates/mold-runtime`, and `crates/mold-presets`, achieving `wasm32-unknown-unknown` compatibility across 7 crates.
- **Modular Wardrobe & Pose-Swept Clipping Resolution (`mesh-model`, `mesh-cli`):** Added `mask_body_regions`, `fit_equipment`, `audit_pose_clipping`, and `resolve_pose_clipping` for zero-clipping multi-slot armor & garments.
- **Perceptual Readability Gate, Surface Detail Stamping & `mesh-gpu` v2 (`mesh-render`, `mesh-model`, `mesh-gpu`):** Added 12m third-person gameplay readability auditing (`audit_gameplay_readability`), tangent-frame `stamp_surface_details` (rivets, moldings, rune plates), and `high_to_low_bake.wgsl` GPU baking.

---

## Refactoring & Audit Cleanup (Pre-`v0.1.0`, PR `#39`)

- **Deep Frontier Upgrades (Wave A & Wave B):**
  - **MMO World Compiler & Streaming Runtime (`mold-runtime` + `mesh-model::world_compiler`):** Added flat SAH-BVH2 static physics collider (`TrimeshBvh` with zero-alloc `raycast`, `sphere_cast`, and 1-Lipschitz `sweep_capsule` at `~1.5 µs/ray`), Recast-style Z-up `NavMesh` baker + zero-alloc A*/Funnel pathfinder (`bake_navmesh`, `stitch_navmesh_chunks`, `NavPathScratch`), `MOLDPAK_FLAG_WORLD_PHYSICS_NAV` (`1 << 3`) lazy footer streaming, Gribb–Hartmann `Frustum` culling & dirty-tracked GPU `InstanceBatch` builder, Garland–Heckbert QEM `bake_chunk_hlod`, and deterministic multi-view `bake_octahedral_impostor`.
  - **Production Character Pipeline (`character_skin`, `derived`, `quad_retopo`):** Added volumetric geodesic voxel heat-diffusion auto-skinning (`auto_bind_voxel_heat`, eliminating cross-limb bleed across air gaps), volume-preserving Dual-Quaternion Skinning (`deform_mesh_dqs`), multi-bone joint-limited `FABRIK` IK (`solve_fabrik_ik`), cross-skeleton `retarget_clip`, `CUBICSPLINE` Hermite/SQUAD pose sampling (`sample_pose_cubic`) & additive layering (`blend_poses_additive`), skin-preserving QEM LOD simplification (`simplify_skinned_mesh`, automatically used by MCP `generate_lods` on rigged characters), and smooth 4-RoSy cross-field quad retopology (`compute_cross_field`, `field_alignment_score`).
  - **Real `mesh-gpu` WGSL Compute Kernels:** Added pure-WGSL `@compute` pipelines for `256³` 3D SDF voxel grid evaluation (`sdf_grid.wgsl`), BVH2 cosine-hemisphere ray-traced AO baking (`bvh_ao_bake.wgsl`), and tiled 2K/4K procedural PBR synthesis (`pbr_synth.wgsl`) with explicit `GpuError::NoAdapter` (zero silent CPU fallback) and verified CPU parity on Apple Metal.
  - **Composable Material Node Graph, 4K Dirty-Sculpt Baker & Pure-Rust BCn/KTX2 (`game::{material_graph, bake, texture_compress}`):** Added serializable 22-node `MaterialGraph` DAG with cycle/type checking, 3 starter graphs, and MCP `synthesize_material(material_graph=...)`; lifted bake resolution to `4096px` with 2×2 SSAA and `bake_extended_maps` supporting dirty non-manifold triangle soups and 10 studio maps (normal, AO, curvature, height, thickness/SSS, bent normal, color-ID, albedo/MR/emissive transfer); and added pure-safe-Rust mipmap + BC1/BC4/BC5 encoders/decoders and Khronos KTX2 container writer/inspector.
  - **Parametric Expressions, Multi-Object `SceneGraph`, Bishop 3D Sweeps & NURBS (`mesh-document` + `mesh-model::{bishop_frame, nurbs}`):** Extended `Scalar` with bounded deterministic `ScalarExpr` ASTs and live `Program::append_step_live`; added transactional multi-object `DocumentSceneGraph` with `FaceToFace`, `Coaxial`, and `SnapToSurface` mating constraints, atomic undo/redo, and `GEOMBIN1` roundtrip; implemented double-reflection Rotation-Minimizing Bishop 3D sweeps (`sweep_bishop_3d`, up to `1024` stations) and arc-length minimum-twist `bridge_unmatched_loops`; and added pure-Rust rational `NurbsCurve`, `NurbsSurface`, `coons_patch`, and `gordon_patch`.
  - **Blind Novel-Brief Benchmark Harness & Kiln Streaming Example:** Added reproducible blind authoring benchmark suite (`benchmarks/blind_novel_briefs/`) with zero-dependency binary `.glb` grader and standalone HTTP `Range`-streaming `mold-runtime` example (`examples/kiln_range_streamer.rs`) + `docs/kiln-wasm-integration.md`.
- **Core Geometry, Runtime & Pipeline Upgrades (Tier 1 & Tier 2):**
  - **Exact local arrangement Booleans:** Upgraded solid Booleans with exact triangle-triangle local arrangement, constrained Delaunay triangulation (CDT), fast winding-number parity classification, and deterministic attribute/seam preservation.
  - **Voxel shrinkwrap repair & arbitrary 3D shelling (`voxel_remesh`, `shell_closed_solid`, `remesh_mesh(mode='voxel_shrinkwrap')`):** BVH + hierarchical dipole Generalized Winding Number SDF extraction with Kuhn Marching Tetrahedra for arbitrary dirty triangle soups, 3D solid offsets, and watertight inward shelling.
  - **Clipped-mesh volumetric VHACD & auto-clamping general-topology bevel (`vhacd_colliders`, `build_collision_hull(mode='vhacd')`, `general_bevel`, `bevel_edges(auto_clamp=true)`):** True plane-clipped volumetric convex decomposition that preserves concave doorways/archways, plus geometric width clamping and half-edge corner-fan bevel fallback for valence-4+, holed, and Boolean-seam edges.
  - **Seam-aware sparse CG LSCM UV unwrapper, multi-angle raster packing & lightmap `UV1` (`unwrap_lscm_uv`, `unwrap_and_pack_uvs(mode='lscm', channel=0|1)`):** Pure-safe-Rust CSR Jacobi-PCG LSCM eliminating the 256-vertex dense-matrix limit, multi-angle conservative raster-footprint packing, and non-destructive `UV1` lightmap generation.
  - **glTF 2.0 extensions, 16K animation keyframes & joint-limited IK:** Added `emissive_texture`, `KHR_materials_emissive_strength`, `KHR_texture_transform`, `KHR_materials_clearcoat`, `KHR_materials_transmission`, `KHR_materials_ior`, `EXT_mesh_gpu_instancing` (with `MOLDPAK_FLAG_EXTENDED_MATERIALS` and lossless GLB import roundtrip), lifted `MAX_KEYS` from `1,024` to `16,384`, and added `solve_two_bone_ik_constrained`.
  - **`wasm32-unknown-unknown` & streaming runtime hardening:** Made `mold-runtime` (`--no-default-features`), `mesh-model`, and `mold` cleanly `wasm32`-compatible; added `PackSource` Seek/range streaming (`FilePackSource`/`MemoryPackSource`), per-asset AABBs in `MOLDPAK1`, O(1) per-tile terrain grids with zero-alloc `TerrainSampleRef`; and hardened Studio 3.0 with `RGBA32F` 1,024-bone texture skinning and content-addressed `/tex/{hash}.png` history deduplication.
- **Workspace crate separation:**
  - Extracted `crates/mold-runtime`: lightweight, zero-heavy-dependency runtime crate (`serde`, `thiserror`, `std` only) owning `MOLDPAK1` binary container decoding/indexing, `WorldStreamer`, `CharacterAnimator`, analytic 2-bone IK, and spring-bone secondary motion.
  - Extracted `crates/mold-presets`: optional game-specific preset catalog (`FrontierRanger`, `ArmoredKnight`, `StylizedHero`, `TimberWolf`, character archetypes) separated cleanly from general kernel mechanisms.
  - Extracted `crates/mesh-render`: standalone pure-Rust software PBR/SSAO/SSAA rasterizer (`render_preview`, quad/turnaround/expression/pose sheets, section cutaways, and debug overlays).
  - Retired legacy `crates/mesh-prototype` triangle-split experiment crate.
  - Pushed duplicated Wavefront OBJ export and bevel/inset precondition planning down into `crates/mesh-model`.
- **MCP & visual inspection ergonomics:** Replaced the rigid 50-tool ceiling with focused, single-domain tools carrying stricter per-tool JSON Schema validation and lower Turn-1 schema token cost; added custom camera framing and bone/collider/socket debug overlays to `render_preview`.
- **Python SDK & documentation hygiene:** Consolidated 70 flat legacy `mesh_*.py` modules out of top-level `site-packages`, rebuilt `README.md`, reconciled `docs/current-status.md` and `docs/mcp-setup.md`, eliminated broken relative links across `docs/`, and hardened `.github/workflows/ci.yml` (`--all-targets` Clippy, `mold`/`mold-runtime`/`mold-presets`/`mesh-render` tests, example compile checks, and full CPU-safe `mesh-cli` test coverage).

---

## Phase 33 — Quad-Dominant Retopo, 2-Draw-Call Composed Characters, Spring Bones & `WorldStreamer`

- **Quad-dominant organic retopology (`quad_retopo`):** Greedy triangle-pair dissolution with X-symmetry coupling, planarity flattening, Taubin smoothing, and automatic skin-weight re-transfer (`~71.5%` quads in `~16 ms` release on reference SDF bases).
- **2-draw-call unified skinned character composition (`compose_character`):** Packs multi-part characters (body + garment + rigid armor + alpha-cutout hair) into 1 opaque PBR atlas + 1 alpha-masked hair slot (`~51 ms`), exporting glTF 2.0 `.glb` and `flags=3` indexed extended-skin `MOLDPAK1`.
- **Secondary-motion spring chains (`SpringChainConfig` / `bake_spring_chain` / `bake_spring_chain_to_clip`):** Zero-allocation runtime spring-bone simulation and clip baking with wind, damping, cone-angle clamping, and warmup cycles.
- **Kiln `WorldStreamer`:** CSR-packed 2D uniform-grid terrain height sampler (`~0.09 µs/sample`), distance-based LOD selection, and lazy in-memory `.moldpack` asset decoding (`examples/primitive_slice_pack.rs`).
- **Deep Performance Pass #4:** `2.28×` bit-exact speedup on `build_character_base`.

---

## Phase 32 — Multi-Zone Character PBR Painting, 22-Bone `HeroBiped` & `CharacterAnimator`

- **Multi-zone 3D-space character PBR painting (`synthesize_character_pbr`):** Single-draw-call 4-PNG PBR texture generation across presets (`FrontierRanger`, `ArmoredKnight`, `StylizedHero`, `TimberWolf`, `Custom`) with painted eyes, brows, lips, cloth, leather, metal, and fur bands.
- **22-bone `HeroBiped` rig & non-invalidating post-rig edits:** Extended automatic rigging to a 22-bone hero skeleton while preserving skins across post-rig `unwrap_and_pack_uvs`, `set_auto_smooth`, `assign_material`, `synthesize_material`, and `bake_pbr_maps`.
- **Zero-allocation `CharacterAnimator`:** Runtime animation controller supporting C¹ cosine crossfades, analytic 2-bone foot IK, bone/socket world matrices, and synchronized ragdoll capsules (`examples/primitive_slice_pack.rs`).

---

## Phase 31 — Parametric Organic SDF Character Bases, Garment Extraction & Extended `MOLDPAK1`

- **Parametric SDF character bases (`build_character_base` / `sdf_sculpt`):** Smooth-blended (`smin`/`smax`) Marching Tetrahedra character bases (`heroic`, `stylized`, `athletic`, `stout`, `quadruped` in A-pose or T-pose) with semantic anatomical `$head`/`$torso`/`$pelvis`/`$arm_*`/`$leg_*` roles and attachment sockets.
- **Zero-poke-through garment extraction (`extract_garment_shell`):** Extracts shelled garments from anatomical face roles with ease, thickness, hem flare, and automatic skin-weight transfer.
- **Critique sheets & posed previews:** Added 2×2 `expression_sheet` and `pose_sheet` views plus posed/morphed `render_preview` (`clip_name`, `clip_time`, `morph_weights`).
- **Extended streaming `MOLDPAK1` (`flags=3`):** Added `MOLDPAK_FLAG_EXTENDED_SKIN` storing per-bone ragdoll capsules and bone-local attachment sockets (`export_skinned_moldpack`).

---

## Phase 30 — Character Authoring Toolkit

- Added symmetry `mirror_weld` with automatic center-seam welding and interior cap removal.
- Added body-to-garment skin-weight transfer (`transfer_weights`), rigid bone attachment (`attach_rigid`), L/R weight & morph mirroring (`mirror_weights`, `mirror_morph`), and 7 procedural facial morph presets (`blink_l`, `blink_r`, `smile`, `snarl`, `shock`, `mouth_open`, `cheek_puff`).
- Added 9-style surface-snapped alpha-cutout card & watertight stylized-clump hair/beard/eyebrows/fur generator (`add_hair`), quantitative `character_audit`, and 4-panel `character_turnaround` critique sheets (`examples/kiln_character_demo.rs`).

---

## Phase 29 — Streaming World Kits, Ragdolls, Clip Blending & 2-Bone IK

- **Seam-matched `N × M` tiled terrain (`tiled_heightfield`):** Continuous border normals, `COLOR_0` terrain splats, LODs, colliders, and indexed `MOLDPAK1` export.
- **7-piece 1-draw-call modular level kits (`modular_kit`):** Grid-snapping architectural kits sharing one trim-sheet PBR texture set with `.glb` and indexed `MOLDPAK1` export.
- **Character physics & animation utilities:** Per-bone ragdoll/hitbox capsule fitting (`fit_ragdoll`), continuous SLERP clip blending (`blend_clips`), root-motion extraction (`extract_root_motion`), and analytic 2-bone IK (`solve_two_bone_ik`) (`examples/kiln_world_demo.rs`).
- **Deep Performance Pass #3:** Bit-exact speedups across assembly clearance (`9.7×`), skinned clip validation & `.glb` export (`11.1×`/`13.0×`), QEM LODs & smart UV unwrap (`3.1×`/`3.0×`), and 512px PBR synthesis (`1.75×`).

---

## Phases 20–28 — Game Asset Pipeline, PBR Synthesis, `MOLDPAK1`, Remeshing & Studio 3.0

- **Zero-parse `MOLDPAK1` binary packs & `mold preview`:** Little-endian indexed binary container with FNV-1a64 payload checksums (`examples/kiln_loader.rs`), assembly/scene `.moldpack` export, and standalone interactive `mold preview <file.moldpack|.glb>`.
- **Procedural PBR synthesis & baking (`synthesize_material`, `bake_pbr_maps`):** Multi-threaded CPU 3D gradient noise/Voronoi presets (`painted_metal`, `brushed_metal`, `weathered_stone`, `wood_grain`, `concrete`, `scifi_panel`), directional `top_coat` layering (`snow`, `moss`, `dust`, `rust_streaks`), 3D-projected PBR decals, high-to-low normal/AO baking, and `COLOR_0` vertex color baking.
- **Environment & world-building:** Spline road/river/plateau terrain carving (`carve_path`), gravity-sagging `catenary_cable` tubes & chains, alpha-cutout `foliage_cards` (`AlphaMode::Mask`), and instanced `build_scene` with Bridson Poisson-disk scatter and deduplicated `.glb`/`.moldpack` export.
- **Full 4-format lossless roundtrip (`OBJ / STL / 3MF / GLB`):** Added `import_mesh` (preserving PBR materials, embedded PNG textures, skins, morph targets, animation clips, and double-sided `MASK` foliage cards), `repair_mesh` (welding, winding, hole capping), and Botsch-Kobbelt feature-preserving isotropic `remesh_mesh`.
- **Assemblies & single-draw-call atlases:** Flush `gap=0.0` part mating, exact clearance audits, and single-draw-call texture-atlased `.glb` export (`assemble_parts`).
- **Auto-published primitive cardinal roles:** `$top`/`$bottom`/`$front`/`$back`/`$left`/`$right` on boxes and `$top`/`$bottom`/`$side` on cylinders/cones.
- **`Mold • Studio 3.0` (`--live-port`):** Zero-disk-I/O HTTP/SSE live WebGL 2 viewport with camera preservation, GPU skinning, morph sliders, clip playback, PBR/UV/vertex-color channel solos, section cutaway, LOD switcher, collider/bone overlays, clickable `$role` tags, and 64-revision timeline scrubber.

---

## Phases 1–19 (Era 1) — Exact CAD Kernel, Transactions, Precise `f64` Path & Mesh Quality

- **Exact arithmetic & solid Booleans:** Three-tier Shewchuk-filtered `orient2d` (`f64` → dyadic `i128` → `BigInt`), exact `i128`/`BigInt` rational BSP Booleans with batched multi-tool and rotated-primitive support, and exact triangle-triangle contact/clearance BVH queries.
- **Document transactions & checkpoints:** Immutable revision graph, atomic `prepare`/`commit`/`discard` previews, idempotent `request_id` replay, semantic `$role` queries with topological descendant tracking, parameterized `Program` graphs, and deduplicated `GEOMBIN1` binary checkpoints.
- **Mesh quality & fidelity gates:** Explicit triangle shape/angle/edge-ratio limits, count-preserving planar edge-flip repair, bounded collapse repair, QEM & quad-aware LOD pipelines, UV quality policies (anisotropy, texel density, overlap, planar straightening, strip unfolding), and Rust-owned GLB attribute/tangent/PBR/PNG export verification.
- **Opt-in `f64` precise modeling:** Separate `precise_*` document mode and feature stacks with authored `f64` profile solids, planar/rounded detailing, revolutions/sweeps/lofts, boundary connections, and convex cuts/unions, plus WGSL `TwoSum` vertex materialization parity on Apple Metal.
- **Differential BMesh validation & native MCP server:** Headless Blender 5.1.1 BMesh differential test suite (23 local ops + 6-stage composition), stdio JSON-RPC 2.0 MCP server, `explore_variants` parallel trade studies, and pure-Rust software `render_preview`.
