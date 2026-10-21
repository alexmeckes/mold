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
| Constructors | Plane, box, cylinder, sphere, cone, frustum, torus, capsule | Explicit polygonal sampling |
| Profiles and surfaces | Rounded/slot/polygon profiles, named holes, offsets, hollow extrusion, revolve, open/closed sweep, loft | Convex offsets; explicit path sampling; matched loft boundaries |
| Local modeling | Holed/concave coplanar region inset/extrusion, bridge, split, flip, collapse, delete, connected chamfers, full/partial orthogonal rounded fillets, bend/taper/twist | Operation-specific topology and geometric preconditions |
| Quads and shading | Loop/ring queries, cuts, slides, dissolve, stored quad diagonals, split normals | Ordinary polygons are planar; explicit warped quads have bounded folds |
| Repetition | Mirror, linear and radial arrays | Complete components, no implicit welding, at most 16 array instances |
| Solid operations | Concave-input CSG, plane cut/cap/bisect, named bodies; axial and face-local screw features | Closed oriented inputs; bounded clipping and f32 conversion |
| Subdivision | Catmull–Clark refinement, support-loop workflows, hard creases | One pass per operation; binary creases; no limit-surface evaluation |
| Documents | Parameters, named outputs, previews, atomic commit, undo/redo, native save/load | Full replay and snapshot history; generated IDs change on regeneration |
| Inspection | JSONL commands and generated schemas, queries, ray/nearest hits, OBJ import/export, standalone HTML viewer | Native checkpoints retain editable intent; OBJ does not |

The newest [angled modeling tools](docs/angled-modeling.md) add concave Boolean
operands, plane cutting with holed caps, face-local features and partial rounded edge
chains. The [mechanical modeling tools](docs/mechanical-modeling.md) remain available
for region edits, reusable screw features and complete rounded networks. Input schemas,
selection contracts, limits and output roles are discoverable through the API.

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

The latest October 21, 2026 checkpoint recorded **316 passed, 0 failed, 1 ignored**
(the pre-existing manual Metal diagnostic). Strict Clippy, formatting and the release
build passed. The angled duct passed actual GPU API execution, independent volume and
ray checks, parameter regeneration, atomic rejection, native reopening and OBJ roundtrip.
Eight generated schemas and all 42 operation examples passed independent schema
validation. Shaded and wireframe exports were visually reviewed. The combined fixture
uses coarse four-segment countersinks; exact Boolean work/rounding limits still apply.
[Verification report](artifacts/angled-modeling/verification.md) ·
[CLI tests](artifacts/angled-modeling/validation/cli-final.log) ·
[Other workspace tests](artifacts/angled-modeling/validation/kernel-final.log).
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
