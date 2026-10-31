# Working on Geometry

Use the pinned toolchain in `rust-toolchain.toml` and committed `Cargo.lock`.
Run commands from the workspace root. GPU integration tests require a compatible
adapter; reference protocol and CPU-only tests can be run explicitly without one.

## Scope and checks

Default to focused tests, one representative workflow and one native roundtrip
when relevant. Exhaustive repeated history matrices are opt-in; reuse existing
evidence from the same source instead of repeating unchanged checks. Stop and
reassess when verification costs exceed the implementation work. Broader suites
remain available when the changed behavior or unresolved failures justify them.

Start with [the agent guide](docs/agent-guide.md) for the source map, API layers and
request recovery. Use the smallest check that covers the changed behavior. A
documentation-only change needs local links and changed runnable examples checked;
it does not require a full build or GPU run.

Core modeling is the current priority. Keep optimization experiments separate unless
explicitly requested. Preserve the distinction between CPU topology planning, GPU
construction, and CPU publication validation; never describe a reference fallback
as successful GPU execution.

For a repeatable integration check, the standard-library-only runner records commands,
logs, the release binary hash, backend details and a machine-readable `summary.json`:

```sh
python3 scripts/check.py quick --dry-run
python3 scripts/check.py quick
# Broader CPU coverage:
python3 scripts/check.py reference
# Full workspace suite and actual GPU smoke with exact reference-mesh comparison:
python3 scripts/check.py gpu
```

| Mode | Checks |
| --- | --- |
| `quick` | Formatting, runner self-tests, strict workspace Clippy, release CLI build and explicit-reference protocol smoke |
| `reference` | Everything in `quick`, plus CPU tests for core/reference/model/document |
| `gpu` | Everything in `quick`, plus the full workspace test suite and actual GPU protocol smoke |

The smoke checks discovery, replay, stale revisions, private preview/discard,
undo/redo and native reopening. GPU failure fails the run; there is no fallback.
Outputs default to a fresh ignored `artifacts/local/check-*` directory. `--out PATH`
requires a new directory and refuses any existing path; `--dry-run` creates no files.
The runner uses `CARGO_PROFILE_RELEASE_LTO=off` only when it is unset and records the
effective value. It does not change Cargo profiles or geometry algorithms. Use
focused tests while implementing; the runner is broader than a docs-only check.

Targeted examples (replace the integration-test name for the feature being changed):

```sh
cargo test --release -p mesh-document --test transactions
cargo test --release -p mesh-cli --test cli reference_protocol_revision_guards_replay_persistence_and_recovery
```

The filtered CLI test above explicitly uses the reference executor. For actual GPU
coverage, use the relevant GPU test (for example `actual_gpu_demo_creates_validated_artifacts`
in the same integration test). For the complete CPU suite and workspace checks:

```sh
cargo test --release -p mesh-core -p mesh-reference -p mesh-model -p mesh-document
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

The curved surface detailing acceptance used `CARGO_PROFILE_RELEASE_LTO=off` for
release builds/tests after the pinned compiler spent several minutes in LLVM's
`ConstraintEliminationPass` on a sweep test binary. This is an explicit verification
build setting; the repository's Cargo profiles and engine algorithms are unchanged.
Use the same setting to reproduce that milestone's recorded checks.

Use targeted crate/integration tests during implementation. Run relevant GPU tests
on an actual adapter and record it. If no adapter is available, report GPU validation
as unexecuted. The ignored manual Metal diagnostic is not part of routine acceptance.
Reserve the complete workspace suite for broad foundational changes or unresolved
cross-layer failures. Routine additions use focused tests in the affected layers
and one representative integration workflow.

New modeling operations should state supported topology, numerical limits, resource
budgets, attribute transfer and output roles. Add independent geometric expectations
where practical (volumes, bounds, masks, winding), failure/atomicity cases, and actual
GPU comparisons. Validate parameter regeneration, provenance and native persistence
when adding document or program features. GPU/CPU agreement alone is not independent
proof if both use the same planner. Keep authored arithmetic, source coordinates,
represented diagonals and frozen comparison domains unchanged while diagnosing a
failure; changing a target or tolerance creates a different experiment.

When adding an ordinary native capability, append its name, diagnostic and complete
usage guard to `CAPABILITY_UPGRADES` in `crates/mesh-document/src/native.rs`. Preserve the ordered
wire names. Native unit tests use `capabilities_before` to construct old prefixes;
update other legacy-checkpoint fixtures to remove the new flag and later flags. A simulated old
checkpoint must contain a valid historical capability prefix; keeping a new flag
while removing its predecessors tests an invalid format instead of migration.

The opt-in precise document has a separate native contract in
[`precise.rs`](crates/mesh-document/src/precise.rs). Its `required_capabilities` are
derived from current/initial content, stack definitions and retained history/request
branches, rather than the ordinary ordered prefix. Recovery validates capability
requirements and replays retained commands/recipes, including feature regeneration
from the immutable source. Test missing/unknown requirements, forged source or
parameters, undo/new-branch recovery and earlier precise checkpoints when extending
that path. Stack changes also belong in
[`precise_features.rs`](crates/mesh-document/src/precise_features.rs), not Scalar
program compilation.

## Recorded evidence and local outputs

Use the [script guide](scripts/README.md) to choose a current workflow driver,
independent diagnostic or runner check. Their acceptance scopes differ.

`artifacts/` and `benchmarks/` are intentionally versioned: docs cite their evidence,
and some CLI tests compile program fixtures from them. Do not blanket-ignore either
directory or remove fixtures to reduce the checkout. No individual retained file
currently requires Git LFS. Build output under `target/` is ignored.

Use a fresh directory under ignored `artifacts/local/` for demos and disposable
experiments. Existing recorded Python drivers refuse to overwrite
their logs/reports. For a new recorded attempt, preserve old evidence in a clearly
named attempt directory and document the new invocation. Prefer integration tests
for ordinary reruns. Do not rerun a recorded driver over checked-in evidence.

Historical logs and native files can contain machine-specific paths and adapter
names. They are evidence, not portable command scripts. Current tests/drivers derive
paths from the checkout or temporary directories. Keep credentials, environment
files, build products and personal editor state out of commits.

## Documentation

When a contract changes, update the relevant feature guide and protocol capability
metadata; update the README task summary when its scope changes. Keep the README
compact: place new recorded results in [verification history](docs/verification-history.md)
and link their reports, rather than appending milestone chronology to the front door.
Keep current support distinct from the proposed architecture. Historical benchmark conclusions and counts should remain labeled by
experiment; update current verification by recording a new report, not rewriting old
results. Link to exact limitations, especially Boolean convexity, sampled surfaces,
subdivision masks and CPU/GPU execution boundaries.

Before committing documentation, check local links and execute any changed quickstart
or protocol example. Never claim an MCP server, Blender-comparison result, cross-backend
portability or performance improvement without the corresponding implementation and
evidence.
