# Geometry — an AI-first mesh kernel in Rust

An experimental, owned mesh modeling stack for agents: typed operations, semantic
selections, editable construction programs, and atomic edits with inspectable results.
Rust owns the geometry algorithms and document system; WGSL runs the GPU computation.
Blender and external geometry kernels are not runtime dependencies.

**Current focus: core modeling capabilities. Optimization is paused.** The architecture
is GPU-first, but the modeling path currently plans topology on the CPU, constructs
geometry through GPU recipes, then reads back and validates before publication.
Boolean clipping and operand placement also run on the CPU; named-body construction
steps use the configured executor. There is no silent CPU execution fallback and no established general GPU scaling advantage.

## What works

| Area | Implemented capabilities | Main limits |
| --- | --- | --- |
| Constructors | Plane, box, cylinder, sphere, cone, frustum, torus, capsule; quad grids, segmented boxes, discs/rings, wedges, icospheres, ribbons, cubic variable sweeps, multi-span arbitrary-profile sweeps with named holes | Explicit polygonal sampling and per-constructor budgets |
| Profiles and surfaces | Rounded/slot/polygon profiles, named holes, offsets, hollow extrusion, revolve, open/closed sweep, loft | Topology-preserving miter offsets; explicit path sampling; matched loft boundaries |
| Local modeling | Attributed extract/duplicate/separate, conforming regional cuts, corner connects, region inset/extrusion, bridge/split/flip/collapse/delete, chamfers, orthogonal/prismatic fillets, convex local bevel networks, bounded convex/concave prismatic bevels, rectangular, shaped and edited opening rims, connected chamfer junctions, matching panel seats/covers/gaskets, fitted curved panels, bend/taper/twist, lattice FFD and vertex conforming with explicit normal policies, curved-region edits and projected surface cuts | Operation-specific topology, field and geometry audits |
| Quads and shading | Loop/ring queries, planar and explicit curved reprofile cuts/slides, dissolve, stored quad diagonals, split normals | Ordinary polygons are planar; explicit warped quads have bounded folds |
| Repetition and joining | Mirror, welded mirror, linear/radial arrays, curve-following and surface-attached copies, boundary weld, atomic mesh stitch, unequal-loop bridge, boundary caps, attributed solidify, profiled shell rims | Explicit tolerances and topology contracts; arrays do not weld implicitly |
| Solid operations | Concave-input CSG, plane cut/cap/bisect, named bodies; axial and face-local screw features | Closed oriented inputs; bounded clipping and f32 conversion |
| Game shape/attributes | Falloff transforms, flatten, relax, seeded displacement, UV projection/packing/trim alignment, pinned conformal solves, stitching, density atlases, UV1, corner colors, explicit generated bevel charts, tangent frames | Bounded seam charts and harmonic/LSCM solves; selected-triangle overlap audits |
| Derived game assets | Seam-aware LODs, compound collision, GLB PBR/textures, named reusable assemblies, rigid hierarchy/joints/clips | CPU derivation; target counts can be protected; explicit proxies do not fit themselves |
| Subdivision | Catmull–Clark refinement, support-loop workflows, normalized fractional crease masks with explicit decay | One pass per operation; complete components; no limit-surface evaluation |
| Documents | Parameters, named outputs, previews, atomic commit, undo/redo, native save/load | Full replay and snapshot history; generated IDs change on regeneration |
| Inspection | JSONL commands and generated schemas, queries, ray/nearest hits, OBJ import/export, GLB export, complete mesh/shading reads, standalone HTML viewer | Native checkpoints retain editable intent; OBJ does not |

The newest [connected edge-finishing tools](docs/connected-edge-finishing.md) add
connected convex/reentrant chamfers with explicit junctions and terminations, and
edited opening rims that traverse subdivided walls and finish both bore ends.
The chamfer and rim bounds remain explicit; optimization is paused.

The [shaped opening and panel-seat tools](docs/shaped-openings-panel-seats.md)
add concave profile offsets with holes, sampled polygonal aperture rims, and
matching stepped seats, covers and gaskets from one outline. Explicit profile
append supports composing several independent profile-derived parts. Their separate
operations preserve the existing convex-offset and rectangular-rim contracts.

