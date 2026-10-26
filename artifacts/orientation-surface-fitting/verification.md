# Orientation fitting verification

Optimization remains paused. Sol 6.1 agents implemented geometry, API integration,
and workflow fixtures. Root reviewed the changes and ran all Cargo checks from the
workspace root with pinned Rust 1.98.1, Cargo.lock and
`CARGO_PROFILE_RELEASE_LTO=off`. The workflow agent used a root-built immutable CLI.

## Focused checks

| Check | Result | Executor and scope |
| --- | --- | --- |
| Model precise tests | 62 distinct passed | CPU; 61-test final solver run plus six final diagnostics tests, five repeated |
| Document reconstruction/orientation integrations | 3 distinct passed | CPU reference; independent curved targets, prepare/commit, replay, fixed fields, undo/redo, native reopening and CC1 continuation |
| Document precise unit tests | 7 passed | CPU; native history and atomicity |
| Document schema tests | 20 passed | CPU |
| Named/scalar form and historical wire tests | 4 passed | CPU |
| CLI unit tests | 16 passed | CPU reference; discovery, successful private worker, budget exhaustion, cancellation, stale revisions and nonmutation |
| GPU orientation/reconstruction integrations | 3 passed | Two actual Apple M5 Pro/Metal tests; one CPU strict-motion rejection |

These are **115 distinct focused Rust tests**, not a full workspace runtime run.
Repeated tests are not counted twice; the [result index](verification/summary.json)
retains exact names and logs. The 61-test model run includes the decoded-objective
report correction. The final six diagnostics tests cover the subsequent removal of
an unintended tangent projection. Curved document recovery was rerun after that
correction. The two Metal integrations cover the final solver and decoded reporting;
the later change only affects read-only fixed-support diagnostics.

The curved fixtures author finite CC1 centers, normals and first-edge tangents from
independent quadratic geometry. They require nonzero deformation, test strict
rejection, retain fixed coordinate bits and production fields, and compare complete
CPU/Metal payloads. Their success does not imply the original or Y fidelity gates pass.

The [final quick runner](verification/quick/summary.json) passes formatting,
**152 Python tests**, strict workspace Clippy, release build and explicit-reference
protocol smoke. The final CLI SHA-256 is
`104d1b5bed1569dd6182edbeff7e42500196dee4f1a9f0cb4df4cac43bdf10d1`.
The runner's Python self-test output includes simulated GPU-runner messages; actual
Metal evidence comes from `gpu-orientation-final.log`, not those mocked messages.

## Review and superseded checks

Root reviewed authored-f64 preservation, normalized orientation Jacobians, decoded
validation/reporting, motion-ball projected residuals, fixed-support diagnostics,
job lifecycle, schema references and evidence scope. The final implementation uses
one scalar diagonal per vertex for Euclidean motion-ball stationarity. Nonfinite
Jacobian/residual values reject. Original frame addresses validate before corner
expansion, including normal-only requests. Diagnostics retain exact normalized
authored tangents and distinguish rigid contract conflicts from necessary
infeasibility conditions. Private jobs preserve the latest rejected-step observation.

Retained superseded logs include an intermediate compile failure after a missing
block-residual binding, Clippy findings, and a historical-JSON fixture that used
f64 decimal literals for existing f32 solver fields. Those issues were fixed; the
wire test now compares exact canonical f32 values. Production solver types,
authored target arithmetic, tolerances and geometry guards were not loosened.
Intermediate runs are not counted as additional passes.

## Workflow and binary scope

The [workflow evidence](README.md) records the unchanged original panel and Y
attempts separately from the regression fixtures. Each fitting job is CPU planning,
even in a Metal-configured session. A private result is not a prepared or published
candidate. A rejected, cancelled or budget-exhausted attempt does not execute a
candidate quality gate or establish infeasibility. Four workflow processes ran
concurrently with some root checks; timings are not a performance comparison.

The workflow CLI SHA-256 is
`49b6fd35220bfbc9ae1a4d8d8a567d5524fe13e513f06e8862844b013b83323c`.
It contains the final solver and decoded-objective report. The later production
change removes the tangent projection used by fixed-support error reporting in
conflict inspection. That prepared tangent affects a reported error only when all
three support corners are fixed. The retained workflow scope proof and all four
actual conflict reports show zero such frames for these exact authored targets;
there is no affected fixed-support tangent measurement in these attempts.
The final quick CLI includes this correction; it does not imply a rerun of the
large workflow checkpoints. Tests, formatting and schema-preserving source layout
also differ between builds. Exact workflow reports and source hashes take precedence
over inferred equivalence.

The [source hashes](verification/source-sha256.json) identify the reviewed final
implementation. Existing evidence packages were not overwritten.

Root independently audited all 65 workflow-manifest files, 25 final source hashes,
both retained native checkpoints and all four raw protocol streams. The
[audit](verification/evidence-audit.json) confirms terminal cancellation, identical
before/after meshes (including position bits), unchanged job revisions and zero
candidate publication commands. The [documentation check](verification/docs-check.json)
checks changed-document local links and preserves existing heading anchors.
