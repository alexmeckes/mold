# Geometry — an AI-first mesh kernel in Rust

An experimental, owned mesh modeling stack for agents: typed operations, semantic
selections, editable construction programs, and atomic edits with inspectable results.
Rust owns the geometry algorithms and document system; WGSL runs the GPU computation.
Blender and external geometry kernels are not runtime dependencies.

**Current focus: core modeling capabilities. Optimization is paused.** The architecture
is GPU-first, but the modeling path currently plans topology on the CPU, constructs
geometry through GPU recipes, then reads back and validates before publication.
Subdivision stencils, Boolean clipping and operand placement also run on the CPU; named-body construction
steps use the configured executor. There is no silent CPU execution fallback and no established general GPU scaling advantage.

## What works

| Area | Implemented capabilities | Main limits |
| --- | --- | --- |
| Constructors | Plane, box, cylinder, sphere, cone, frustum, torus, capsule; quad grids, segmented boxes, discs/rings, wedges, icospheres, ribbons, cubic variable sweeps, multi-span arbitrary-profile sweeps with named holes | Explicit polygonal sampling and per-constructor budgets |
| Profiles and surfaces | Rounded/slot/polygon profiles, named holes, offsets, hollow extrusion, revolve, open/closed sweep, loft | Topology-preserving miter offsets; explicit path sampling; matched loft boundaries |
| Local modeling | Zero-tip bevels, 2:1 all-quad bridges, pinned quad-collar resampling, faceted physical support offsets, variable-width profile bevels, surface-matched bridges/fills, quad-preserving weighted shells, authored three-port junctions, attached multi-section lofts, nonplanar quad patches, vertex-weighted shells with holes, angled custom-profile rim bevels, attached cubic boundary extrusion, open-chain physical offsets, authored stepped rim bevels, anchored guided quad patches, internal support-loop offsets, pinned boundary resampling, curved quad bridges, developable surface wireframes, attached planar edge-loop offsets, connected planar wireframes, sampled convex trihedral corner rounding, sphere/ellipsoid shaping, signed vertex normal offsets, circle/ellipse loop shaping, pinned arc-length spacing, attached spin/screw extrusion, explicit polygon triangulation and triangle-pair quads, bounded vertex slides, local edge/vertex fan rips, selective conforming triangle/quad face subdivision, individual face inset and normal/scale extrusion, field-preserving vertex/edge/face dissolve, planar surface-space knife paths, conforming edge subdivision, target vertex welds, planar vertex truncation, segmented boundary and scale/twist region extrusion, attributed extract/duplicate/separate, conforming regional cuts, corner connects, region inset/extrusion, bridge/split/flip/collapse/delete, chamfers, orthogonal/prismatic fillets, convex local bevel networks, bounded convex/concave prismatic bevels, rectangular, shaped and edited opening rims, connected chamfer junctions, sampled rounded connected bevel networks, profile-driven pockets and paired-face through-openings, pocket/lip finishing, integrated raised profiles, open/closed path grooves/ribs, attached straight-edge flanges, integrated body seats/covers/gaskets, matching standalone panel seats, fitted curved panels, bend/taper/twist, lattice FFD and vertex conforming with explicit normal policies, curved-region edits and projected surface cuts | Operation-specific topology, field and geometry audits |
| Quads and shading | Loop/ring queries, planar and explicit curved reprofile cuts/slides, dissolve, stored quad diagonals, split normals | Ordinary polygons are planar; explicit warped quads have bounded folds |
| Repetition and joining | Mirror, welded mirror, linear/radial arrays, curve-following and surface-attached copies, boundary weld, atomic mesh stitch, unequal-loop bridge, boundary caps, attributed solidify, profiled shell rims, atomic face-local feature patterns | Explicit tolerances and topology contracts; arrays do not weld implicitly |
| Solid operations | Concave-input CSG, plane cut/cap/bisect, named bodies; axial and face-local screw features | Closed oriented inputs; bounded clipping and f32 conversion |
| Game shape/attributes | Falloff transforms, flatten, relax, seeded displacement, UV projection/packing/trim alignment, pinned conformal solves, stitching, density atlases, UV1, corner colors, explicit generated bevel charts, tangent frames | Bounded seam charts and harmonic/LSCM solves; selected-triangle overlap audits |
| Character modeling | Connected soft selection/masks/pins, volume-constrained relaxation, replayable symmetry and sculpt strokes, local quad-edge rotation, connected projected strips/bridges/fills, protected local triangle remeshing, intrinsic surface cuts, curve-guided pinch/flatten/clay, hard-handle ARAP, authored quad pole junctions, physical surface bands, irregular-boundary quad fills, authored density fields, volume-preserving handles | Edge-graph distance; bounded closed-volume solve; authored quad topology; bounded triangle patches, no automatic quad retopology |
| Deforming characters | Weight paint/smooth/mirror with locks, barycentric transfer, sparse/corrective morphs, pose diagnostics, skinned/morph GLB and STEP clips | Explicit revision/content-scoped definitions; linear blend skinning, up to four influences; sampled pose checks |
| Derived game assets | Seam-aware LODs, compound collision, GLB PBR/textures, named reusable assemblies, rigid hierarchy/joints/clips | CPU derivation; target counts can be protected; explicit proxies do not fit themselves |
| Subdivision | Catmull–Clark refinement, support loops, fractional crease masks, nondestructive cage evaluation, multiresolution detail, explicit frame transport and selected-surface reprojection | Bounded sampled levels; fixed correspondence for transport; explicit replacement fitting; no limit-surface evaluation |
| Documents | Parameters, named outputs, live component selections, previews, atomic commit, undo/redo, native save/load | Full replay and snapshot history; generated IDs change on regeneration |
| Inspection | JSONL commands and generated schemas, queries, ray/nearest hits, OBJ import/export, GLB export, complete mesh/shading reads, standalone HTML viewer | Native checkpoints retain editable intent; OBJ does not |

