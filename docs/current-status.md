# Current modeling status (`v0.4.1`)

This guide summarizes Mold's current capabilities, execution boundaries, and open precision/fidelity gaps across both the **`v0.1.0`–`v0.4.1` Mold MCP / Game-Asset / World Compiler / Kiln Runtime** stack and the **Era-1 Exact CAD / Quality / Precise `f64`** foundation. Use the [feature index](README.md) for contracts, [AGENTS.md](../AGENTS.md) for the 12-crate architecture and verification hygiene, runtime `describe_operation`, `describe_command` and `schema` for request shapes, [CHANGELOG.md](../CHANGELOG.md) for release chronology, and [verification history](verification-history.md) for recorded historical checks. Historical results apply to their recorded source, binary and fixture scope.

## `v0.1.0`–`v0.4.1`: Mold MCP, World Compiler, Smooth Characters, Studio 4.1 & Kiln Runtime

These capabilities are implemented in pure safe Rust (`#![forbid(unsafe_code)]`) across the 12 workspace crates (`mesh-core`, `mesh-reference`, `mesh-textures`, `mesh-gpu`, `mold-runtime`, `mold-presets`, `mesh-model`, `mesh-world`, `mesh-render`, `mesh-document`, `mold`, and `mesh-cli`). Core geometry, world compilation, texture compression, and software rendering execute deterministically on **CPU** (multi-threaded via `std::thread::scope` where noted); `mesh-gpu` provides opt-in WGSL compute & PBR preview shaders with explicit `GpuError::NoAdapter` (never silent fallback).