The [opening and fitted-panel tools](docs/openings-fitted-panels.md) add
complete rectangular port rims, projected closed panels with independently bounded
triangle separation, and explicit generated-chart policies for attributed bevels.
Read-only fitted-panel inspection exposes contacts, local offsets and separation bounds.

The [finished-asset editing tools](docs/finished-asset-editing.md) add bounded
nonconvex prismatic bevels, curved-quad support editing and reprojected surface
attachments with readable contacts and explicit mounting clearance.

The [shell finishing tools](docs/shell-finishing.md) add attributed solidify,
profiled sheet shells, hollow multi-span conduits and curve-following component copies.
The [curved surface detailing tools](docs/curved-surface-detailing.md) add
connected curved-region inset/depth, crease-aware conforming policies and diagnostics,
projected polyline traces and topology cuts, and multi-span polygon-profile sweeps.
The [curved hard-surface tools](docs/curved-hard-surface.md) add fractional
crease refinement, bounded lattice deformation and vertex conforming, convex
local bevel networks, pinned conformal UV charts, stitching and density-aware atlases.
The [articulated game asset tools](docs/articulated-game-assets.md) add
attributed region extraction/cutting, multiple prismatic corner fillets, curved disk
UV charts and diagnostics, rigid hinge/slider hierarchies and animation clips.
The [modular game asset tools](docs/modular-game-assets.md) add segmented quad
bridges/grid fill, variable cubic cables, connected planar UV charts, MikkTSpace and
external textures, explicit attribute transfer, named part/socket assemblies and
compound convex collision. Assembly manifests resolve current named selections
read-only and remain separate from document history. The [game asset tools](docs/game-assets.md) cover surface construction,
joining/thickness, local shape edits, texture coordinates, colors and game export.
The [angled modeling tools](docs/angled-modeling.md) and
[mechanical modeling tools](docs/mechanical-modeling.md) remain available for solid
features and rounded edges. Input schemas, selection contracts, limits and output
roles are discoverable through the API. Game modeling still uses CPU planning and
GPU recipe materialization; LOD, collision and export are explicitly CPU utilities.

See the [documentation index](docs/README.md) for exact contracts and examples.
“AI-first” describes the explicit command and recovery interface; this project does
not yet have a measured agent-success advantage over a Blender wrapper or its own MCP server.

## Quickstart

