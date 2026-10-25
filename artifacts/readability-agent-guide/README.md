# Readability and agent guide verification

This pass shortens the README entry path, clarifies runtime discovery and recovery,
adds script and module maps, and separates inverse-chart certification, station
routing and diagnostics. The two current dimensional workflow drivers now have
named stages. Public APIs, defaults, precision/resource guards, authored arithmetic
and test entry-point names are unchanged. Optimization remains paused.

The changes were tested against base commit
`73bead65b34a4f40c61a179a4949e44a237d1896`. The tested CLI SHA-256 is
`a4c388c14910c595f30dee39bac3c980e7c7aa4d6e3b8f85a8ab038ee4c35a31`;
[manifest.json](manifest.json) records changed Rust/Python source hashes.
All builds used the pinned Rust 1.98.1 toolchain and committed Cargo.lock, with
`CARGO_PROFILE_RELEASE_LTO=off`. Sol 6.1 agents implemented the bounded changes;
the root agent reviewed them and owned Cargo checks.

## Checks

| Check | Result and executor |
| --- | --- |
| `python3 scripts/check.py quick` | Pass: formatting, strict workspace/all-target Clippy, release CLI build, 110 Python tests and 22-request explicit-reference smoke on the root host CPU. [Summary](quick/summary.json), [Python log](quick/runner.log), [smoke report](quick/reference-smoke/report.json). |
| `cargo test --release -p mesh-model --lib normal_` | 18 passed, 2 ignored in this invocation, on the host CPU. [Log](model-tests.log). |
| Four explicitly invoked ignored exports | All passed on the CPU. Mouth samples, coarse targets, positive fixture and precision diagnostic match the retained baseline byte-for-byte. [Exact comparisons](after/parity.json). |
| README examples against rebuilt CLI | Eight modeling requests and two discovery requests all succeed with explicit reference execution. [Report](final-readme-examples.json). |
| Documentation navigation | 436 local paths/anchors checked across nine docs; all 70 existing heading anchors preserved. [Report](docs-check/result.json). |
| Refactored synthetic workflow | 28 requests each on explicit reference and actual Apple M5 Pro/Metal. Publication, replay, native recovery and atomic rejection pass; all seven mesh reads per executor and candidate mesh/GLB match retained results. [Reference report](synthetic-refactored/reference/report.json.gz), [Metal report](synthetic-refactored/metal/report.json.gz), [summary](synthetic-refactored/summary.json). |
| Original-panel driver regression | Expected exit 1 with atomic precision rejection. All 15 actual request payloads/order, all three mesh reads and the complete report match the pre-edit driver run against the same rebuilt CLI. [Report](original-refactored/report.json.gz), [parity manifest](driver-parity.json). |

The focused Rust checks execute **22 distinct tests**, including the four manual
exports. The full workspace runtime suite was not rerun. Python runner tests can
print simulated GPU check labels; actual Metal evidence is identified separately
below. Documentation checks cover the nine entry/source-map documents, not every
historical document in the repository.

## Workflow scope

The original panel is still expected to reject atomically at coarse world-f32
placement. Its downstream quality gate remains unexecuted. The synthetic
`--normal-offset --small-motion-control` case explicitly uses blend length 1024;
its publication, native recovery, unchanged boundary/exterior and rejection checks
do not establish original-panel fidelity or general modeling acceptance.

The original retained protocol has one shallow-alias witness: request 7's program
was recorded as the later dimensional program, although its response describes
the earlier fairing operation. This historical field is explicitly excluded from
retained request parity, not silently normalized. Running the pre-edit driver with
the rebuilt CLI verifies all actual requests match the refactored driver. The
synthetic retained request sequences match in full after normalizing only output
path directories and session-specific token prefixes; revision suffixes remain.
The [parity manifest](driver-parity.json) records hashes and comparison scope.

Disposable runs live under ignored
`artifacts/local/readability-agent-guide-20261025/`. This directory retains compact
reports and hashes instead of duplicating large native/mesh/protocol files. All
previously retained evidence is unchanged. The documentation checker is a snapshot
of the pre-commit check; copy it into a fresh local directory to rerun it, and use
the baseline revision above when comparing historical anchors.
