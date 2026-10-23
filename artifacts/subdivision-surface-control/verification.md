# Subdivision surface control verification

This milestone adds three bounded modeling operations: `subdivision_surface_handles`,
`subdivision_contour_fit` and `subdivision_patch_fit`. They solve cage positions to
control explicitly addressed samples of one ordinary Catmull–Clark subdivision
pass. The read-only `sample_subdivision_surface` API lets agents obtain current
sample positions before authoring targets. Direct, named-selection and typed
program interfaces, discovery contracts, revision checks and native replay are
covered. See the [feature guide](../../docs/subdivision-surface-control.md).

Optimization remains paused. CPU code plans and validates the inverse solve;
Metal constructs committed candidates from its position recipes. This is not a
GPU inverse solver or a performance result. The explicit reference executor and
actual Apple M5 Pro / Metal executor ran the same authored modeling policy.

## Connected head acceptance

The [workflow summary](summary.json), [Metal evidence](gpu/evidence.json) and
[reference evidence](reference/evidence.json) record a cheek handle edit, a closed
eyelid contour fit and a lip fit to selected immutable reference triangles. The
existing connected head remains a closed, one-component cage with 982 vertices,
1,960 edges and 980 quads (Euler characteristic 2). One subdivision pass yields
3,922 vertices, 3,920 quads and 7,840 triangles.

All **17 CPU/Metal mesh pairs match exactly**, including topology and fields.
All **12 GLB pairs are byte-identical**. All **24 GLBs validate with zero errors
and zero warnings**, using Khronos glTF Validator 2.0.0-dev.3.10 (three informational
messages per export). Individual reports accompany each GLB; the aggregate is
[glb-validation.jsonl](glb-validation.jsonl).

| Edit | Samples | Independent RMS target error | Maximum target error | Maximum cage motion | Fixed vertices |
| --- | ---: | ---: | ---: | ---: | ---: |
| Cheek handles | 2 | 3.93451e-5 | 5.55016e-5 | 0.00654893 | 967 |
| Eyelid contour | 8 | 1.79650e-5 | 2.38884e-5 | 0.00345467 | 949 |
| Lip reference fit | 8 | 7.25045e-6 | 1.14755e-5 | 0.00152366 | 949 |

Errors and motions are in model units. The cheek permits maximum error 0.001;
eye and lip permit 0.0007. Their displacement limits are respectively 0.015,
0.008 and 0.009. The cheek fixes 20 boundary vertices and one explicit pin;
eye and lip each fix eight boundary vertices. Outside positions, pinned and
boundary positions, topology and all non-position fields remain exact.

The lip's final distance to its selected reference surface has RMS 7.11375e-6,
down from 7.29788e-4. Its maximum distance to the exact frozen f64 target is
1.14932e-5; the table reports the independently checked f32 solver target instead.
Both errors are audited separately so target casting cannot hide failure.

Before and after checkpoints reopen exactly. The same frozen partial-blink and
smile controls run from both checkpoints, including the previously inserted eyelid
vertices and routed mouth-corner poles. The post-edit partial blink reduces the
measured opening from 0.140467 to 0.129400; the smile raises its corners by
0.015625. Pose target errors are zero, and ordinary subdivision succeeds for all
six before/after neutral, partial-blink and smile poses. An infeasible handle
request rejects atomically.

Visual review covered all six smooth poses, plus front and angled cage views.
No new cracks were visible. The fixture remains coarse, with existing pinching
and uneven cheek shading; this does not establish finished character quality or
a complete eyelid closure. Screenshots retain the actual browser view:

![Edited cage](gpu/review-after-cage-front.png)

[Before smooth](gpu/review-before-neutral-smooth.png) ·
[After smooth](gpu/review-after-neutral-smooth.png) ·
[After partial blink](gpu/review-after-blink-smooth.png) ·
[After smile](gpu/review-after-smile-smooth.png)

## Numerical scope and review corrections

