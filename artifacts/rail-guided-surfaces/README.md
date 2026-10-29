# Rail-guided surfaces verification

**Passed:** baseline and edited canopy on explicit CPU reference and actual
Apple M5 Pro / Metal, with exact source meshes, entity IDs, assemblies and GLB
bytes. Optimization remains paused. See the [feature guide](../../docs/rail-guided-surfaces.md)
and [editable program](../../docs/examples/rail-guided-surfaces/program.json).

The fixture combines a widening two-rail roof, two open-section gutters and a
closed support changing from a sampled circle to a rectangle along a named path.
The edit changes width, curvature, roof arch, gutter dimensions and support
dimensions. All four affected components change; one unrelated component retains
exact geometry, connectivity and attributes under fresh IDs.

The [summary](workflow/summary.json) records both variants and executors.
[Frozen metadata](workflow/run-metadata.json) records **956 source hashes**, the
release executable hash and fixed error bounds before the first native request.
The driver and an independent [post-run hash audit](workflow/post-run-hash-audit.json)
verified those hashes. Original recipes, exact compressed protocol journals,
native checkpoints and exports are retained alongside the reports.

View the [Metal baseline](workflow/gpu/baseline/full-viewer.html) or
[Metal edited canopy](workflow/gpu/changed/full-viewer.html); equivalent
[CPU baseline](workflow/reference/baseline/full-viewer.html) and
[CPU edited canopy](workflow/reference/changed/full-viewer.html) exports are retained.

| Independent measurement | Maximum error | Fixed bound |
| --- | --- | --- |
| Every authored mesh vertex, maximum coordinate error | 3.662109378410605e-6 | 2e-5 |
| Open-sheet surface area | 5.608142558788387e-6 | 2e-4 |
| Closed support and unrelated-solid volume | 1.4327228315957896e-6 | 2e-5 |
| Actual support end-cap centroid in assembly coordinates | 1.433978208874639e-6 | 2e-5 |
| Read-only authored path distance samples | Pass | 1e-12 |

Each open sheet has one component, one boundary loop and Euler characteristic one.
The roof has 25 vertices and 32 triangles; each gutter has 16 vertices and 18
triangles. The closed support has 24 vertices and 18 logical faces; both solids
have no boundary and Euler characteristic two. Deliberate 0.01 vertex displacements
reject for every component in both variants. Eight independent Python tests also
calibrate analytic flat-sheet area, section corners, volume, boundary topology,
actual cap displacement and assembly-frame errors, including f32 coordinates.

The measured cap centroid targets the roof's left/front rail point. This is a
sampled attachment-location check for separate components, not welded contact,
collision clearance, structural support or analytic continuity. The roof ends at
distance 6 on each rail; gutters follow the full rails and may extend beyond it.
The roof and gutters intentionally remain open sheets.

Both executors pass private preview/commit, idempotent replay, recipe replacement
with changed controls,
live undo/redo, exact current-state native reopening and GLB export. Current-state
checkpoints intentionally retire historical replay and omit undo/redo in the saved
copy. Focused document tests additionally cover full-history native round trips,
atomic rejection, local resource scopes and named-hole matching.

## Checks and scope

[The scope manifest](checks/scopes.json) records exact commands, executors and counts:

- 13 CPU model tests: [profile correspondence](checks/model-transitions.log) and
  [rail/open-section geometry](checks/model-rails.log).
- 25 CPU [document/resource tests](checks/document-resources.log).
- 134 [native persistence and capability tests](checks/native.log), including
  released-prefix migration, current/history/body forms and abandoned requests.
- 20 [CLI unit tests](checks/cli.log), including read-only section inspection and
  runnable direct-operation examples, plus one [semantic schema test](checks/schema.log).
- Two [canopy integration tests](checks/gpu.log): one CPU reference and one actual
  Metal test, including `SetParameters` regeneration and named boundary roles.
- [Quick integration](checks/quick/summary.json): formatting, **325 Python tests**,
  strict workspace/all-target Clippy, release CLI build and reference protocol smoke.

Release checks used `CARGO_PROFILE_RELEASE_LTO=off`; repository profiles were not
changed. The full workspace runtime suite was not rerun. [Visual review](checks/visual-review.json)
was unavailable because local browser use is disabled in Work settings; no visual
acceptance is claimed. CPU code plans topology and validates publication; the GPU
executor constructs recipes without a CPU fallback. No performance result is claimed.

## Review corrections and earlier checks

Review corrected cloning before resource limits, nonzero coordinate underflow,
the local scale used for sheet precision checks, matching consumer station bounds,
exact path-knot origins and measurement of the actual support cap. Authored targets
and final workflow tolerances were not rounded or loosened to pass.

The [first quick run](development/quick-1/summary.json) passed formatting and all
325 Python tests but failed strict Clippy on a redundant reference introduced
when authored loop copies were removed. Removing that reference changed no
geometry behavior. Focused Rust tests preceded this syntax cleanup; final quick
integration and the frozen paired workflow used the corrected source. An earlier
[Clippy pass](development/initial-clippy-pass.log) is retained as development
evidence, not substituted for the final check.

[sha256.json](sha256.json) covers every retained file except the manifest itself.