See the [documentation index](docs/README.md) for operation guides and exact limits.
“AI-first” describes the explicit command and recovery interface; agent-success
comparisons remain unmeasured.
The [Blender comparison suite](docs/blender-comparison.md) separately checks bounded
geometry, topology and attribute behavior against native BMesh operators.

## Start here

Install [Rust through rustup](https://rustup.rs/). The checkout pins **Rust 1.98.1**
with rustfmt and Clippy; use the committed `Cargo.lock`. Run from the repository root.

```sh
cargo build --release -p mesh-cli
cargo run --release -p mesh-cli -- run --reference < docs/examples/modeling.jsonl
```

`run` consumes one JSON request per line and returns one JSON response per line.
`--reference` explicitly chooses CPU diagnostic execution. Without it, commands use
GPU execution and require a compatible compute adapter; the tested hardware is
**Apple M5 Pro / Metal**. Other backends are not yet validated.

For a GPU demo with an editable checkpoint, OBJ, report and standalone HTML viewer,
choose a fresh directory under ignored `artifacts/local/`:

```sh
cargo run --release -p mesh-cli -- demo --out artifacts/local/my-demo
```

Open `artifacts/local/my-demo/viewer.html`. The report names the actual backend.
Add `--reference` for the CPU diagnostic demo. Session exports require existing parent
directories; `demo --out` creates its directory.

For agent or client work, read the [agent guide](docs/agent-guide.md) first. Discover
the current surface with `{"command":"capabilities"}`, fetch one operation with
`{"command":"describe_operation","operation":"extrude"}`, or request the full
schema bundle with `{"command":"schema"}`. Use `run --reference` for discovery
without a GPU. The [protocol guide](docs/modeling-foundation.md) covers execution and
transactions; [programs](docs/parameterized-modeling.md) keep construction editable
through named, count-checked dependencies.

## Repository map

| Location | Responsibility |
| --- | --- |
| [`mesh-model`](crates/mesh-model/README.md) | Logical polygons, primitives, operation planning, queries, validation, OBJ and CPU recipe oracle |
| [`mesh-document`](crates/mesh-document/README.md) | Typed selections, atomic transactions, parameters, replay, history and persistence |
| [`mesh-cli`](crates/mesh-cli/src/protocol.rs) | GPU-default JSONL requests, inspection, exports and demo |
| [`mesh-gpu`](crates/mesh-gpu/README.md) | GPU modeling recipes and separate resident triangle/candidate experiments |
| [`mesh-core`](crates/mesh-core/src/lib.rs), [`mesh-reference`](crates/mesh-reference/src/lib.rs) | Triangle prototype contracts and independent CPU controls |
| [`mesh-prototype`](crates/mesh-prototype/src/main.rs) | Historical experiment runners |
| [`docs/`](docs/README.md), [`artifacts/`](artifacts/), [`benchmarks/`](benchmarks/) | Contract guides, retained workflow fixtures and recorded evidence |

The logical modeling path and resident triangle experiments are separate implementations.
The proposed arena/patch storage and fully resident document workflow remain unfinished.

## Verify a change

Run `python3 scripts/check.py quick` for formatting, Clippy, a release build and
reference protocol smoke in a fresh ignored directory. Use `reference` for CPU tests
or `gpu` for the full workspace suite and actual GPU comparison. See
[contributing](CONTRIBUTING.md) for targeted checks and runner details.
Documentation changes need local-link and runnable-example checks. Geometry and
transaction changes need the relevant crate/integration tests; GPU claims require an
actual adapter. Recorded counts and import checks live in the
[verification history](docs/verification-history.md), labeled by milestone.

The [architecture](docs/architecture.md), [implementation plan](docs/implementation-plan.md)
and [research notes](docs/research-notes.md) separate implemented capabilities from
future targets. The [profiling and reuse report](docs/reuse-profiling-benchmark.md)
retains the separate prototype's measurements and controls; those results do not
establish a model-edit latency or GPU scaling advantage. Optimization is paused.
