# Working on Geometry

Use the pinned toolchain in `rust-toolchain.toml` and committed `Cargo.lock`.
Run commands from the workspace root. A compatible GPU is required for GPU and CLI
integration tests; CPU-only tests are available as a separate, explicit check.

## Scope and checks

Core modeling is the current priority. Keep optimization experiments separate unless
explicitly requested. Preserve the distinction between CPU topology planning, GPU
construction, and CPU publication validation; never describe a reference fallback
as successful GPU execution.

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
The complete workspace suite is the integration check for changes across layers.

New modeling operations should state supported topology, numerical limits, resource
budgets, attribute transfer and output roles. Add independent geometric expectations
where practical (volumes, bounds, masks, winding), failure/atomicity cases, and actual
GPU comparisons. Validate parameter regeneration, provenance and native persistence
when adding document or program features. GPU/CPU agreement alone is not independent
proof if both use the same planner.

When adding a native capability, extend the upgrade chain and update legacy-checkpoint
fixtures to remove the new flag along with later-version flags. A simulated old
checkpoint must contain a valid historical capability prefix; keeping a new flag
while removing its predecessors tests an invalid format instead of migration.

## Recorded evidence and local outputs

`artifacts/` and `benchmarks/` are intentionally versioned: docs cite their evidence,
and some CLI tests compile program fixtures from them. Do not blanket-ignore either
directory or remove fixtures to reduce the checkout. No individual retained file
currently requires Git LFS. Build output under `target/` is ignored.

Use `artifacts/local-demo/` for the README demo or `artifacts/local/` for disposable
experiments; both are ignored. Existing recorded Python drivers refuse to overwrite
their logs/reports. For a new recorded attempt, preserve old evidence in a clearly
named attempt directory and document the new invocation. Prefer integration tests
for ordinary reruns. Do not rerun a recorded driver over checked-in evidence.

Historical logs and native files can contain machine-specific paths and adapter
names. They are evidence, not portable command scripts. Current tests/drivers derive
paths from the checkout or temporary directories. Keep credentials, environment
files, build products and personal editor state out of commits.

## Documentation

Update the root capability table, the relevant feature guide, and protocol capability
metadata when a contract changes. Keep current support distinct from the proposed
architecture. Historical benchmark conclusions and counts should remain labeled by
experiment; update current verification by recording a new report, not rewriting old
results. Link to exact limitations, especially Boolean convexity, sampled surfaces,
subdivision masks and CPU/GPU execution boundaries.

Before committing documentation, check local links and execute any changed quickstart
or protocol example. Never claim an MCP server, Blender-comparison result, cross-backend
portability or performance improvement without the corresponding implementation and
evidence.
