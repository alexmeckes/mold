# Working in this repository

- Read [CONSTITUTION.md](CONSTITUTION.md) first for Mold's mission, non-negotiable invariants,
  agent-first principles, non-goals, and pre-merge alignment gate.
- Read [README.md](README.md) for scope and [docs/agent-guide.md](docs/agent-guide.md)
  for API choices, semantic selections and transaction recovery. Performance work
  requires explicit task authorization and comparisons with unchanged quality policies.
- Use the pinned Rust toolchain and `Cargo.lock`; run commands from the workspace root.
- Keep changes in the correct layer: geometry/plans in `mesh-model`, transactions and
  replay in `mesh-document`, JSONL in `mesh-cli`, recipe execution in `mesh-gpu`.
  Triangle/candidate experiments are separate from polygon modeling.
- Use `describe_operation` for geometry, `describe_command` for JSONL requests,
  and `schema` for the typed bundle. Direct operations, selection edits, program
  actions and precise feature-stack commands have different envelopes. Use the feature
  guide for semantics; use exact retained reports for verification claims.
  Preserve topology/precision/resource bounds, attributes and named output roles.
- Choose ordinary or explicit `precise_*` sessions before editing; precise operations
  are not Scalar program actions. A live precise feature stack accepts only its
  parameter edits as modeling commands; history/recovery use the precise API. See [interface selection](docs/agent-guide.md#choose-an-interface) for routing.
- Use named outputs or count-checked program targets instead of generated numeric IDs.
  Treat references as revision-scoped and require lossless u64 handling in clients.
  Preserve authored f64 arithmetic, source coordinates and frozen target domains;
  do not round targets or loosen guards to turn a rejection into a pass.
- Use focused checks for changed behavior; see [CONTRIBUTING.md](CONTRIBUTING.md).
  `python3 scripts/check.py quick` records a reference integration smoke; `reference`
  adds CPU tests and `gpu` adds the workspace/GPU suite. Docs-only changes need
  link/example checks, not the full GPU suite. Report checks actually run, their
  executor, and unavailable GPU checks accurately.
- Keep `artifacts/` and `benchmarks/` slim: only commit fixtures referenced by automated
  tests (the repository retains those fixtures and ignores generated HTML/logs/visual outputs).
  Write disposable output to a fresh directory under ignored `artifacts/local/`.
  Never infer performance claims without paired, unchanged-policy benchmarks (`scripts/benchmark_kernel_v2.py`).

## Parallel work

- Use Astra 6.3 subagents when independent work can save time or a separate
  review can catch costly mistakes. Keep small, tightly coupled changes with
  one agent. Size the team to the independent tasks.
- The lead owns shared interfaces, assigns each worker a distinct deliverable
  and set of files, then reviews the combined changes and runs focused
  integration checks. Coordinate builds so workers can reuse one binary.
- For blind modeling trials, keep authors independent and withhold grading
  feedback until submissions are sealed. Follow the trial's timing and
  concurrency rules.
