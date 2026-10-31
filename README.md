# Geometry — an AI-first mesh kernel in Rust

An experimental mesh modeling stack for agents: typed operations, semantic selections,
editable construction programs, and atomic edits with inspectable results. Rust owns
the geometry algorithms and document system; WGSL runs GPU computation. Blender and
external geometry kernels are not runtime dependencies.

**Current focus: core modeling capabilities. Optimization is paused.** Start with the
reference session below, then use the [agent guide](docs/agent-guide.md) to choose an
API, select geometry and recover edits. The [documentation index](docs/README.md)
organizes feature contracts; [current status](docs/current-status.md) separates
accepted workflows from open fidelity and precision gaps.

## Start here

Install [Rust through rustup](https://rustup.rs/). The checkout pins **Rust 1.98.1**
with rustfmt and Clippy; use the committed `Cargo.lock`. Run from the repository root.

```sh
cargo build --locked --release -p mesh-cli
target/release/mesh-cli run --reference < docs/examples/modeling.jsonl
```

`run` consumes one JSON request per line and returns one JSON response per line.
`--reference` explicitly chooses CPU diagnostic execution. Without it, commands use
GPU execution and require a compatible compute adapter. Retained GPU checks use
**Apple M5 Pro / Metal**; other backends are not yet validated.

For a demo with an editable checkpoint, OBJ, report and standalone HTML viewer,
choose a fresh directory under ignored `artifacts/local/`:

```sh
cargo run --locked --release -p mesh-cli -- demo --reference --out artifacts/local/my-demo
```

Open `artifacts/local/my-demo/viewer.html`; the report names the actual executor.
Omit `--reference` for GPU execution. Session exports require existing parent
directories; `demo --out` creates its directory.

## Discover before editing

In a fresh `target/release/mesh-cli run --reference` session, send:

```jsonl
{"command":"capabilities"}
{"command":"describe_operation","operation":"extrude"}
{"command":"describe_command","command_name":"prepare"}
```

`capabilities` identifies the backend and available operations. `describe_operation`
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
| Inspect, recover or export | [JSONL and native checkpoints](docs/modeling-foundation.md), [GLB and shading](docs/game-assets.md), [assembly clearance](docs/assembly-clearance.md) |

Each operation has bounded topology, precision, attribute and resource contracts.
Ordinary polygons must be planar; warped quads require explicit bounded folds.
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
recovery interface; agent-success gains remain unmeasured. The [Blender comparison](docs/blender-comparison.md)
checks bounded native BMesh behavior, without claiming Blender parity.

## Repository map

| Location | Responsibility |
| --- | --- |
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
