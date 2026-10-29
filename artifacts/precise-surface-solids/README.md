# Precise surface solids verification

**The explicit precise canopy workflow passes.** Both original parameter sets
pass CPU reference and actual Apple M5 Pro / Metal, with exact logical meshes,
IDs and GLB bytes. See [the final summary](canopy/summary.json) and
[frozen inputs and source hashes](canopy/metadata.json). Optimization remains paused.

This verifies the new explicit precise path. The original ordinary-f32 shell
still rejects under its unchanged placement guard on both executors, before
either original staging variant can publish. Those fresh negative controls are
retained in [reference](canopy/reference-ordinary-guards/report.json.gz) and
[GPU](canopy/gpu-ordinary-guards/report.json.gz) reports.

## Acceptance scope

The driver imports the original program controls, source operands and independent
geometric expectations. It removes ordinary roof shelling/staging, constructs and
stages the independent gutter/unrelated parts first, then constructs the original
unstaged connected roof. This ordering avoids transient unjoined surface contact;
it changes no retained step operands or final coordinates. After explicit program
baking and precise entry, it applies f64 quad shelling and the original roof
translation. Exports use the original assembly placements.

Baseline thickness is **0.1**; changed thickness is **0.12**. No target dimensions,
source coordinates, geometric guards or original acceptance tolerances changed.
Both roof solids contain **70 vertices, 136 edges and 68 quads**, with closed
oriented topology and Euler characteristic 2. The roof, fascia and lip remain
connected; the gutter remains open and the unrelated solid remains unchanged.

| Independent measurement, worst over both cases/executors | Measured error | Gate |
| --- | ---: | ---: |
| Source/model vertex coordinates | 1.0656095845718028e-6 | 2e-5 |
| Surface area | 1.2391538746214792e-6 | 2e-4 |
| Closed-solid volume | 5.029713001647451e-8 | 2e-5 |
| Precise roof paired-normal thickness | 1.1518563880486e-15 | 8e-7 |
| Decoded GLB roof paired-normal thickness | 1.4218709798452522e-7 | 8e-7 |
| Decoded GLB world position, Euclidean | 2.3246343559480189e-7 | 4e-7 |

The GLB verifier decodes actual f32 POSITION buffers and serialized node
transforms. It checks all corners, complete oriented triangle multisets,
connectivity, represented diagonals and thickness. Negative controls reject
displaced vertices, reversed triangles, changed diagonals, duplicates and missing
triangles. Cyclic corner rotations preserve orientation and are accepted.

**Export tolerance covers f64 mathematical node evaluation.** It does not promise
the same error for an arbitrary engine's f32 world arithmetic. The separate
f32-consumer diagnostic peaks at **4.120844456211268e-7**, slightly above the
4e-7 mathematical export gate. This is reported separately, not hidden as a pass
of that additional runtime policy. No engine-rendered or cross-backend result is
claimed.

Preview/discard/commit, request replay, invalid-edit atomicity, undo/redo, native
save/load and unchanged unrelated topology/attributes pass. Both controls are
rebuilt through the explicit program-bake/precise boundary; live Scalar programs
inside precise mode remain unsupported. The [post-run audit](checks/post-run-hash-audit.json)
checks all **974 frozen source files** and the release executable hash.

## Reports and viewers

- [CPU baseline](canopy/reference-baseline/report.json) and [changed](canopy/reference-changed/report.json).
- [Metal baseline](canopy/gpu-baseline/report.json) and [changed](canopy/gpu-changed/report.json).
- [Baseline viewer](canopy/gpu-baseline/viewer.html) and [changed viewer](canopy/gpu-changed/viewer.html), generated from decoded GLB triangles.
- [Old native compatibility](checks/legacy/report.json): an existing retained precise checkpoint loads with exact f64 position bits, f32 attribute bits and topology/IDs, then resaves the exact native envelope.
- [Visual-review availability](checks/visual-review.json): browser use is disabled in Work settings, so no visual acceptance is claimed.

The [coverage summary](checks/coverage-summary.json) records **2,274 passing Rust
tests across all 442 workspace test executables**, with six existing manual
fixture/profiling diagnostics ignored. All doc-test commands pass. Final
[quick checks](checks/quick/summary.json) pass formatting, **335 Python tests**,
strict workspace/all-target Clippy, release build and reference smoke. The
[actual Metal smoke](checks/smoke/summary.json) also passes with exact reference
mesh agreement. Release checks use the pinned toolchain, lockfile and
`CARGO_PROFILE_RELEASE_LTO=off`.

Workspace coverage is split across two recorded runs. The initial full run
completed 329 test executables, then encountered a stale chamfer assertion.
The [parent-commit reproduction](checks/parent-regression-proof.json) confirms
the same assertion fails at `d1073c82`: current contracts consume selected creases
at degree-one and fully selected trivalent corners. The test-only correction
checks those supported cases and retains degree-two rejection. No geometry
implementation or guard changed. Its [24 focused checks](checks/chamfer-contract/tests.log)
pass. The [continuation](checks/workspace-continuation/summary.json) reuses only
the successful Cargo-fresh executables, verifies that this test file is the only
source change, runs all 113 remaining/failed executables and all doc tests, and
checks executable hashes. This is complete workspace coverage across runs, not a
claim that the original `check.py gpu` invocation passed in one attempt.

The canopy was rerun after that correction with newly frozen source hashes. Its
[mesh JSON and GLBs remain byte-identical](checks/exact-output-bytes.json) to the
earlier accepted run. Focused development logs cover shell, placement, export,
document recovery and CLI discovery; earlier failures remain visible.

## Retained development failures

- `development/precise-canopy-attempt-1`: correctly rejects temporary gutter/roof
  contact when the independent consumers are constructed after the unstaged roof.
- `development/precise-canopy-attempt-2`: verifier incorrectly required f32
  assembly-frame serialization for this explicit f64 export path. The original
  mesh gates are preserved; placement is now checked in the actual GLB.
- `development/precise-canopy-attempt-3`: preliminary binary predates the implicit
  quad export fix. Roof/gutter export pass, unrelated component rejects.
- `development/precise-canopy-final-1`: all four model and roof-export checks pass,
  but unrelated triangular export rejects a cyclic corner-order difference.
  Final code compares oriented multisets and audits the actual local export order.
- `development/precise-surface-solids-check-1` and `-3`: strict Clippy rejects test
  style issues, corrected without geometry changes. `-2` completed formatting,
  335 Python tests, Clippy and release build; root interrupted workspace compilation
  after the export regression was found, so it is not a workspace-runtime pass.
- `development/precise-surface-solids-legacy-1`: old native loading succeeds;
  the verifier wrongly compared compact native f32 decimals with API-widened
  decimals as f64. The corrected compatibility check compares typed bits.
- Focused agent logs retain ordinary quad triangulation/role mismatches, a stale
  GPU statistics field, export negative-control calibration, and the first CLI
  implicit-quad export failure. Final focused reruns pass.
- `development/workspace-stale-test-failure` retains the original full run and
  stale chamfer assertion. `development/accepted-canopy-before-test-refresh`
  retains the first complete passing canopy before the test-only correction.

Reproduce the workflow with the command in the
[feature guide](../../docs/precise-surface-solids.md), always using a fresh ignored
output directory. `sha256.json` records the retained files; native and protocol
paths inside reports describe their original execution locations.

Large JSON/native reports are losslessly gzipped; [the retention audit](checks/retention-audit.json) records their original byte hashes. Decompress native files before passing them to `precise_load`.
