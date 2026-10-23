# Subdivision-ready character topology verification

Optimization remains paused. GPT-6.1 Sol agents implemented and cross-reviewed the
three geometry modules; the orchestrator integrated and reviewed the Rust operation,
selection, scalar-program, JSONL discovery and native recovery layers. Geometry
planning and exact distance audits run on the CPU. Published geometry uses the
configured recipe executor, with no implicit CPU fallback.

- `quad_patch_replace` replaces one mixed triangle/quad/polygon disk with authored
  quads, retaining its boundary and certifying a conservative bidirectional error
  bound over the represented triangle surfaces.
- `quad_inset_band` creates nested quad rings and a cap within one bilinear chart,
  with signed normal offsets from that original chart.
- `quad_strip_remove` removes one closed interior row between two regular quad
  rows, retaining both outer boundaries and certifying a conservative whole-surface
  error bound through an exact rational correspondence overlay.

The [feature plan](../../docs/subdivision-topology-plan.md) links the exact topology,
attribute, precision and resource contracts. All three support named outputs,
count-checked program targets, previews, replay and native continuation. The
`subdivision_topology_tools_v1` capability covers current content, history and
retained receipts, including abandoned branches.

## Review changes

Review replaced an approximate patch-distance allowance with exact rational
triangle distances and midpoint subdivision. The certificate remains conservative:
an opposite-diagonal coplanar patch can reject a very small requested bound when
the depth-eight audit cannot prove it. Failure is explicit and atomic; no tolerance
is enlarged or sampled fallback substituted.

Cross-review found cancellation in inset boundary attributes. Surviving corner
values now copy exactly, with regressions for extreme UV dynamic range and signed
zero. Program strip-error limits retain f64 precision, including the case where
`0.24999999999` would otherwise round upward to `0.25` in f32. The scalar and direct
inset APIs both default omitted normal offsets to zero.

Independent tests cover planar area, exact retained identities/fields/policies,
full-surface threshold acceptance and rejection, warped cages, smooth subdivision,
parameter regeneration and native recovery. Regeneration moves a retained ring
from radius 0.76 to 0.70; it is checked geometrically without depending on new IDs.
The focused tests use the CPU reference executor. GPU claims below come from the
actual configured Metal executor and frozen-binary workflow.

## Connected head acceptance

The [frozen-binary workflow](head-final/summary.json) passes on explicit CPU reference
and actual Apple M5 Pro / Metal. All **11 full mesh snapshots match exactly**, and
all **eight GLB pairs are byte-identical**. All [16 GLB exports](gltf-validation.json)
validate without errors or warnings. The Sol agent ran the final workflow; the
orchestrator validated exports and reviewed the actual browser viewer.

A triangulated eye face plus an adjacent quad is replaced by two authored quads.
The eye-first closed cage has 66 quads and passes two smooth levels, producing
264 and 1,056 quads. Both eyes and the mouth receive recessed chart bands and caps,
producing a 90-quad closed cage. All 12 original cap corners independently measure
signed depth -0.10 within 3.1e-8. Mirror symmetry is exact before deliberately
removing one support row from the left eye.

That cleanup leaves an 88-vertex, 86-quad cage. Jaw and cheek deformation uses
66 fixed pins, eight hard-handle vertices and 14 free vertices; independent signed
volume changes by only 1.15e-8 relative to the input. Same-process native reload
restores the cage exactly and supports subsequent deformation and subdivision.

The full deformed head reaches **344 and 1,376 smooth quads**. Every output face
uses smooth shading; every edge has zero crease. Independent retained-vertex
Catmull–Clark stencils agree within 5.87e-8. Each stage remains one closed oriented
component with Euler characteristic two. Retained vertices move at both levels,
so this is smooth sampled subdivision rather than all-sharp faceted refinement.
The strip error certificate bounds the cage's represented triangle surfaces; it
is not a bound on the later subdivided surface.

The [front capture](head-final/gpu/review-front.png) and
[three-quarter capture](head-final/gpu/review-three-quarter.png) show the actual
[Metal viewer](head-final/gpu/head-smooth-level-2.html). This is an authored modeling
acceptance head, not finished character art. It does not retrofit or establish
smooth-subdivision support for every prior mixed-face cut cage. Generated attribute
policies have focused model tests; the head's independent field checks cover
retained face UV0, not a complete separate UV1/color oracle.

## Full workspace checks

The orchestrator's [workspace run](checks-complete/summary.json) passes **1,248 Rust
tests, zero failures and one existing ignored manual diagnostic**, formatting,
strict workspace Clippy and 24 Python runner tests. Explicit-reference and actual
Apple M5 Pro / Metal smoke checks pass with exact mesh equality. The
[test summary](test-summary.json) records the totals. Its binary hash matches the
head acceptance, and every file in the frozen source manifest still matches.

## Schema and API checks

The [schema/documentation audit](schema-reviewed/report.json) validates all 33
schemas, 139 operation contracts and 326 example requests. The orchestrator also
executes all five requests of the new JSONL example on explicit CPU reference and
actual GPU execution. Schema validation checks syntax and declared contracts;
execution coverage comes from the focused tests and workflow, not from treating
every documentation example as an executed model.

## Reproduction

Use the pinned toolchain and Cargo.lock, with `CARGO_PROFILE_RELEASE_LTO=off`.
Choose fresh output directories; retained evidence is never overwritten:

```sh
python3 scripts/check.py gpu --out artifacts/local/subdivision-check-new
python3 artifacts/subdivision-topology-tools/verify-head.py \
  --binary target/release/mesh-cli --mode both \
  --out artifacts/local/subdivision-head-new
python3 artifacts/subdivision-topology-tools/verify-schema.py \
  --binary target/release/mesh-cli --out artifacts/local/subdivision-schema-new
```

The schema audit requires `jsonschema`. The [source manifest](source-manifest.json)
records the changed crate sources, lockfile, toolchain and runnable example against
the frozen executable. There is no performance or general GPU scaling claim.
