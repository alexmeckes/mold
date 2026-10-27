# Verification and acceptance scope

The retained [summary](workflow/summary.json) is the final passing run. Its frozen
controls and recipes are retained beside it; geometry inputs, target domains and
tolerances were not changed to turn rejections into passes. The final binary hash
and driver/recipe hashes are in [run metadata](workflow/run-metadata.json).

## What passed

- Heightfield row-major sampling, both fixed diagonals, independent volumes,
  closed winding, semantic roles, invalid inputs and source attribute preservation.
- Strip exact target membership/coverage, shared-boundary height agreement,
  canonical intersections and connected disk validation before thickening.
  Tiny/sub-f32 outside samples, cliffs and nonconforming T-junctions reject.
- Rigid support checks both authored and represented target domains, finite output,
  upright/aligned placement and read-only failure behavior.
- Both environment cases: closed oriented parts, independent foundation/path volume
  formulas, 0.12 m vertical path thickness, foundation/path/terrain vertices and
  centroids, derived stair support, 100 actual support vertices per tree and all
  192 root vertices per tree checked against sampled terrain.
- 720 named tree-to-house-shell clearance pairs per case at 0.01 m. These cover
  the listed walls, gables and roof; they exclude tree-to-tree and general scene
  clearance, stairs, trim and doors. Deliberate tree junction/soil overlaps remain.
- Private prepare/commit, request replay, changed-case pre-commit isolation,
  live undo/redo, native loading and resolved assembly recovery.
- Exact CPU/Metal source meshes, assembly results and closed/open GLB bytes for
  both cases. No GPU scaling or cross-backend portability claim is made.

The fixed positional tolerance is 0.0002 m; support max_gap is 0.18 m. These are
sampled conformity/contact checks, not a continuous whole-scene collision proof.
Regeneration replaces the complete program emitted by Python recipes. Native
Scalar parameter regeneration is covered separately by document tests.

## Checkpoint boundary and identity

The original two-state save [correctly rejected](failed-history-checkpoint/failure.json)
at 64 MiB. The final run repeats that rejection and asserts unchanged live mesh and
revision. An independent fresh document constructs each changed case, saves a
single-case checkpoint, and matches its exact unrounded content to live regeneration.
That checkpoint is then loaded and the mesh/assembly verified again.

Allocation IDs are document-scoped. The driver's content comparison ignores only
allocation identity. The root reviewer also performed a stronger
[complete mesh graph check](checks/cross-document-identity.json): translating every
fresh vertex/edge/face ID by exactly 16216 reproduces every live mesh field,
incidence, attribute and coordinate. Both executors have identical live/fresh mesh
hashes. No coordinate rounding or tolerance matching is used in this check.

The baseline was already fully verified before the checkpoint-bound rejection.
The final run reuses that exact baseline native/GLB/view evidence with frozen
recipe and binary equality checks and recorded per-file hashes. It does not claim
that baseline construction was repeated in the resumed run.

## Checks and earlier rejection

[Focused Rust logs and helper fingerprints](checks/terrain-central-20261026/review-checks.json)
cover 7 strip, 3 support, 4 heightfield, 5 terrain/document/native, 21 schema,
2 capability-order/migration, 1 actual Metal geometry and 3 CLI tests. Counts are
per command; the terrain discovery test appears in both the terrain and schema
filters. The CLI suite also exercises actual GPU agent workflow parity.
The [strict quick check](checks/terrain-quick-accepted-20261026/summary.json) passes
formatting, workspace all-target Clippy, 212 Python tests, release build and
explicit-reference transaction smoke. The Python suite was rerun after the
[checkpoint strategy update](checks/terrain-central-20261026/python-checkpoint-strategy.log).
The full workspace test suite was not rerun. Documentation examples ran on the
[reference executor](checks/docs-protocol.json).

An [earlier full-scene attempt](failed-extra-triangulation/failure.json) hit the
existing 4096-face conversion bound while triangulating solely to name the whole
path. The strip now exposes a `faces` role directly. The redundant conversion was
removed without changing coordinates, topology guards or resource limits.

Original helper modules used by the driver are byte-identical to base commit
`8988ce6`; their supplemental hashes were captured after the build checks.
The final driver and recipe hashes are checked before and after execution.
Native/protocol `.gz` files preserve the original bytes. Reproduce fresh with the
commands in the workflow guide; never overwrite this retained directory.