Install [Rust through rustup](https://rustup.rs/). The checkout pins Rust **1.98.1**,
including rustfmt and Clippy, in `rust-toolchain.toml`; Cargo resolves dependencies
from `Cargo.lock`. GPU execution requires a compatible compute adapter. The tested
hardware is **Apple M5 Pro / Metal**; other backends are not yet validated.

From the repository root:

```sh
cargo build --release -p mesh-cli
cargo run --release -p mesh-cli -- demo --out artifacts/local-demo
```

Open `artifacts/local-demo/viewer.html` in a browser. The demo also writes an editable
`document.json`, `model.obj`, and `report.json`. It checks a box → extrude → inset
workflow, rejection of an invalid edit, undo/redo, and save/reopen. `artifacts/local-demo/`
is ignored by Git; recorded acceptance outputs elsewhere in `artifacts/` are retained.

Run a JSONL session (one request and one response per line):

```sh
cargo run --release -p mesh-cli -- run < docs/examples/modeling.jsonl
```

To inspect available operations, send `{"command":"capabilities"}` to `mesh-cli run`.
Send `{"command":"schema"}` for generated input schemas and semantic contracts.
For explicit CPU diagnostic execution, append `--reference` to `run` or `demo`.
The [protocol guide](docs/modeling-foundation.md) explains revisions, selections,
preview/commit and failure handling; [programs](docs/parameterized-modeling.md)
provide parameterized construction without hard-coded entity IDs.

## Verification

```sh
# No GPU needed
cargo test --release -p mesh-core -p mesh-reference -p mesh-model -p mesh-document

# Requires an actual GPU; unavailable adapters fail, rather than silently skip
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

The [connected-edge finishing milestone](artifacts/connected-edge-finishing/verification.md)
passed **574 workspace tests, zero failures and one existing ignored manual
diagnostic**, plus strict Clippy and formatting. Its armored hatch exercises mixed
convex/reentrant chamfer junctions and double-ended segmented bore rims across
four reusable parts and seven instances (614 triangles). Actual GPU/reference
geometry and UVs match exactly before and after resize; full native continuation,
independent geometry/export audits, glTF validation and Godot 4.7 import pass.
The API now exposes 19 schemas, 64 operation contracts and 36 game contracts.

The preceding shaped-opening milestone passed **544 tests, zero failures and one existing
ignored manual diagnostic**, with strict Clippy and formatting passing.

The [equipment-enclosure workflow](artifacts/shaped-openings-panel-seats/verification.md)
validates concave offsets, shaped slot rims and a matching seat/cover/gasket across
seven reusable parts and ten instances (672 triangles). GPU/reference positions
and both UV channels match exactly before and after parameter changes. Independent
fit/volume audits, glTF validation and actual Godot 4.7 import pass. The API exposes
19 schemas, 62 operation contracts and 36 game contracts.

The openings/fitted-panels milestone passed **504 workspace tests, 0 failed,
1 existing ignored manual diagnostic**, plus strict Clippy and formatting. All
19 schemas, 58 operation contracts and 36 game contracts were discoverable through
the API at that revision. The seven-part, 940-triangle cosmetic receiver validates complete opening
rims, two fitted curved panels, attributed rail bevels and projected fasteners.
Independent closest-feature distances certify the panel gaps, and analytic volume
and profile checks verify the opening. GPU/reference maximum position difference
is 1.79e-7 under the unchanged 2e-6 policy; both UV channels match exactly. Khronos
reports zero errors/warnings and actual Godot import passes. See
[opening/panel verification](artifacts/openings-fitted-panels/verification.md) for
reproducible checks, final-build replay and bounded contracts. Optimization remains paused.

The finished-asset editing milestone passed **476 workspace tests, 0 failed,
1 existing ignored manual diagnostic**, plus strict Clippy and formatting. All
18 schemas, 56 operation contracts and 36 game contracts were discoverable through
the API at that revision. The robot forearm validates local convex/concave bevels, curved quad
support editing and six surface-mounted details through parameter replay, native
reopening and GPU/reference comparison (maximum position difference 2.98e-7
under the unchanged 2e-6 policy). Its four assembled instances total 896 triangles;
Khronos reports zero errors/warnings and actual Godot import passes. See
[finished-asset verification](artifacts/finished-asset-editing/verification.md) for
reproducible evidence and bounded contracts. Optimization remains paused.

The shell-finishing milestone passed **460 workspace tests, 0 failed, 1 existing
ignored manual diagnostic**, plus strict Clippy and formatting. Eighteen schemas,
52 operation contracts and 36 game contracts were discoverable at that revision. The shoulder workflow
verifies attributed shell rims, a hollow conduit and seven seated curve-following
fasteners through parameter replay, native reopening, GPU/reference comparison,
Khronos validation and actual Godot import. Maximum position difference is
4.77e-7 under the unchanged 2e-6 policy; UV channels match exactly. See
[shell-finishing verification](artifacts/shell-finishing/verification.md) for the
four-part, 1,576-triangle asset, reproducible checks and bounded claims.

The curved hard-surface milestone records **410 workspace tests passed, 0 failed,
1 existing ignored manual diagnostic**, followed by focused UV, tangent and JSONL
regression checks after review fixes. Strict workspace Clippy and formatting pass.
Sixteen schemas, 46 operation examples and 36 game contracts were discoverable at that revision.
The helmet workflow exercises editable crease/lattice controls, conforming,
bevels, two UV channels, regeneration, persistence, articulated export and Godot
import. See [curved hard-surface verification](artifacts/curved-hard-surface/verification.md)
for measured GPU/reference tolerances, independent export checks and bounded claims.

The previous articulated game-asset milestone passed **386 tests, 0 failed, 1 existing
ignored manual diagnostic**, plus strict workspace Clippy and formatting. Sixteen
schemas and 33 game contracts were discoverable at that revision. Independent Godot import checks, with animation key reduction disabled, verify
rigid animation, fixed hinge pivots and attached collision; one axis-parallel physics
ray mismatch is retained as a known negative case. See
[articulated verification](artifacts/articulated-game-assets/verification.md) for
the crate workflow, exact bounds and engine-import evidence.

The previous modular game-asset milestone recorded **362 tests**, with one existing ignored
manual diagnostic, plus strict workspace Clippy and formatting. The doorway
matches GPU/CPU meshes and GLB bytes, preserves attributes through parameter
regeneration and save/reopen, and keeps its collision aperture open. Khronos
validation reports zero errors/warnings. Thirteen schemas and 27 game contracts
were discoverable at that revision. See [modular verification](artifacts/modular-game-assets/verification.md)
for evidence, bounded contracts and final follow-up checks.

The previous game asset checkpoint recorded **334 passed, 0 failed, 1 ignored**
(the pre-existing manual Metal diagnostic). Game-specific model, document, CLI and
GPU tests were rerun after review. Strict Clippy and formatting pass. The game kit
matches the explicit CPU mesh exactly, including attributes, and survives parameter
changes, rejection, undo/redo and native reopening. Rock LODs reach 80→60→40 triangles.
Both GLBs pass Khronos validation with zero errors and zero warnings. Eight generated
schemas and all 43 operation examples pass independent schema validation; 22 game
contracts were discoverable through the API at that revision.
[Game verification](artifacts/game-assets/verification.md) ·
[Workspace tests](artifacts/game-assets/validation/workspace.log) ·
[Final game tests](artifacts/game-assets/validation/targeted-final.log).
The [previous 316-test checkpoint](artifacts/angled-modeling/verification.md)
retains the angled duct, concave CSG, face-local feature and partial fillet evidence.
The [previous 302-test checkpoint](artifacts/mechanical-modeling/verification.md)
retains the enclosure/lid and mechanical feature evidence.
The [previous 286-test checkpoint](artifacts/modeling-primitives/verification.md)
retains hollow-body, gasket, chamfer and deformation workflow evidence.
The [previous 270-test checkpoint](artifacts/composable-bracket/verification.md)
retains the composable-solid bracket workflow evidence.
The [earlier 259-test checkpoint](artifacts/solid-modeling-verification/report.json)
retains the preceding loft, Boolean, repetition and subdivision workflow evidence.

Examples include a [hollow tapered duct](artifacts/loft-duct/report.json),
[mirror/arrays and subdivision](artifacts/repetition-subdivision/report.json),
[Boolean solids](artifacts/solid-booleans/report.json),
[mounting plate](artifacts/mounting-plate/verification.md), and
[bent hollow tube](artifacts/bent-hollow-tube/verification.md).
Recorded drivers refuse to overwrite evidence; use the integration tests for routine
reruns. See [contributing](CONTRIBUTING.md) for evidence and validation conventions.

## Workspace

| Crate | Responsibility |
| --- | --- |
| `mesh-model` | Owned logical polygons, primitives, operations, queries, validation, OBJ and CPU recipe oracle |
| `mesh-document` | Typed selections, transactions, parameters, replay, history and persistence |
| `mesh-cli` | GPU-default JSONL interface, inspection, exports and demo |
| `mesh-gpu` | GPU modeling recipes and separate resident triangle/candidate experiments |
| `mesh-core` | Triangle prototype data, exact predicates, validation and scoring contracts |
| `mesh-reference` | Independent CPU triangle mutation and candidate controls |
| `mesh-prototype` | Reproducible experiment runners |

The logical modeling path and resident triangle experiments are separate implementations.
The proposed arena/patch storage and fully resident document workflow remain unfinished.

## Design and performance evidence

Start with the [architecture](docs/architecture.md), [implementation plan](docs/implementation-plan.md),
and [research notes](docs/research-notes.md). These distinguish current capabilities
from target contracts and unclosed milestone gates.

Recorded experiments show a shared-storage memory advantage, but not a sustained win
against the matched parallel CPU. At 131,072 faces / 128 candidates, the twenty-trial
confirmation measured median totals of **4.88 ms parallel CPU**, **5.62 ms fresh GPU**,
and **5.15 ms reused GPU with active scheduling**. GPU tails were also worse.
These are historical measurements for that workload, not a model-edit latency promise.
The [profiling and reuse report](docs/reuse-profiling-benchmark.md) retains controls,
failed/missing timestamp evidence and all trials. Further optimization is on hold.
