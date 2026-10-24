# Flexible quad connection verification

Date: 2026-10-23. Optimization remains paused. Implementation was delegated to
three Sol 6.1 agents; the parent reviewed topology, API integration, contracts and
the combined workflow. The GPU path still performs CPU topology/solver planning
and publication validation, with actual GPU recipe construction.

## Implemented scope

- `adaptive_quad_bridge`: same-parity endpoint counts in 4..64, larger at most twice
  smaller, explicit or deterministic transition-sector starts, retained boundaries.
- `guided_irregular_quad_fill`: generated three-to-five-spoke grid disks, unequal
  spoke lengths, harmonic placement, optional hard center and selected reference.
- Direct model operations, named selections, Scalar programs, discovery metadata
  and `flexible_quad_connections_v1` native recovery guards.

These are bounded generated layouts, not universal remeshing or automatic edge-flow
inference. Folds, intersections, incompatible fields, precision failures and failed
solver tolerances reject. The combined asset is a topology fixture, not finished art.

## Combined workflow

Run from the workspace root into a fresh directory:

```sh
python3 scripts/verify_flexible_quad_connections.py --out artifacts/local/my-quad-connections
```

The successful run used `artifacts/local/flexible-quad-workflow-3`; its retained
[summary](workflow-summary.json) records the binary hash and actual executors.
The [JSONL example](../../docs/examples/flexible-quad-connections.jsonl) creates
8- and 12-sided open tubes, bridges their inner rims with 22 quads, caps both outer
rims using generated fills, and regenerates after changing both radii.

Independent raw-mesh checks establish 80 vertices, 156 edges, 78 quads, one connected
component, no boundary edges, opposite paired edge winding and Euler characteristic
two. Source vertices, edges, faces and fields remain exact. The driver exercises
private preview, commit, request replay, two expected failures, undo/redo,
native save/load and continued parameter editing. Each executor has 28 requests,
26 accepted and two expected rejections, plus a separate source-preservation session.

CPU reference and **Apple M5 Pro / Metal** produce exactly equal final meshes and
byte-identical GLBs. Both GLBs pass glTF Validator with zero errors and warnings
(two informational messages each). The final signed volume is approximately
20.582913; this is an independent raw-triangle measurement, not an analytic volume
claim. Geometry checks use orientation/connectivity/feature contracts as well as
CPU/GPU agreement.

The parent inspected the [GPU viewer](gpu/viewer.html), confirming the tapered
connected surface, visible quad transition and filled distal cap. The retained
[image](gpu/viewer.png) shows the reviewed state. Coarse faceting is expected;
this fixture does not promise smooth tangent continuity.

## Review corrections

Independent review found an empty-free-set reference bug: a minimal fill with a
hard center incorrectly attempted to project an empty array. The implementation
now validates the selected reference/configuration independently and leaves the
hard center exact; regression tests cover all three minimal spoke counts and
invalid references. Original f64 target corners are checked before conversion,
with the final represented residual and publication checks retained.

Contract review corrected the adaptive bridge maximum to 127 generated quads
(62↔64), disclosed inherited reference projection bounds and clarified optional
color-channel behavior. The final implementation keeps the existing 2:1 bridge
algorithm unchanged apart from internal helper visibility.

Two initial workflow harness assumptions were corrected: IDs are revision-scoped
across regeneration, and failed plans may advance the ID allocator without changing
published content, history, receipts or revision. The successful driver canonicalizes
connectivity for regeneration and checks exact published-state rollback. A synthetic
native test's direct-operation JSON nesting was also corrected before its passing rerun.

## Focused checks

All used the pinned toolchain, lockfile and `CARGO_PROFILE_RELEASE_LTO=off`:

- Bridge agent: six adaptive bridge tests and seven existing transition tests,
  all CPU reference, passed. Includes analytic planar area, Euler/orientation,
  valid odd counts, explicit sectors, fields, provenance and atomic rejection.
- Fill agent: seven generated-fill tests and five existing authored-fill tests,
  all CPU reference, passed. Includes irregular/noncircular geometry, three/four/five
  spoke layouts, unequal lengths, independently recomputed residuals and hard guides.
- API agent: six program tests, four schema tests and capability ordering/prefix
  checks passed on CPU reference. Both new native guard tests passed after fixture repair.
- Fill agent: two actual-GPU integration tests passed on Apple M5 Pro / Metal with
  exact reference agreement and unchanged source fields for bridges and fills.
- Parent: combined CPU/Metal workflow, GLB validation, changed-doc link checks,
  Python syntax and visual inspection passed.

## Full workspace gate

The parent ran `python3 scripts/check.py gpu --out artifacts/local/check-flexible-quad-1`.
The [recorded gate](check/summary.json) passed formatting, **31 Python checks**,
strict workspace Clippy, the release build, **1,470 Rust tests with zero failures
and one existing ignored manual diagnostic**, and reference/actual-Metal protocol
smokes with exact mesh agreement. The full test log is retained as
[compressed output](check/tests.log.gz). Its CLI binary hash matches the combined
workflow binary exactly. No benchmark or optimization claim is made.

Changed documentation links, the runnable example (also a CLI regression), retained
JSON and the workflow driver's Python syntax were checked. Existing retained
artifacts were preserved; disposable attempts remain under ignored `artifacts/local/`.
