# Orientation-only surface fitting: bounded workflow evidence

The new opt-in orientation mode fits represented finite triangle normals, optional
tangents and optional centers without freezing source triangle spans. The original
panel and independent Y attempts here preserve the exact retained source f64
coordinates, position/normal/tangent/center targets, pins, solver bounds and frozen
acceptance domains from [reference-guided reconstruction](../reference-guided-reconstruction/README.md).
The only operation change is `params.frame_mode = "orientation"`.

All four large diagnostic jobs exhausted their predeclared 600-second wall window
and were cooperatively cancelled. They published no geometry. The reports do not
establish nonlinear infeasibility, candidate quality, native recovery of a fitted
large candidate, or a successful production surface workflow.

| Fixture and configured executor | Terminal state | Work / iteration | Post-cancel source | Candidate, recovery and frozen CC1 gate |
| --- | --- | --- | --- | --- |
| [Original / reference](original-reference/report.json.gz) | Cancelled | 63 / 5 | Exact mesh and revision unchanged | Unexecuted; all 2,890 samples retained |
| [Original / Metal](original-metal/report.json.gz) | Cancelled | 63 / 5 | Exact mesh and revision unchanged | Unexecuted; all 2,890 samples retained |
| [Y / reference](y-reference/report.json.gz) | Cancelled | 69 / 3 | Exact mesh and revision unchanged | Unexecuted; all 1,156 samples retained |
| [Y / Metal](y-metal/report.json.gz) | Cancelled | 69 / 3 | Exact mesh and revision unchanged | Unexecuted; all 1,156 samples retained |

The last rejected trial in every terminal report reverses frozen source triangle
orientation. Earlier trials also encounter the unchanged degenerate/folded/ambiguous
quad guard. These are recorded trial rejections; cancellation is the job outcome.
Neither budget exhaustion nor rejected trials prove that no feasible solution exists.

## Execution and interpretation

The [budget declaration](declared-budget.json) predates execution: maximum work 128,
wall window 600 seconds per job, one-second polling, 1,800-second response windows
for native loading and conflict inspection, and 60-second responses for quick job
start/poll/cancel. The job wall window starts after starting its fitting job.
Cancellation is cooperative between checkpoints; an active geometry guard can finish
after the wall window. No budgets were changed and no additional attempts were run.

The four independent CLI processes ran concurrently, as recorded in
[execution scope](execution-scope.json). The immutable root-built CLI SHA-256 is
`49b6fd35220bfbc9ae1a4d8d8a567d5524fe13e513f06e8862844b013b83323c`.
Every fitting job is CPU planning, including the process configured for Metal.
Capabilities record each configured backend, but these cancelled jobs execute no
candidate GPU recipe. Their agreement is not a GPU construction or performance claim.

All four conflict reports have zero legacy rigid shared-corner contract conflicts,
zero independently fixed errors and zero proven pairwise contradictions. These
necessary-condition diagnostics leave nonlinear feasibility unresolved. The exact
CPU/configured-Metal conflict responses and terminal job states agree for each
fixture, as recorded in [summary.json](summary.json).

A diagnostic-only correction landed after building the workflow binary: orientation
diagnostics now normalize the authored tangent without orthogonally projecting it
after the orthogonality guard. The earlier projection was computed for every frame;
it affected measured tangent errors only when all three support corners were fixed.
All four reports contain zero such frames, so these fixtures have no affected
fixed-support tangent measurement. Support and pairwise-target reports, solver
behavior and publication are unchanged. The [fixed-frame scope proof](fixed-frame-scope-proof.json)
also checks this necessary support condition against the retained exact-domain
influence reports. Final-code verification is recorded separately in
[verification.md](verification.md), including the correction's regression test.

## Inputs and retained records

The [original](original-inputs/authoring-proof.json) and
[Y](y-inputs/authoring-proof.json) proofs record exact source and operation hashes.
Their input directories retain the source mesh, orientation operation and original
native-source provenance. Each operation equals its retained predecessor after
removing the single new mode field. Position quadrature and frame targets were copied;
they were not regenerated, rounded, resampled or selected using acceptance errors.
The historical native checkpoints remain at their original retained paths.

Each attempt retains raw `protocol.jsonl.gz`, the conflict report, progress snapshot,
terminal job, summary report, stdout, stderr, schema and budget. Converted protocol
JSON was checked to contain the identical record sequence and omitted from this new
package to avoid duplicate payload; all original local outputs remain intact.
[protocol-format-proof.json](protocol-format-proof.json) records the comparisons.
Recorded absolute paths identify runtime inputs and are not portable command scripts.

The [driver snapshots](drivers/source-hashes.json) preserve authoring, bounded-job
execution and the existing candidate recovery/gate driver. Reproduction should run
the current `scripts/` drivers from the workspace root with a newly built compatible
CLI and a fresh directory under `artifacts/local/`. The bounded driver discovers its
runtime operation schema and preserves rejection/cancellation honestly. If a bounded
job completes, normal configured publication, recovery and the unchanged single-CC1
gate must still run; diagnostic completion alone is not a published candidate.

## Supported controls and remaining acceptance

Independent small curved model/GPU fixtures change curvature and triangle dimensions
and verify actual Metal recipe execution with exact CPU payload agreement. A separate
CPU-reference document fixture verifies preview/commit/replay, undo/redo, native
save/reopen, named continuation and an independently authored finite point after
exactly one CC pass. Metal document recovery was not tested in this milestone.
Strict motion-bound rejection also passes. These focused results are documented in
[verification.md](verification.md); they establish bounded operation support and CPU
document recovery, not the large workflow gates.

The full original panel and Y quality/recovery gates remain unexecuted for a new
orientation candidate because no candidate completed within these declared budgets.
Existing historical fidelity failures are preserved. Continuous surface fidelity,
analytic tangent continuity and the production closed-solid workflow are not accepted.

[manifest.json](manifest.json) hashes this workflow package while excluding the
root-owned verification files and the manifest itself.
