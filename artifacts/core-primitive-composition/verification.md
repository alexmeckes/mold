# Root review and verification

Execution was delegated to GPT-6.1 Sol agents for attributed inset, mixed-region
extrusion and workflow fixtures. Root reviewed the changes, implemented the planar
explicit-diagonal cap path, corrected the evidence grader and ran the checks below.
Optimization remains paused.

## Outcome and limits

[Final CPU/Metal report](workflow/summary.json): five complete workflows per executor,
one original workflow rejected. Successful stage/regenerated meshes and final GLB
bytes agree exactly between explicit CPU reference and **Apple M5 Pro / Metal**.
The report is deliberately **partial**, not blanket acceptance:

- Original `planar-box`: optional-channel inset and extrusion now succeed; the next
  bevel rejects protected seams introduced by UV authoring. The complete unchanged
  program rejects at revision zero with an empty published mesh. Its original final
  geometry gate remains unfulfilled on both executors.
- Separate `planar-beveled`: the same dimensions and bevel parameters, with bevel
  authored before UV1/colors, complete inset → extrusion → further inset and recovery.
  This does not replace the original fixture or count as its acceptance.
- Original bridge-shell extension: retains its dimension-relative f32 placement
  rejection and unchanged published bridge. No rounding or guard relaxation.
- Basic inset remains strictly convex/planar. Basic extrusion does not accept warped
  explicit quads. Mixed-region extrusions remain bounded single disks of triangles
  and quads. Normal fields depend on authored face partition.

The original five fixture files and expected manifest entries are identical to the
baseline. The bevel-first fixture is an additive sixth experiment. Concave-region
volume is independently checked at 14.515625; all completed workflows check manifold
incidence/winding, connectedness, fields, program counts, private preview/discard,
replay, parameter regeneration, rejected-edit atomicity, undo/redo and native
reopening followed by regeneration. Model tests independently cover nonconstant
channel transfer, cap edge flags, authored diagonals and explicit warped rejection.

## Checks run

All Cargo commands used pinned Rust 1.98.1 and `CARGO_PROFILE_RELEASE_LTO=off`.

| Check | Result | Exact log |
| --- | --- | --- |
| Model: attributed inset, planar diagonal composition, mixed extrusion, normal/curved extrusion, quad/variable shells | 29 passed | [model-tests](verification/model-tests.log) |
| Existing model, bevel, profiles, quad shading/review | 30 passed | [legacy-model-tests](verification/legacy-model-tests.log) |
| Document: normal/curved extrusion, shell composition, modeling primitives | 10 passed, explicit CPU test executor | [document-tests](verification/document-tests.log) |
| GPU shell/inset/extrusion and mixed-region continued topology edits | 1 passed, actual Metal | [gpu-tests](verification/gpu-tests.log) |
| Final mixed-region test after lint-only iterator correction | 5 passed, repeated subset | [mixed-final-tests](verification/mixed-final-tests.log) |
| Final verifier grader tests | 7 passed, repeated subset of Python suite | [grader-final-tests](verification/grader-final-tests.log) |
| Standard quick runner | 159 Python tests, formatting, strict workspace/all-target Clippy, release CLI build and reference integration smoke passed | [summary](verification/quick-2/summary.json), [Python log](verification/quick-2/runner.log) |
| Frozen workflows | Five completed chains and one rejected original, on each executor; exact successful stage meshes/GLB | [workflow summary](workflow/summary.json) |

This is **70 distinct focused Rust tests**, with the five mixed-region tests repeated
after the final test-only iterator edit. The complete workspace runtime suite was
not rerun. Workspace Clippy covers all targets but is not a substitute for runtime
coverage. No performance benchmark was run or scaling claim inferred.

## Review corrections and provenance

- Basic inset previously rejected optional channels globally; this was not silent
  attribute loss. The change adds explicit endpoint transfer and permits that domain.
- Explicit-diagonal acceptance uses the existing planar guard and preserves cap
  ordering/diagonal. Other legacy topology restrictions are unchanged.
- Both extrusion modules now iterate actual face arity and assign diagonals only to
  quad caps. The shared helper has exactly these two callers. Existing precision,
  orientation, intersection and resource checks remain in force.
- The verifier initially checked `holes`; root corrected it to the actual wire field
  `hole_starts` and added a regression. No authored geometry or tolerance changed.
- The first quick run failed Clippy on a new test's indexed range loop. Root changed
  it to enumeration and reran quick successfully. [Initial check](verification/quick/summary.json)
  and [lint diagnostic](verification/quick/clippy.log) remain retained.
- There is no new native wire shape or capability. Existing successful input semantics
  are unchanged. Current-engine native recovery is checked; old engines may load
  representable snapshots but reject regeneration using these newly accepted domains.

Baseline binary: `104d1b5bed1569dd6182edbeff7e42500196dee4f1a9f0cb4df4cac43bdf10d1`,
from starting commit `b97b6075321f934a17d46bedacd5055a15f46efe`.
Final workflow and quick-run binary:
`ad3a63754375de2c97683217d7f72a9f2556cc8ef573c5cd9e3a2c0879cf99c0`.
The immutable workflow binary was copied before execution; quick confirms the same
hash after the final test-only edits. Driver hashes are recorded separately in each
report: baseline and first attempt predate the final rejection-reporting extension.
The retained first attempt stops at the original protected-seam rejection; the final
attempt records it explicitly and continues the remaining fixtures.
