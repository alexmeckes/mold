# Reconstruction verification

Optimization remains paused. Root ran the Rust checks from the workspace root
with pinned Rust 1.98.1, `Cargo.lock` and `CARGO_PROFILE_RELEASE_LTO=off`.
The Sol 6.1 implementation agents did not run Cargo; the workflow agent ran
predeclared attempts using immutable root-built binaries.

## Focused checks

| Check | Result | Executor / scope |
| --- | --- | --- |
| Model precise tests | 49 passed | CPU; independent samples and frame targets, fixed fields, malformed plans, strict rejection and two-block motion |
| Document reconstruction + finishing integrations | 3 passed | CPU reference; preview, replay, undo/redo, save/reopen and named continuation |
| Document precise unit tests | 7 passed | CPU |
| Document schema unit tests | 20 passed | CPU |
| CLI precise discovery/session tests | 7 passed | Explicit CPU reference |
| GPU precise coordinates, subdivision, finishing and reconstruction integrations | 7 passed | Actual Apple M5 Pro / Metal; no reference fallback |

These are **93 distinct focused Rust tests**, not a full workspace runtime run.
The GPU reconstruction fixture covers 81 selected faces, authored sub-f32 offsets,
nonempty geometry recipes, fixed-coordinate bits, production attributes and exact
complete-payload agreement with the CPU reference. It is not evidence that the
original panel or the independent Y quality gate passes.

The model/document/schema/Metal logs cover the final coupled solver before the
Clippy-only RHS array-expression refactor. Each axis retains the same arithmetic
and reduction order; there is no cross-axis dependency. CLI tests cover that
refactor and the corrected supported-operation expectation. After the refactor,
both direct coupled-system regressions and the actual Metal reconstruction test
were rerun and passed; these repeat tests are not double-counted in the 93 total.

The final [quick runner](verification/quick/summary.json) passes formatting, all
151 Python tests, strict workspace Clippy, release build and the explicit-reference
protocol smoke. Its CLI SHA-256 is
`744a0418306cd52ac13bbab62d92ad10be793dc44a47aece77a1e0a3041d57e4`.
The large workflows retain their separately recorded immutable binary hashes.

## Review and superseded checks

An independent Sol 6.1 read-only review found no further actionable issue in the
precise APIs, target bounds, native replay/deserialization or discovery contracts.
Root reviewed the coupled solver, fixed-source checks, decoded validation, tests
and evidence scope.

The earlier coordinate-only solver failed the unchanged moving-frame regression
within its original 256 iterations. Its retained failure motivated a coupled
bounded-block solve; targets, tolerances, displacement limits and physical guards
were not loosened. The final 49-test model run passes that original regression and
an independent test against literal rotated corners. A later test-only fixture
failure selected a boundary face with no zero-weight control; the regression now
uses an independently authored interior quad. Both earlier logs remain available.
A stale CLI expected-operation list and two Clippy loop-style warnings were fixed.
Superseded/cancelled runs are not counted as passes.

The [workflow evidence](README.md) and [summary](summary.json) distinguish private
CPU planning, configured Metal sessions, successful geometry execution, recovery,
and frozen quality gates. In particular, a rejection before dispatch is not a GPU
construction pass. Exact workflow binary hashes are retained there; neither source
changes after those builds nor small regression fixtures imply a rerun of the
large original native workflow. The expanded Y private probe and both configured
CLI fitting inspections timed out in their 1,800-second windows without a candidate.
No prepare/publication response or post-timeout state was observed. Its quality
gate, reconstruction recovery and CC1 lifecycle remain unexecuted; this supplies
no geometry or infeasibility conclusion.

The [focused result index](verification/summary.json) and
[source hashes](verification/source-sha256.json) identify the reviewed implementation.
All final and superseded focused logs are retained in `verification/`. No timing,
scaling or general GPU-performance claim is made.