The solver accepts bounded quad disks with fixed boundaries and explicit pins,
using full source neighborhoods for its one-level sample stencils. Targets and
correspondences are frozen; neither fit continually switches targets. This is
sampled finite-subdivision control, not analytic limit-surface fitting, tangent
matching or a certificate over every unsampled surface point.

Thin eyelid bands exposed that an exact-placement rounding contract was unsuitable
for this new approximate inverse solve. Its final represented cage now consumes
at most half the caller's normalized convergence tolerance in quantization error,
while still satisfying the displacement radius, actual target-error bounds,
objective checks, source conditioning and cage geometry checks. Existing operation
precision policies were not relaxed. Recorded normalized quantization errors are
4.061e-7, 3.182e-6 and 2.861e-6, all below the requested 1e-4 / 2 budget. Tests cover
both successful thin-band rounding and rejection under an insufficient budget.
The convergence residual concerns the documented affine surrogate; actual rounded
sample error is audited separately.

The workflow embeds only the selected reference faces and their complete fields,
keeping the same target triangles within the existing JSONL request size bound.
No protocol limit was changed. Its append-only evidence journal avoids repeatedly
rewriting accumulated large protocol output; final protocol JSON is retained in
losslessly compressed form. Native checkpoints preserve history through batched
replay from the preceding retained fixture rather than compacting history.

## Reproduction and provenance

Use fresh output directories under `artifacts/local/`; never rerun over retained
evidence. The accepted driver is
[scripts/verify_subdivision_surface_control.py](../../scripts/verify_subdivision_surface_control.py):

```sh
python3 scripts/check.py gpu --out artifacts/local/subdivision-control-check-new
python3 scripts/verify_subdivision_surface_control.py \
  --binary target/release/mesh-cli --mode both \
  --out artifacts/local/subdivision-control-workflow-new
```

Implementation commit: `6ac35dce17db64ff87aaa6cdb212717a4c4803bc`. The
[source manifest](source-manifest.json) records 204 runtime/build input hashes,
and [retention checks](retention-checks.json) verify the copied evidence.

The workflow and both JSONL examples used frozen binary SHA-256
`56cd8a7dafacd5340ae1b568e3f6f814ac1e608b871504fb2cab328b3c51cd54`.
The driver SHA-256 is
`0b31c5d6c040cc5994486b1ec68749714e982d9142ad17cf4b16269ddbe47652`.
Fixture and helper hashes are in [summary.json](summary.json). The starting fixture
is the previous [quad shape control checkpoint](../quad-shape-control/gpu/after-fair-cage.native.json.gz).
Mesh snapshots and native JSON are gzip-compressed for retention; recorded raw
native and protocol hashes refer to their decompressed bytes. Complete JSONL
request/response records are retained for each executor.

## Validation

The [complete workspace gate](checks/summary.json) passes **1,388 Rust tests,
zero failures and one existing ignored manual diagnostic**, formatting, strict
workspace Clippy, 24 Python runner tests and reference/actual-Metal smoke. The
[workspace log](checks/tests.log) and [test counts](test-counts.json) retain the
results. The pinned Rust 1.98.1 toolchain and existing Cargo.lock were used with
release LTO disabled by the check runner. The final rebuilt CLI hash matches the
accepted frozen workflow binary exactly.

The [example results](examples/summary.json) record all 17 responses from the two
published JSONL examples passing through the explicit reference executor. Focused
checks cover independent quadratic solutions, active displacement bounds, actual
subdivision stencils including boundaries and 3/5 poles, malformed inputs,
rounding budgets, exact authored/frozen targets, selected reference geometry,
allocator-independent typed regeneration, revision rejection and native guards
for current content, history and abandoned request receipts. All three operations
also pass exact CPU/Metal execution comparison.

Seven legacy checkpoint test fixtures now truncate capability lists at their
intended historical boundary, replacing growing denylists. All 31 affected tests
passed with the CPU/reference executor; production capability handling is unchanged.
