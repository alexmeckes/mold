# Geometry — an AI-first mesh kernel in Rust

An experimental, owned mesh modeling stack for agents: typed operations, semantic
selections, editable construction programs, and atomic edits with inspectable results.
Rust owns the geometry algorithms and document system; WGSL runs the GPU computation.
Blender and external geometry kernels are not runtime dependencies.

**Current focus: core modeling capabilities. Optimization is paused.** The architecture
is GPU-first, but the modeling path currently plans topology on the CPU, constructs
geometry through GPU recipes, then reads back and validates before publication.
Subdivision stencils, Boolean clipping and operand placement also run on the CPU;
named-body construction steps use the configured executor. There is no silent CPU
execution fallback and no established general GPU scaling advantage.

## What works

| Need | Start with |
| --- | --- |
| Construct geometry | [Primitives, profiles, sweeps and solids](docs/README.md#construction-and-solid-operations) |
| Edit topology or subdivision cages | [Topology and shaping](docs/README.md#topology-and-shaping), [boundaries and shells](docs/README.md#boundaries-patches-and-shells) |
| Build mechanical features | [Bevels and support loops](docs/README.md#bevels-and-support-loops), [openings and panels](docs/README.md#openings-panels-and-integrated-details) |
| Model characters or finish assets | [Characters](docs/README.md#characters), [game assets](docs/README.md#game-assets-and-finishing) |
| Keep edits reproducible | [Programs and named outputs](docs/parameterized-modeling.md), [agent workflow and Python client](docs/agent-workflow.md) |
| Inspect, recover or export | [Agent guide](docs/agent-guide.md), [JSONL and native checkpoints](docs/modeling-foundation.md), [GLB and shading](docs/game-assets.md) |

Each operation has bounded topology, precision, attribute and resource contracts.
Ordinary polygons must be planar; warped quads require explicit bounded folds.
Booleans require closed oriented inputs. Sampled surfaces are not analytic limit
surfaces, and bounded quad templates are not general automatic retopology.
Use the [documentation index](docs/README.md) to find the relevant feature guide,
then discover the operation's exact contract before constructing requests.

The original [cottage environment workflow](docs/environment-cottage.md) composes a house,
branching stylized tree, fence and ground from existing primitives: 43 reusable
parts and 156 instances, with closed/open door placements and GLB export. It is
a bounded asset-composition example, not a terrain or vegetation generator.
The [coupled building authoring layer](docs/environment-building.md) adds width,
depth, wall height, roof pitch and window layout controls, a sloped foundation
with a level floor, and derived entry steps. Its Python recipes emit existing
native programs. The Rust [assembly clearance API](docs/assembly-clearance.md)
inspects named instance pairs with explicit contact, containment and uncertain
distance results; it remains a CPU diagnostic on either construction executor.

[Terrain modeling](docs/terrain-modeling.md) adds explicit heightfields, strips clipped
to terrain triangles, and sampled rigid support inspection.
[Stylized tree controls](docs/tree-controls.md) generate reusable sweep-based parts.
The [hillside workflow](docs/environment-hillside.md) combines them with a level
cottage floor, terrain-conforming foundation and derived entry steps.
[Site modeling](docs/terrain-site-modeling.md) adds explicit pad grading, polygonal
terrain-conforming foundation solids, and variable-width profiled chains with
sampled circular turns or one shared T/Y junction. [Current-state checkpoints](docs/current-state-checkpoints.md)
save exact current content with explicit history retirement in the saved copy.
[Site access modeling](docs/site-access-modeling.md) adds absolute-elevation corridors,
piecewise-linear cut/fill, terrain-conforming retaining walls and solid stairs
with landings. The [hillside entrance workflow](docs/environment-access.md) checks
these features together across changed terrain and floor elevations.
[Building shell constructors](docs/building-shell-modeling.md) add joined orthogonal
walls with editable openings, rectangular and joined-wing roofs, and L/U stairs.
The [two-story house workflow](docs/environment-building-shell.md) composes them.
[Native vegetation constructors](docs/vegetation-modeling.md) add shared Y branches,
leaf blades, joined fronds and lobed root flares for an editable
[woodland workflow](docs/environment-woodland.md).
[Composable plant primitives](docs/composable-plants.md) extend these with 3D fork
graphs, connectable collars, asymmetric leaf outlines and connected grass/rosette
sheets; the [tree/shrub workflow](docs/environment-composable-plants.md) composes them.
[Reusable curves and profiles](docs/reusable-curves-profiles.md) let several
program consumers share named cubic paths and cross-sections, with atomic
regeneration and read-only curve sample inspection.
[Curve-driven modeling](docs/curve-driven-modeling.md) adds immutable trim/split/reverse
recipes, closed cubic sweep resources, repetition along shared paths and lofts
between named sections.
[Sampled path shaping](docs/path-shaping.md) adds physical-distance trims and splits,
planar offsets, rounded polyline corners and topology-preserving mesh deformation
along named paths.
[Rail-guided surfaces](docs/rail-guided-surfaces.md) add explicit profile correspondence,
path lofts, two-rail sheets and open-section sweeps.
[Connected surface modeling](docs/connected-surface-modeling.md) adds opt-in quad
sheets, variable open sections and welded open-chain lofts.
[Precise surface solids](docs/precise-surface-solids.md) add explicit f64 shelling,
rigid placement and audited local-coordinate GLB export. The canopy passes through
that opt-in path; ordinary-f32 shelling still rejects under its original precision bounds.
[Editable precise feature stacks](docs/precise-feature-stack.md) retain shell
thickness/weights and rigid placement parameters, regenerating dependent features
atomically from an immutable source with preview, history and native recovery.
These are bounded modeling tools; they do not provide general terrain streaming,
road networks or botanical growth.

Earlier work on [drafted, stepped and hollow profile solids](docs/profile-solid-construction.md) adds
concave housings with named through-holes, physical wall offsets and authored
shoulders. This builds on [joined planar offsets and trim bands](docs/planar-offset-modeling.md)
and keeps existing extrusion APIs unchanged. Optimization remains paused.
The original enclosure workflow passes on CPU and Metal. A combined wall/height/draft
edit still misses its frozen volume tolerance because of ordinary f32 representation;
[acceptance remains partial](artifacts/profile-solid-construction/verification.md).

Earlier [dimensional junction modeling](docs/dimensional-junction-modeling.md#explicit-normal-offset-chart-mode)
remains partially accepted.
**Acceptance is partial:** inverse charts recover the original mouths. The legacy
path still rejects original construction at world-f32 placement; the opt-in
[precise modeling boundary](docs/precise-modeling.md) adds f64 logical positions,
anchored GPU recipes and separate transactional/native recovery. The unchanged
original panel now constructs on CPU and Metal with exact mesh agreement. Its
supported operation set is deliberately narrow. Precise blending rows and local
position-constrained fairing compose through the same recovery API.
[Reference-guided reconstruction](docs/precise-modeling.md#reference-guided-reconstruction)
adds exact sample-influence inspection and coupled position/frame fitting on
connected disks of up to 256 faces, preserving protected controls and attributes.
[Independent orientation fitting](docs/precise-modeling.md#independent-orientation-constraints-and-private-jobs)
adds normal/tangent constraints without freezing triangle dimensions, named conflict
diagnostics and private jobs with progress, cancellation and deterministic work
budgets. These jobs run CPU planning and never publish partial geometry.

Surface acceptance remains incomplete. The earlier
[local finishing checks](artifacts/precise-junction-finishing/README.md) pass operation
and recovery checks on the Y fixture, but fail its fidelity gate. The original
local attempt rejects at the fold guard; smaller-motion candidates still fail
quality. The broader [reference-guided attempt](artifacts/reference-guided-reconstruction/README.md)
rejects the original panel's conflicting shared-corner frame targets. The expanded
Y attempt times out during CPU fitting on both configured executors; its candidate
quality gate remains unexecuted. The evidence separates operation support,
workflow rejection/timeouts and unchanged quality gates.
The [orientation fitting attempt](artifacts/orientation-surface-fitting/README.md)
gets both fixtures into fitting without rigid shared-corner conflicts. All four
CPU/Metal-configured private jobs reach their ten-minute fitting window and cancel
cleanly with unchanged meshes. Fold and source-orientation guards reject attempted
steps; no candidate is published and the frozen quality gates remain unexecuted.
Surface fidelity and the production closed-solid workflow remain unfinished; the
[implementation plan](docs/implementation-plan.md) tracks those dependencies.

## Start here

Install [Rust through rustup](https://rustup.rs/). The checkout pins **Rust 1.98.1**
with rustfmt and Clippy; use the committed `Cargo.lock`. Run from the repository root.

```sh
cargo build --release -p mesh-cli
target/release/mesh-cli run --reference < docs/examples/modeling.jsonl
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

Before an agent edit, follow the [agent guide](docs/agent-guide.md). In a fresh
`target/release/mesh-cli run --reference` session, send one JSON request per line:

```jsonl
{"command":"capabilities"}
{"command":"describe_operation","operation":"extrude"}
```

`capabilities` identifies the backend and available operations; `describe_operation`
returns the typed request shapes, limits and output roles for one operation.
Use `{"command":"schema"}` when the complete schema bundle is needed. The
[protocol guide](docs/modeling-foundation.md) covers execution and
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

The [architecture](docs/architecture.md) explains execution boundaries.
[Research notes](docs/research-notes.md) and [prototype profiling](docs/reuse-profiling-benchmark.md)
retain separate experiments; they do not establish modeling latency or GPU scaling
advantages. “AI-first” describes the explicit command and recovery interface;
agent-success gains remain unmeasured. The [Blender comparison](docs/blender-comparison.md)
checks bounded behavior against native BMesh operators.
