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

| Task | Guides and supported scope |
| --- | --- |
| Construct surfaces and solids | [Primitives and sweeps](docs/sweep-and-constructors.md), [profiles and holes](docs/profiles-and-holes.md), [loft, repetition and Booleans](docs/solid-modeling.md), [named bodies](docs/composable-solids.md) |
| Edit topology and shape | [Local topology tools](docs/README.md#topology-and-shaping), [boundary connections and patches](docs/README.md#boundaries-patches-and-shells), [adaptive quad bridges and guided fills](docs/flexible-quad-connections.md), [generated pole patches, shoulder strips and tangent junctions](docs/surface-topology-transitions.md), [profile junction cores and joining rows](docs/full-profile-junctions.md), [dimensional junctions and multiple blending rows](docs/dimensional-junction-modeling.md), [bevels and support loops](docs/README.md#bevels-and-support-loops) |
| Build mechanical features | [Openings, panels and integrated details](docs/README.md#openings-panels-and-integrated-details), [curved hard surfaces](docs/curved-hard-surface.md), [surface detailing](docs/curved-surface-detailing.md), [local surface insets and quad-chain bevels](docs/curved-modeling.md), [controlled widths, endings and corners](docs/controlled-curved-bevels.md), [connected bevels, station cuts and progressive endings](docs/connected-curved-bevels.md), [all-quad open and closed bevel routes](docs/quad-bevel-routes.md), [branching quad relief graphs](docs/quad-detail-junctions.md), [local profiled T/Y/X junctions and boundary mouths](docs/quad-profile-graphs.md), [connected profile networks](docs/quad-profile-networks.md), [profile collars, taper poles and crease-aware fairing](docs/profile-transition-controls.md), [curved wall sections and smooth endings](docs/curved-profile-sections.md), [connected curved profiles and directional shells](docs/modeling-composition.md), [variable sections, oblique branches and closed profile circuits](docs/extended-profiles.md), [surface-following profile networks](docs/surface-profiles.md), [authored surface paths and connected borders](docs/authored-surface-paths.md), [authored path finishing](docs/authored-path-finishing.md) |
| Model and deform characters | [Shaping, retopology and detail](docs/README.md#characters), [skinning, morphs and pose inspection](docs/character-skinning.md) |
| Finish game assets | [UVs, colors, GLB, LODs and collision](docs/game-assets.md), [reusable assemblies](docs/modular-game-assets.md), [rigid joints and clips](docs/articulated-game-assets.md) |
| Refine subdivision cages | [Catmull–Clark and crease masks](docs/solid-modeling.md), [multiresolution and detail transfer](docs/character-topology.md), [patch replacement and strip removal](docs/subdivision-topology-plan.md), [curved region extrusion, multi-face insets and contour fitting](docs/curved-character-modeling-plan.md), [surface-following regions](docs/surface-following-modeling-plan.md), [local quad contours](docs/local-quad-contour-modeling.md), [local row insertion, termination and pole relocation](docs/local-quad-detail.md), [pole routes, support profiles and finite subdivision fairing](docs/quad-shape-control.md), [subdivision surface handles and fitting](docs/subdivision-surface-control.md), [directional, frame and view controls](docs/subdivision-form-controls.md), [joint fitting, locked fairing, brushes and rim spacing](docs/constrained-subdivision-modeling.md) |
| Keep construction editable | [Programs and named outputs](docs/parameterized-modeling.md), [live component selections](docs/live-component-selections.md), [transactions, history and native checkpoints](docs/modeling-foundation.md) |
| Drive reliable agent edits | [Shared targets, preflight, transaction goals, candidate differences and Python client](docs/agent-workflow.md) |
| Inspect and exchange | [JSONL, queries, OBJ and snapshot viewer](docs/modeling-foundation.md), [complete mesh/shading reads and GLB](docs/game-assets.md) |

Support is bounded by each operation's topology, precision, attribute and resource
contracts. Ordinary polygons must remain planar; explicit warped quads have bounded
folds. Boolean inputs must be closed and oriented; sampled surfaces and subdivision
are not analytic limit surfaces. Character remeshing operates on bounded triangle patches; quad construction
uses bounded templates or authored topology, with no general automatic quad retopology. Derived assets and
character diagnostics include CPU-only work.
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
