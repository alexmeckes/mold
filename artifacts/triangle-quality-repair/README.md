# Count-preserving triangle repair — 2026-11-13

One planar edge flip repairs the authored skewed panel without moving a vertex
or reducing its triangle count. The fixed quality policy passes afterward.

| Measure | Original | Repaired | Required |
| --- | ---: | ---: | ---: |
| Vertices | 4 | 4 | Unchanged positions and identities |
| Triangles | 2 | 2 | Unchanged |
| Minimum triangle shape | 0.143590 | 0.815083 | ≥ 0.3 |
| Minimum angle | 7.125016° | 33.690068° | ≥ 10° |
| Maximum edge ratio | 1.984556 | 1.788854 | ≤ 4 |
| Maximum sampled distance to original | 1.75e-15 | 3.79e-16 | ≤ 1e-6 |
| Maximum sampled normal deviation | 0° | 0° | 0° |

The run uses one attempt, one accepted flip and one candidate quality evaluation,
terminating with `quality_reached`. The original document stays unchanged.
Protected attributes and source/candidate native roundtrips pass exactly in
their declared representation. Initial quality, final quality and protected-field
reports equal separate Rust inspections after native save/load.

[comparison.json](comparison.json) retains the request, complete result, policy,
source/executable hashes and validation commands. The compact
[source](source.json) and [candidate](candidate.json) are retained here; raw
requests, reports and native checkpoints remain in ignored
`artifacts/local/triangle-quality-repair-yilgwy1y`.

## Scope

`repair_triangle_quality` is a revision-checked, read-only Rust derivation. It
uses the existing triangle-rotation primitive with zero deviation and zero normal
angle bounds, preceded by exact rational planarity and affine UV0/UV1/RGBA checks.
No primitive guard or archived benchmark policy was changed.

Each accepted flip improves its local minimum angle. Whole-mesh minimum shape
and angle cannot decrease, and maximum edge ratio cannot increase. Global ties
are allowed so multiple equally poor patches can be repaired in succession.
Passing sources return unchanged. Unsupported or ambiguous charts remain intact.

The fixture's policy, coordinates and attribute fields were authored before the
run. Geometry remains the same planar patch, and affine attribute interpolation
is preserved. The sampled report remains `sampled_not_certified`; its tiny
nonzero distances are floating evaluation residuals. This is not a general
curved-surface remesher or visual acceptance test. Quad faces are not changed,
and the existing LOD pipeline does not automatically invoke this pass.

## Verification

Sol 6.1 agents implemented the core, CLI and Python workflow. The parent reviewed
the rational gates, work accounting and existing primitive guards, corrected
boundary adjacency for faces with holes, and ran focused checks:

- **16 model tests passed:** eight new repair tests and eight existing triangle
  rotation tests. Coverage includes exact fields/positions/counts, determinism,
  no-op, warped and non-affine rejection, seams/creases, optional channel presence,
  signed-zero corner samples, zero-work budgets, multiple-patch plateaus,
  primitive contacts, convexity and normal/deviation bounds.
- **One CLI integration test passed:** discovery/schema, missing/stale revision,
  passing no-op, bounded unsuccessful repair, unchanged mesh/history/revision,
  and precise-session rejection.
- **Four Python transport tests passed.** Rust owns geometry and acceptance.
- Pinned, locked release build passed with `CARGO_PROFILE_RELEASE_LTO=off`.
- Scoped Rust formatting, Python syntax, documentation links/JSON examples and
  `git diff --check` passed.

Build/test logs are in `artifacts/local/triangle-repair-validation-2yec7er5`.
GPU, visual, full-workspace and Clippy checks were not run. No performance claim
is made.

## Reproduce

With the release CLI and `attribute_review_import` example available:

```sh
python3 scripts/review_triangle_quality_repair.py
```

The driver creates fresh local output and fails if the frozen policy is not met.
See the [API guide](../../docs/triangle-quality-repair.md) for bounds and outcomes.