| Capability area | Implemented & verified scope | Honest boundaries & limitations |
| --- | --- | --- |
| **Native MCP server (53 tools) & `Mold • Studio 4.1`** | Stdio JSON-RPC 2.0 server (`mold mcp`), 53 focused domain tools, structured `recovery_hint` diagnostics, parallel `explore_variants`, CLI workflows (`preview`, `compile-zone`, `watch`, `remix`, `lookdev`, `refine`), and zero-disk-I/O WebGL 2 **Studio 4.1** (`--live-port` & `mold preview`) with live GPU `COLOR_0` wind sway, 4-channel terrain splatmap channel inspector, `LOD0`/`LOD1`/`LOD2` impostor switcher, 3D bone-socket gizmos + projected labels, NavMesh/off-mesh links, clipping heatmap, trim-sheet UV & readability HUD. | `scripts/agent_modeling_benchmark.py` (33/33) is a deterministic pipeline smoke benchmark; blind authoring performance is tracked separately via `benchmarks/blind_novel_briefs/` (**20/20 PASS** in `24.72 s` on `v0.2.0`). |
| **Software rasterizer (`crates/mesh-render`) & lookdev** | Multi-threaded CPU GGX PBR, tangent normals, SSAO, 2× SSAA, `AlphaMode::Mask`, `COLOR_0`, section cutaways, `$role` pins, `quad_sheet`/`character_turnaround`/`expression_sheet`/`pose_sheet`, custom camera framing, bone/collider/socket overlays, 12m gameplay readability auditing, and `mold lookdev` concept-art alignment + palette extraction. | Software previewer has no real-time shadow maps (unlike WebGL Studio 4.1 and `mesh-gpu`'s `pbr_preview.wgsl`); intended for fast deterministic inspection and agent feedback. |
| **Game-asset finishing, `MaterialGraph`, BC7/ETC2 KTX2 & 4-format I/O** | Exact local-arrangement & rational BSP Booleans with seam auto-filleting (`seam_fillet_width`), subdivision `multires_sculpt` with level-0 normal/height/AO baking, sparse CG LSCM + smart UV0/UV1, QEM & skin-preserving LODs, VHACD & `UCX_` convex colliders, 22-node `MaterialGraph` DAG, 4K dirty-sculpt baking, pure-Rust BC1/BC4/BC5/BC7 + mobile ETC2/EAC KTX2 (`mesh-textures`), Botsch-Kobbelt & voxel-shrinkwrap remeshing, and lossless `OBJ / STL / 3MF / GLB` roundtrip. | Exact CAD Booleans enforce bounded budgets (`<= 4,096` source tris / `<= 8,192` output polys) and reject non-manifold intersections atomically; `mesh-gpu` WGSL kernels (`sdf_grid.wgsl`, `bvh_ao_bake.wgsl`, `pbr_synth.wgsl`, `high_to_low_bake.wgsl`, `pbr_preview.wgsl`) are verified on Apple Metal with cross-vendor GPU parity still scoped. |
| **Living worlds, terrain, roads & botanical foliage (`crates/mesh-world`)** | Declarative `compile-zone` pipeline: chunked FBM+ridged heightfields, grade-clamped Catmull-Rom spline roads, 4-channel RGBA8 terrain splatmaps (`R=grass, G=dirt, B=cliff, A=road`), procedural foliage (`PineTree`, `GnarledOak`, `Deadwood`, `Shrub`, `GrassClump`) with leaf-card atlases, `COLOR_0` wind weights, LOD1 + 3-plane impostors, deterministic road-excluding scatter, trim-sheet architectural kits with V-bleed auditing, `TrimeshBvh`, and Recast-style `NavMesh`. | Procedural foliage and modular kits target stylized/real-time game budgets; bespoke hero architecture still uses the CAD/profile/sweep stack. |
| **Smooth organic characters, armor, rigging & composition** | Surface-projected SDF `build_character_base` with locally-guarded Taubin fairing (Heroic `res=30` mean dihedral `33.77° → 17.15°`), sleek Taubin-faired `extract_garment_shell` armor with `fit_equipment` + pose-swept `resolve_pose_clipping`, `mask_body_regions`, 4-RoSy `quad_retopo`, `add_hair` (cards/clumps), 22-bone `HeroBiped` with volumetric voxel heat-diffusion skinning (`auto_bind_voxel_heat`), Dual-Quaternion Skinning, `FABRIK` & 2-bone IK, Foot-IK locking (`lock_feet_ik`), `ClipEvent`s, aligned upright `weapon_hand_r` sockets, `fit_ragdoll`, `bake_spring_chain`, and 2-draw-call `compose_character`. | **Stylized game-ready tier:** designed for real-time stylized characters and fast agent iteration rather than film-grade anatomical sculpting or manual retopo cages. |
| **Kiln streaming runtime (`crates/mold-runtime`)** | Lightweight `wasm32`-clean crate (`serde`, `thiserror`, `std` only): checksummed `MOLDPAK1` (`INDEXED`, `EXTENDED_SKIN`, `EXTENDED_MATERIALS`, `WORLD_PHYSICS_NAV`, `COMPRESSED_TEXTURES`, `CLIP_EVENTS`), HTTP `Range` `PackSource`, `WorldStreamer` (`<1 µs` CSR terrain height queries + LOD selection), `TrimeshBvh`, `NavMesh`, and zero-allocation per-frame `CharacterAnimator` (`BlendSpace2D`, overlays, `LookAt`, 2-bone IK, spring chains, sockets, ragdoll sync). | *Zero-text-parse* means no JSON/glTF parsing at runtime—not zero-copy (vertex/index buffers allocate on decode; compressed textures decode on upload). |

## Mesh quality

The read-only [UV quality assessment](uv-quality.md) applies explicit caller limits
for raw-UV anisotropy, texel density and its variation, overlap, degenerate or
mirrored triangles and out-of-tile charts. Rust owns acceptance and bounded defect
witnesses. JSONL and Python expose the same report. Callers can also supply
`options.uv_quality` to [GLB export and verification](quality-lod-export.md) to
require those limits across every face of the derived candidate.
The retained panel workflow (`artifacts/uv-quality-policy/README.md`, archived) catches
4:1 UV stretch despite correct density, then passes after reprojection to 1:1
under the same policy. Density remains 512 texels per world unit; geometry and
other attributes stay unchanged, and the report survives native roundtrip exactly.

[Quality-ranked profile caps](../sdk/python/plane-capped-profiles.md) preserve
authored coordinates and legacy default topology while offering an explicit
`quality_ears_v1` policy. On the retained handwheel (`artifacts/cap-quality/README.md`, archived),
minimum triangle shape improves from 3.40e-9 to 0.127 and minimum angle from
1.17e-7° to 4.77°, at the same vertex and triangle counts. The original physical
checks pass, and CPU reference and Metal produce identical quality meshes.
This is one fixture, not a universal triangulation guarantee.

The [SDK quality assessment](../sdk/python/mesh-quality.md) applies caller-selected
triangle shape/angle/edge-ratio and sampled surface distance/normal limits to the
revision-guarded diagnostic. It retains the reference, policy and complete report;
it does not certify visual appearance or analytic surface fidelity.

The [protected-attribute API](attribute-preservation.md) audits current, supplied
or retained prepared meshes against explicit source vertex identities. Its Python
guard rejects failures before the caller commits the checked token. In the
two-asset review (`artifacts/attribute-quality/README.md`, archived), both archived 75% LODs
preserve their protected fields, and deliberate UV damage is rejected. Native
roundtrips are exact in the declared representation. Fixed clay, normals and UV
views still show increased faceting and checker distortion on the reduced pod;
the housing has no obvious regression in the reviewed views. That review used the
legacy reducer; sampled or protected-field acceptance does not imply visual acceptance.

[Opt-in LOD fidelity controls](lod-fidelity.md) score and limit surviving
triangle normal and UV chart changes against immutable sources. The earlier
equal-count comparison (`artifacts/lod-fidelity/README.md`, archived) exposed a surface
distance regression despite improved local metrics. The new
whole-surface guard comparison (`artifacts/lod-surface-guards/README.md`, archived)
returns the pod at the same 180 triangles with sampled distance 0.042296, inside
the unchanged 0.05 screen, while retaining improved normal/UV measurements.
The housing guard rejects its source because its original triangles already
fail the requested shape screen. These guards preserve explicit limits; they
do not repair an initially failing source. Legacy defaults remain unchanged,
and this measured pod result is not a universal quality or visual guarantee.

[Bounded source repair](quality-repair.md) now handles initially failing shape
quality through guarded collapses and atomic groups of up to four opposite
quad edges. In the repair workflow (`artifacts/quality-repair/README.md`, archived), the
housing repairs from 432 to 376 triangles, then reaches a guarded 324-triangle
LOD. Minimum angle improves from 4.458° to 7.932°; all five unchanged limits pass
against the original archived source. Protected fields and native roundtrips
remain exact. The passing pod is an exact repair no-op and reaches 180 triangles.
This is a bounded heuristic, not a universal repair guarantee; per-stage
cluster-displacement bounds do not establish a combined displacement bound.

The [quality-gated LOD pipeline](quality-lod-pipeline.md) composes repair and
reduction in Rust, then independently checks the final candidate against the
original source. Acceptance requires an exact triangle target, the supplied
quality limits and protected-attribute preservation. Gate outcomes remain
separate; a missed target or failed screen never becomes an accepted result.
The command is revision-checked and read-only, with thin Python transport.
The recorded workflow (`artifacts/quality-lod-pipeline/README.md`, archived) accepts the
housing at 324 triangles and the pod at 180 under the unchanged screen; returned
reports exactly match independent post-roundtrip Rust inspections.

[Quality-gated GLB export](quality-lod-export.md) now derives, checks and writes
an accepted LOD directly, without loading a candidate into another document.
The recorded export workflow (`artifacts/quality-lod-export/README.md`, archived) writes
the housing at 324 triangles and the pod at 180 under unchanged limits. Saved
GLB reports exactly match the pre-write checks. Sources stay unchanged; existing
files are never overwritten. Only zero pivot is currently supported. The guarded
route rejects unresolved external texture references. Its explicit `texture_files`
mode packages validated static PNGs directly into the GLB; no sidecars are needed.

An additional Rust export-fidelity gate compares actual GLB accessor bits with
the accepted candidate's positions, split normals, per-material tangent frames,
UV0/UV1 and colors, including optional-channel defaults. It also checks tangent
compatibility markers, authored PBR factors/alpha semantics, texture URI bindings,
material assignment and the owned single-mesh scene layout. Publication requires
that report to pass. With explicit PNG inputs it also validates bounded image
content and compares exact compressed bytes through material/image bindings.
The default URI-only mode cannot certify external image contents. Texture
appearance and renderer behavior remain unverified. Tangent expectations
share the encoder's MikkTSpace/fallback calculation, so the check establishes
serialization fidelity, not independent certification of that algorithm.
The tangent/PBR workflow (`artifacts/tangent-pbr-fidelity/README.md`, archived) extends the
earlier fidelity evidence (`artifacts/glb-fidelity/README.md`, archived). Focused corruption
tests catch attribute and material damage that passes geometry-only checks.
See the embedded PNG workflow (`artifacts/embedded-png-export/README.md`, archived) for
the self-contained export path and its bounded input contract.

`verify_quality_lod_export` rederives the accepted candidate from the current
ordinary source and caller-supplied options, then checks the actual saved GLB.
It applies the same geometry/count and attribute/material/PNG fidelity gates
without encoding or writing files. Revision checks precede bounded file reads;
source, history and request ledger remain unchanged. This verifies the supplied
source/options/texture inputs, not historical provenance or visual appearance.
See the saved-file comparison (`artifacts/saved-glb-fidelity/README.md`, archived) for
valid-file acceptance and deliberate corruptions missed by geometry-only checks.

[Count-preserving triangle repair](triangle-quality-repair.md) adds bounded
planar edge flips with exact rational affine UV/color checks. In the
skewed-panel workflow (`artifacts/triangle-quality-repair/README.md`, archived), one flip
improves minimum shape from 0.144 to 0.815 and minimum angle from 7.13° to 33.69°,
while retaining four vertices and two triangles. Protected fields and native
roundtrips pass exactly. Curved/non-affine patches and protected removed edges
are rejected. The standalone derivation remains read-only. The LOD pipeline and
GLB export can opt in through `triangle_repair`, inheriting the exact quality
limits before collapse repair; omitted options retain the previous behavior.
The pipeline comparison (`artifacts/flip-quality-pipeline/README.md`, archived) accepts
and exports the same panel at two triangles, where collapse-first repair fails
at that floor. The original source remains unchanged; independent Rust reports
and the saved GLB check match the returned results exactly.

## Runtime performance

[Prepared asset commits](deep-runtime-performance.md#publishing-an-inspected-asset-edit)
publish an inspected candidate with zero additional geometry executions. On the
62-module hatch width edit, the full CPU reference review-and-publish sequence
fell from 602 ms to 320 ms. Both routes produced byte-identical native saves on
each tested executor, including Apple M5 Pro / Metal.

[Live source geometry edits](deep-runtime-performance.md#live-source-geometry-edits)
reuse exact contact checks while rebuilding parts in warm grouped assets. Widening
the 62-module hatch improved CPU reference preview from 1,033 ms to 316 ms and
apply from 1,007 ms to 285 ms. The checked geometry includes the inset plate,
32 seal sections and 496 clip placements. The workflow also passes on Metal.

[Native reopening](deep-runtime-performance.md#reopening-an-asset-with-edit-history)
reuses successful exact contact checks within a load. On the retained hatch
history fixture, reopening plus first preview improved from 3.96 s to 1.02 s
in the paired CPU reference run.

[Deeper runtime preparation](deep-runtime-performance.md) retains current grouped
preparation after full native validation and replay, allowing the first supported
edit after load to reuse it. Undo/redo still invalidate preparation; ungrouped
assets retain their full path. Hierarchy and preview lookups use name indexes,
JSON responses move normalized mesh values, and grouped prototype resolution
retains the immutable proof produced by the same full validation call. Successful
response schemas, native contracts, authored arithmetic and geometry guards remain
unchanged. Multiply invalid edits after load can now use the existing warm-route
first diagnostic; rejection remains atomic. On the retained 62-module fixtures, first-after-load preview improves 16–17×
and apply 37–49×; timed loading plus first preview improves 1.35–1.43×. Warm
preview remains effectively flat on this busy host. All 58 focused tests and the
CPU/Metal workflow pass. The measurements below describe their historical implementations;
their `cold_*` fields for the first call after load need not describe a cold call
in the current engine.

[Prototype-pattern parameter updates](incremental-patterns.md) extend immutable
source reuse to linear, grid, radial, path, closed-path and surface patterns in
warm grouped parameter-only batches. Changed patterns regenerate member frames;
unchanged pattern frames are retained after the original count, index, name and
preflight checks. All placements are revalidated and the complete dependent
hierarchy is recomposed. Changed source or surface-socket consumers, mixed batches,
cold preparation and ungrouped assets retain full regeneration. In the recorded
62-module hatch fixture, changing clips from 8 to 12 improves warm apply from 283 ms to
9.31 ms; changing the closed-path offset improves 269 ms to 6.09 ms. Complete
responses/native histories and source geometry remain exact. These are paired
observations with unrelated builds active. All 29 focused tests and the 24-request
CPU/Metal workflow pass. The historical measurements below cover their original
binding, group-only and direct-placement experiments.

[Instance/socket parameter updates](incremental-bindings.md) extend immutable source
reuse to translation, rotation and socket bindings in warm grouped assets. All
placements are revalidated and the full hierarchy is rebuilt, including dependent
snaps and group copies. In that recorded experiment, changed source,
prototype-pattern or surface-socket consumers, cold or ungrouped assets and mixed
command batches used full regeneration.
On the 62-module fixture, warm apply improves 49.38× for socket edits, 44.63× for
translation and 64.95× for rotation, with exact responses/native histories and
unchanged source meshes. These are paired observations with unrelated builds active;
the recorded cold calls retain full regeneration. All 104 focused tests and the
CPU/Metal binding and recovery workflow pass. The historical measurements below cover their original
group-only and direct-placement paths.

[Incremental group-pattern parameters](incremental-parameters.md) extend current-only
preparation to pure parameter batches whose other consumer values remain bitwise
unchanged. On the 61-module fixture, warm spacing preview improves 6.29× and apply
123.61×; growing to 71 modules improves preview 9.38× and apply 60.84×. Responses,
native histories and all source documents remain exact. Recorded cold calls are
essentially unchanged; geometry/prototype/socket consumers used full regeneration in that
recorded experiment. All 79 focused tests and the paired CPU/Metal
parameter/recovery workflow pass.

[Incremental subassembly placement](incremental-placement.md) now reuses current
source/group preparation for exclusive `set_group_instances` batches. Moving one
module among 61 improves warm CPU preview from 859 ms to 28.8 ms and apply from
408 ms to 2.37 ms, with exact responses/native histories, four unchanged source
documents and 721 unchanged hierarchy nodes. Recorded cold calls remain much slower.
The previous missing-import test-build issue is fixed; 100 focused tests and CPU/Metal
placement/recovery smoke pass.

The [measured runtime pass](mesh-runtime-performance.md) removes repeated hierarchy,
export and exact-contact preparation. On retained CPU fixtures, previews improve
3.20–3.25×, a 32-material export 41.55×, QEM 1.82× and remeshing 1.41×. Complete
responses, export bytes and meshes remain exact under unchanged policies. These
are local fixture measurements; Metal correctness smoke passes, but GPU kernel
performance was not measured.

## Bounded mesh processing

[Measured reference and contact reuse](mesh-processing-performance.md) reduces CPU
remesh and reduction latency on their retained fixtures, with exact reports and
geometry. QEM and quad-aware LOD chains now share immutable preparation while each
level reduces independently from the original source. The retained three-level
chains improved 1.46× and 1.57× against the prior source-preparation version, with
unchanged quality policies. Earlier allocation and quality-scoring experiments
without consistent gains were reverted.

[Deeper game-asset LOD diagnostics](deep-lod-assets.md) reach 180/120/66 triangles
from a 240-triangle pod and 324/296/296 from a 432-triangle housing at requested
75%/50%/25% targets. All six outputs pass full validation and protected-feature
audits; those checks do not establish visual quality. The housing's pinned vertices
make its two lower targets impossible. No kernel optimization was added in this pass.

[LOD diagnostics](lod-diagnostics.md) now expose cumulative and final-pass QEM/
quad-aware rejection counts, conservative target-feasibility proofs, and optional
sampled-quality assessment. Geometry validity, target attainment and supplied
quality thresholds are separate outcomes. Midpoint retains its existing behavior
and has no per-placement rejection counts. These additions do not alter reduction
policies or claim a performance improvement.

[Mesh quality inspection](mesh-quality.md) reports complete represented triangle
shape/edge statistics and optional sampled bidirectional reference distances.
These CPU diagnostics are not intersection audits or certified surface-error bounds.
[LOD reduction](game-assets.md#export-and-derived-meshes) offers explicit QEM and
quad-aware policies; the latter retains surviving authored quads without promising
all-quad topology. Existing midpoint requests remain compatible.
[Triangle remeshing](character-remesh.md) has optional guarded angle-improving flips
and frozen-reference curvature sizing, including authored-density refinement.
Length convergence and quality measurements are separate. These are ordinary
represented-mesh capabilities; they do not extend the precise feature stack.

## Modeling and precision paths

[Reusable subassemblies](subassemblies.md) retain named groups, origins,
nested copies, mounting sockets and linear/grid/radial group patterns. Structured
paths distinguish stable hierarchy locations from revision-scoped flat labels.
The three-hatch wall workflow (`artifacts/subassemblies/README.md`, archived) passes CPU
reference checks: one shared resize updates every hatch, while a socket offset
moves only the service module. Four source meshes support 31→43 visible leaves;
GLB hierarchy, private preview, selected clearances and recovery pass. Parts remain
separate, with deliberate stand-off and no mechanical-fit or motion-clearance claim.

[Closed-loop asset patterns](closed-asset-patterns.md) add cyclic count/spacing,
physical start offsets and explicit transported-frame seam closure, with no
endpoint duplicate. The oval-hatch workflow (`artifacts/closed-asset-patterns/README.md`, archived)
passes CPU reference checks for one width/height/count/offset edit: the plate and
seal regenerate, eight→twelve clips reuse an exact source, and cyclic gaps,
selected static clearances and recovery pass. Distances use sampled chords;
closure correction does not remove tangent corners. These remain separate parts,
without a weld, all-pairs clearance or finished mechanical-fit claim.

[Surface-driven asset instances and sockets](surface-asset-attachments.md) project
reusable parts onto count-checked target faces and derive local sockets for
existing snaps. Reports expose source identities, contact vertex triples, normals
and frames; private previews preserve published state. The
curved-cover workflow (`artifacts/surface-asset-attachments/README.md`, archived) passes
CPU reference checks as its bow changes: six fasteners and a bracket follow the
surface while both detail source documents remain exact. Selected clearances and
native recovery pass. These are independent parts with deliberate stand-off,
without an automatic weld, footprint fit or all-pairs collision guarantee.

[Curve-following asset patterns](curve-asset-patterns.md) place reusable parts on
named open curves or sampled paths, with count/spacing, margins and fixed-up or
transported frames. Source edits and placements publish atomically; station
reports expose distances, frames and source identities. The
curved-railing workflow (`artifacts/curve-asset-patterns/README.md`, archived) passes CPU
reference checks for a shared bend/spacing edit, five→seven unchanged-source
posts, selected gaps and recovery. Distances measure sampled chords. This fixture
has an intentional post/rail gap and does not establish joined geometry, all-pairs
clearance or GPU execution.

[Local asset patterns](asset-patterns.md) provide bounded linear/grid/radial
instances and absolute pivot rotations, with stable index membership and explicit
addition/removal previews. Scoped `asset_inspect_clearance` reuses the existing
CPU pair diagnostic. The adjustable vent workflow (`artifacts/asset-patterns/README.md`, archived)
passes CPU reference geometry, selected gaps and recovery; it uses a linear pattern,
while grid/radial placement is covered by focused tests. No GPU or performance
claim follows from this orchestration addition.

[Local part documents](local-parts.md) now keep ordinary programs, named outputs,
rigid instances and history in one asset checkpoint. Independent sources can
share local coordinates without staging. Scoped inspection, atomic part/placement
edits, undo/redo and native recovery are implemented. The recorded workflows (`artifacts/local-parts/README.md`, archived)
pass authored building checks and CPU/Metal creature checks; the building's old
staged-artifact comparison retains its original rounding discrepancy. Precise
parts and automatic welding are outside this interface.
[Shared asset parameters](parametric-assets.md) add explicit bounded expression
dependencies, ordinary program bindings, parametric translations/sockets and
read-only validated change previews. The recorded door/window resize (`artifacts/parametric-assets/README.md`, archived)
passes on explicit CPU reference with eight unchanged sources and exact native
recovery. They do not infer geometric constraints.

[Three practical asset trials](asset-modeling-trials.md) exercise the existing APIs
on a vented housing, an editable door/window wall and a creature head. Building
and head assemblies complete with native recovery; housing geometry passes but
its original GLB precision gate fails. Two trials require explicit assembly
placement for intentionally overlapping parts. Intersection guidance and focused
`profile` / `game_surface` discovery now address the observed routing friction;
geometry guards are unchanged. This pass is CPU-reference-only and makes no
production-appearance or performance claim.

[Local topology cleanup](local-topology-cleanup.md) adds authored-target mixed-face
edge contraction and curved triangle rotation with explicit motion/surface bounds.
The forearm workflow passes eight stages with exact CPU-reference/Metal mesh
agreement and native reopening. Retained evidence (`artifacts/local-topology-cleanup/summary.json`, archived)
records 33 focused CPU tests plus the paired workflow. Both edits are explicitly
shape-changing; protected metadata, incompatible charts, invalid topology and
intersections reject. Historical collapse, flip and vertex-merge operations retain
their contracts. The workflow is an open faceted patch without thickness or a
rendered appearance claim; optimization remains paused.

[Surface triangle cutting](surface-triangle-cutting.md) adds edge splits and
explicit open/closed paths across stored quad folds, with named inside/outside
regions and preserved physical-triangle fields. The shoulder workflow passes
seven stages with exact CPU-reference/Metal mesh agreement and native reopening;
evidence (`artifacts/surface-triangle-cutting/summary.json`, archived) records 38 focused
CPU tests plus the paired workflow. The existing inset guard rejects refining
the boundary before the authored width; the accepted sequence insets first and
then refines, with source and dimensions unchanged. This is an open faceted patch,
without thickness or a rendered appearance claim.

The [armor panel workflow](armor-plate-modeling.md) composes explicit ordered
vertex connections, exact-vertex knife cuts and physical-triangle surface
refinement with inset and extrusion. Its five stages match exactly on CPU
reference and Apple M5 Pro / Metal; both native checkpoints reopen exactly.
Retained evidence (`artifacts/armor-plate-primitives/summary.json`, archived) records
32 focused CPU tests plus the paired workflow. Historical `knife_path` and
`subdivide_faces` keep their original contracts. This pass adds ordinary modeling
capabilities, with optimization paused; the open plate does not establish solid
thickness or general warped-face cutting.

Ordinary modeling uses represented f32 positions, bounded operations and editable
Scalar programs. Construction, topology editing, mechanical features, characters,
environment tools and export have individual contracts in the [feature index](README.md).
No single workflow establishes arbitrary topology support or general modeling parity.

The separate [precise document](precise-modeling.md) uses f64 logical positions and
anchored recipes, with a deliberately narrower operation set and separate recovery
commands. Entry widens the stored ordinary f32 source exactly; it cannot recover
precision already lost. Preserve authored f64 arithmetic and source coordinates.

| Workflow | Accepted scope and remaining boundary | Retained evidence |
| --- | --- | --- |
| Original dimensional panel construction | The unchanged original constructs on CPU reference and Metal with exact mesh agreement in the opt-in precise path. Ordinary world-f32 construction still rejects; construction does not pass the surface-fidelity gate. | Precise boundary (`artifacts/precise-modeling-boundary/README.md`, archived) |
| Explicit precise canopy solid | Both original parameter sets pass shelling, rigid placement, recovery and independent geometry/export checks on CPU reference and Metal. Ordinary-f32 shelling still rejects under its original precision bounds. Each parameter set is rebuilt across an explicit bake/precise boundary. | Canopy report (`artifacts/precise-surface-solids/README.md`, archived), exact summary (`artifacts/precise-surface-solids/canopy/summary.json`, archived) |
| Editable precise canopy stack | A single precise document passes **thickness-only 0.1 → 0.12 → 0.1** on the original baseline, including preview, native reopening and history. The immutable source and unrelated parts remain fixed. This is not the older multi-control canopy edit or a live precise Scalar program. | Feature-stack report (`artifacts/precise-feature-stack/README.md`, archived), exact summary (`artifacts/precise-feature-stack/canopy/summary.json`, archived) |
| Precise original enclosure | Authored f64 profile construction and a persistent combined wall/height/draft cycle pass CPU reference and Metal, including recovery and exact baseline restoration. The changed volume error is 5.684341886080802e-14 under the unchanged 2e-6 gate. Ordinary f32 construction retains its prior limitation. | Precise profile-solid report (`artifacts/precise-profile-solids/README.md`, archived), paired original cycle (`artifacts/precise-profile-solids/workflow/combined-controls-paired-equality.json`, archived) |
| Editable precise solid details | The original enclosure passes its combined wall/height/draft cycle with a connector opening, recessed panel, two integrated pads and outer rim chamfer on CPU reference and Apple M5 Pro / Metal. Batched controls preserve the original source and fixed triangle domains; returned native files reopen byte-exactly within the unchanged 64 MiB limit. Support remains bounded to planar disks, parallel through exits and supported straight rim walls. | Detailing report (`artifacts/precise-solid-detailing/README.md`, archived), exact paired summary (`artifacts/precise-solid-detailing/summary.json`, archived) |
| Editable precise rounded details | That same source/control cycle passes with a capsule connector, rounded recess, blended boss tops/bases and segmented outer lip on CPU reference and Apple M5 Pro / Metal. Radius and sample-count edits restore exact baseline geometry/fields/roles; all checkpoints stay within 64 MiB. Rounded detail patches are bounded concentric samples; sharp rim corners use miter joins, without spherical or general rolling-ball support. | Rounded report (`artifacts/precise-rounded-detailing/README.md`, archived), exact paired summary (`artifacts/precise-rounded-detailing/summary.json`, archived) |
| Precise revolutions, sweeps and matched lofts | Bounded authored f64 revolution, hollow profile sweep, matched multi-section loft and open-section sweep pass a persistent bent-intake edit cycle on CPU reference and Apple M5 Pro / Metal, including recovery and exact canonical baseline restoration. The five components include a shelled rail and mounting plate; fixed 0.125 interface gaps remain. Authored section clearances bound compensated precision, including uncapped loops and open hairpins. Its separated-assembly scope is historical; the connection milestone below establishes the joined duct. Analytic smooth-surface and performance acceptance remain unclaimed. | Constructor report (`artifacts/precise-constructors/README.md`, archived), exact paired summary (`artifacts/precise-constructors/summary.json`, archived) |
| Precise boundary connections | All four frozen connection cases pass 24 edit/recovery stages on CPU reference and Apple M5 Pro / Metal. The original constructor intake retains its exact 16→24→16 collar cycle, eight-corner elbow, original dimensions/source surfaces and declared gap endpoints; added outer/inner strips join collar, elbow and transition into one closed hollow duct. Rail and mounting plate stay separate: three components total. Source corners/fields and physical diagonals are preserved; midpoint-stitch controls verify explicit bounded movement separately. The largest actual native state is 50,609,618 bytes; complete returned state uses compact JSON without pruning history or raising the 64 MiB limit. | Connection report (`artifacts/precise-connections/README.md`, archived), exact paired summary (`artifacts/precise-connections/summary.json`, archived) |
| Precise convex solid union | Two convex solids fuse with private editable tool placement. A two-state angled bracket passes independent geometry/field checks with exact CPU/Metal meshes and exports; six focused tests cover geometry, API and one native roundtrip. Coplanar/contact-only/containment and concave operands remain unsupported. | Union report (`artifacts/precise-solid-union/README.md`, archived), exact summary (`artifacts/precise-solid-union/summary.json`, archived) |
| Precise plane and convex profile cuts | Three small fixtures pass full CPU/Metal recovery. The original intake baseline passes recovery; changed geometry, fields, export, initial checkpoints and eight invalid-command published-state checks pass. Changed full-native recovery, undo/redo and returned-intake continuation remain incomplete. | Cutting report (`artifacts/precise-cutting/README.md`, archived), exact summary (`artifacts/precise-cutting/summary.json`, archived) |
| Drafted, stepped and hollow profile solids | Original enclosure cases and the wall edit pass CPU/Metal geometry and recovery checks. Overall acceptance remains partial: the combined wall/height/draft edit misses its frozen volume gate because of represented f32 error. | Profile-solid verification (`artifacts/profile-solid-construction/verification.md`, archived), precision diagnostic (`artifacts/profile-solid-construction/precision-diagnostic.json`, archived) |

Precise feature stacks retain authored profile-solid, revolution, sweep and loft parameters,
planar/rounded detail and rim controls, cutting parameters, shell thickness/weights and proper rigid placement,
regenerating the complete sequence
atomically from immutable sources. [Profile constructors](precise-profile-solids.md)
retain authored f64 boundaries without passing through ordinary f32 geometry;
same-kind edits replace height/draft or complete stations/wall/floor parameters.
Detail footprints can change with fixed corner counts and targets; coupled updates
use bounded `edit_batch`. Changing an upstream constructor profile or captured mesh source, inserting/removing features,
general expression parameters
and conversion to ordinary programs remain outside the [stack contract](precise-feature-stack.md).
The earlier sharp-detail milestone passes 56 focused Rust tests, 363 Python tests, strict
workspace Clippy and reference/Metal smoke. The full workspace runtime suite was
not rerun. A static decoded-export preview was reviewed separately; browser visual
acceptance is unexecuted. See the retained report for failed attempts and exact scope.
The rounded milestone passes 16 focused Rust tests, 374 Python tests, strict
release workspace/all-target Clippy and ten byte-exact old checkpoint reopenings.
Its complete workspace regression passes 2,344 tests across 452 groups, with six
existing manual diagnostics ignored and successful doc-test groups for six crates.
Static decoded-export views and fixed-scale
detail closeups were reviewed separately; browser and material/UV appearance
acceptance remain unexecuted. Exported f32 volume remains a separate diagnostic.

The connection milestone passes the complete frozen-source workspace run: 2,386
tests across 454 groups, with six existing manual diagnostics ignored and
successful doc-test groups for six crates. Its four paired CPU/Metal workflows
pass all 24 stages, and 395 Python tests, strict Clippy and formatting pass.
See the connection report (`artifacts/precise-connections/README.md`, archived) for exact
source, executor, review and recovery scope.

The cutting workspace remainder passes 2,408 tests, with six ignored diagnostics
and one stale capability assertion excluded. Its exact test-only correction and
targeted rerun passed and are recorded separately; overlapping checks are not added into a
unique-test total. Full original-intake recovery acceptance remains incomplete.

Precise GLB export checks local f32 positions plus serialized placement transforms
under mathematical f64 node evaluation. Its separate f32-consumer diagnostic does
not certify arbitrary game-engine world arithmetic. See the [export contract](precise-surface-solids.md#explicit-game-export)
and the retained canopy report for exact errors and tolerances.

## Panel and Y surface fidelity remains open

Bounded finishing and fitting operations are implemented and separately tested.
Their operation/recovery checks do not establish acceptance of the original panel
or independent Y surface. The unchanged one-pass subdivision quality gates remain
separate from CPU/Metal mesh agreement.

| Attempt | Recorded outcome | Retained evidence |
| --- | --- | --- |
| Local precise finishing | Original composed panel rejects at the strict fold guard; smaller-motion private candidates still fail quality. Y operation/recovery checks pass, but all 16 frozen fidelity metrics fail, including samples supported entirely by fixed controls outside the local domain. | Finishing outcomes and exact diagnostic links (`artifacts/precise-junction-finishing/README.md`, archived) |
| Broader reference-guided reconstruction | Original panel rejects conflicting shared-corner frame targets. Expanded Y fitting times out during CPU inspection on both configured executors; prepare and candidate quality checks are unexecuted. | Reconstruction outcomes (`artifacts/reference-guided-reconstruction/README.md`, archived), Y terminal summary (`artifacts/reference-guided-reconstruction/y/final-summary.json`, archived) |
| Independent orientation fitting | All four CPU/Metal-configured jobs exhaust their 600-second fitting window and cancel with exact source meshes/revisions unchanged. No candidate is published; new-candidate recovery and frozen quality gates are unexecuted. | Orientation report (`artifacts/orientation-surface-fitting/README.md`, archived), exact summary (`artifacts/orientation-surface-fitting/summary.json`, archived) |

Cancelled or timed-out fits do not prove geometric infeasibility. These diagnostic
jobs perform CPU planning, including Metal-configured sessions; they provide no
candidate GPU construction evidence. Continuous surface fidelity, analytic tangent
continuity and the production closed-solid workflow for these fixtures remain
unfinished. The [implementation plan](implementation-plan.md) tracks further work.

## Execution and evidence limits

Topology planning, exact Booleans, remeshing, PBR synthesis/baking, character rigging,
`MOLDPAK1` serialization, and runtime streaming/animation execute on the **CPU**
(`crates/mesh-model`, `crates/mesh-render`, `crates/mold-runtime`). `crates/mesh-gpu`
WGSL shaders (`modeling.wgsl`, `precise.wgsl`) execute bit-exact affine and Knuth
`TwoSum` vertex materialization before CPU readback and validation. There is no silent
CPU executor fallback. Retained GPU validation uses Apple M5 Pro / Metal; general
cross-backend portability (including Vulkan/DX12) and a polygon-modeling GPU scaling
advantage remain unestablished.

The [Blender comparison](blender-comparison.md) covers bounded native BMesh operators
and policy differences (correctness only; no timing or parity claim). Recorded Era-1
blind AI-agent trials against headless Blender 5.1.1 are documented in
[agent modeling benchmarks](agent-modeling-benchmark.md). Use
[CONTRIBUTING.md](../CONTRIBUTING.md) for current checks; preserve retained fixtures
and use fresh ignored `artifacts/local/` paths for new outputs.
