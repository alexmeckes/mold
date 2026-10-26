# Root review and verification

GPT-6.1 Sol agents implemented bevel seam/attribute transfer, mixed surface inset,
and frozen workflow verification. Root reviewed and integrated the changes, added
caller regressions, corrected shared fillet scope, and ran the checks below.
Optimization remains paused.

## Accepted workflows

[Final workflow report](workflow/summary.json): all three cases pass on explicit
CPU reference and **Apple M5 Pro / Metal**. Complete stage/regenerated meshes and
final GLB bytes agree exactly. The original attributed-box program and its expected
counts, volume bounds and field gates are unchanged. It completes the formerly
blocked bevel step and the subsequent inset without moving the bevel earlier.
Both new mixed/shell fixtures complete surface inset followed by normal extrusion.
Native reopening and parameter regeneration pass for every case.

The [older composition suite](core-reference/summary.json) passes all six cases on
explicit reference. Its bridge-shell extension still produces the expected atomic
precision rejection. The earlier suite now requires original-box acceptance by
default; `--expect-protected-seam-rejection` reproduces the older partial check only
with an older binary. Earlier retained reports and authored fixtures were not edited.

## Checks actually run

Cargo used pinned Rust 1.98.1, the existing Cargo.lock and
`CARGO_PROFILE_RELEASE_LTO=off`.

| Check | Result | Exact evidence |
| --- | --- | --- |
| Model: seam bevel, mixed/surface inset, bevel, angled and mechanical modeling | 42 passed | [model-2.log](verification/model-2.log) |
| Document: curved modeling program/selection targets, preview, replay, regeneration, history, native recovery and atomic failures | 5 passed, explicit CPU reference | [document.log](verification/document.log) |
| GPU: bevel network and curved modeling regressions | 3 passed, actual Metal | [gpu.log](verification/gpu.log) |
| Final mixed-inset tests after lint-only iterator edit | 6 passed, repeated subset | [mixed-final.log](verification/mixed-final.log) |
| Standard quick runner | 165 Python tests, format, strict workspace/all-target Clippy, release CLI build and reference smoke passed | [summary](verification/quick-2/summary.json), [Python log](verification/quick-2/runner.log) |
| New frozen workflows | 3 passed per executor; exact meshes and exports | [summary](workflow/summary.json) |
| Earlier frozen composition workflows | 6 passed, reference only | [summary](core-reference/summary.json) |

There are **50 distinct focused Rust tests**. The six final mixed-inset tests repeat
a subset after a test-only iterator correction. The earlier 24-test model run is
also a repeated subset. The full workspace runtime suite was not rerun; strict
workspace Clippy is compilation/lint coverage, not runtime coverage. No performance
benchmark or optimization claim is included.

Independent expectations include affine and chart-discontinuous color/UV fields,
shortened source seams, generated chart boundaries, cap arities/diagonals, planar
cap area, source and outside preservation, analytic original-box volume bounds,
manifold incidence/winding and source-triangle-normal shell offsets. Both executors
use the same CPU planner, so equality alone is not the geometry correctness gate.

## Review corrections

1. Shared bevel trimming also serves fillet constructors. Cross-review caught that
   removing its seam guard would unintentionally broaden fillets without attribute
   transfer. Root retained the guard on the fillet-only wrapper and routed the
   three intended bevel/chamfer operations through the seam-capable path. Added
   caller tests prove fillets reject while single bevel and general chamfer work.
2. The historical bevel rejection test used a seam. It now checks nonzero crease
   protection; new tests separately assert successful seam behavior and partial
   channel, crease and width rejection.
3. The first workflow attempt passed the original box and mixed sheet, then failed
   its borrowed shell checker. That checker assumed unmarked quads used `zero_two`;
   the frozen convex ridge uses deterministic first-ear `(3,0,1), (1,2,3)` triangles.
   The corrected local checker verifies actual oriented front triangles first,
   then derives the corresponding normal offsets. Its unchanged `thickness*2e-6`
   tolerance is 1.25e-7; final worst error is about 9.19e-9. Two new grader tests
   distinguish the diagonal-sensitive normal field and reject incorrect offsets.
   [Original failure](first-attempt/failure.json) remains retained. No fixture,
   engine coordinate, target or tolerance changed to resolve this checker error.
4. Initial quick failed on an indexed loop in a new test. Root replaced it with
   enumeration and reran quick successfully. [Initial Clippy diagnostic](verification/quick/clippy.log)
   and [failed summary](verification/quick/summary.json) remain retained.

## Compatibility and remaining bounds

No request shape or native wire capability was added. Bevels with no incident
source seams retain their historical field policy. Incident nonzero creases still
reject. Fillets retain their seam rejection. Partial optional-channel parent
coverage rejects instead of manufacturing values.

Surface-inset explicit quad caps now preserve their authored diagonal without an
alternate-diagonal retry. This is intentionally stronger than historical behavior;
[baseline evidence](explicit-diagonal-baseline/responses.jsonl) shows explicit
`one_three` inputs formerly producing `zero_two` caps. Stored native snapshots
remain exact, but regenerating an older explicit-diagonal program may change or
reject. Unmarked caps/new bands retain the original search order. Mixed insets still
require the bounded connected disk, coherent fields, valid local traces and all
existing fold, orientation, precision, resource and intersection checks.

Baseline commit: `cb680031692bde07f2278450f63a242a8ef0910c`.
Baseline CLI SHA-256:
`ad3a63754375de2c97683217d7f72a9f2556cc8ef573c5cd9e3a2c0879cf99c0`.
Final immutable workflow CLI and final quick-run CLI SHA-256:
`f2b2e86e6e1f5d6d81925c7ea01e766cd4758fbffa53daa761286e3e26818bc6`.
The workflow binary was copied before execution. Final test-only edits leave its
production hash unchanged. Each workflow report records its driver hash; the
baseline and first attempt predate the checker correction. Large JSON/protocol
files are losslessly compressed with uncompressed hashes in each `files.json`.
