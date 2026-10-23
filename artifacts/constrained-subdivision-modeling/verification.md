# Constrained subdivision modeling verification

This milestone adds joint position/frame/multi-view fitting, fairing that retains
surface constraints, curve-guided quad-cage brushes and paired contour spacing.
All four expose direct Rust operations, named selections, Scalar programs,
revision-guarded prospective inspections and JSONL discovery. See the
[feature guide](../../docs/constrained-subdivision-modeling.md).

Optimization remains paused. CPU planning and validation remain explicit; the
configured reference or actual Apple M5 Pro / Metal executor constructs recipe
candidates. There is no implicit CPU fallback and no performance or scaling claim.

## Connected head acceptance

The workflow starts from the previous retained form-control native checkpoint.
It applies five edits: a cheek position/frame target constrained in two orthographic
views, finite bending reduction while retaining those targets, an inflate brush on
the upper eye/brow region, and separate eyelid and lip gap controls with cage corner
pins. These are explicit sampled controls, not automatic anatomical inference.

The joint cheek target moves 0.02 model units and rotates the triangle normal by
0.06 radians. Constraints retain a 0.0015 positional tolerance and 0.02 angular
tolerance. The driver checks actual ordinary-subdivision positions, frames and
all-cage view-depth bounds independently of the new reports. A separate Python
Catmull–Clark stencil calculation checks bending before and after fairing against
the original source edge scale. Brush targets are reconstructed from the authored
profile, and gap, transverse and midpoint errors are measured from the output.

Every edit preserves topology, IDs, UVs, colors, materials, shading and edge fields.
Cage boundary vertices, explicit cage pins and outside cage vertices remain exact. The cage
has 982 vertices, 1,960 edges and 980 quads, one closed component and Euler
characteristic 2. One subdivision pass has 3,922 vertices, 3,920 quads and 7,840
triangles. A deliberately incompatible fairing target rejects an entire transaction,
including its preceding private selection command.

Native checkpoints replay exactly and retain inherited history. Before and after
checkpoints continue through the same frozen neutral, partial-blink and smile
controls, with cage and smooth GLB exports. These engineering poses do not certify
full eyelid closure, anatomical quality or continuous-time contact avoidance.

The [dual-executor summary](summary.json) records **19 exact CPU/Metal mesh pairs**
and **12 byte-identical GLB pairs**. All **24 GLB exports** have zero validator
errors or warnings; see [validator results](glb-validation.jsonl). Both native
checkpoints replay exactly on each executor. All **28 runnable-example responses**
pass on the explicit reference executor; see [example records](examples/summary.json).

Independent measurements from the [GPU evidence](gpu/evidence.json), reproduced
by the [reference run](reference/evidence.json), are:

| Check | Result | Authored bound |
| --- | --- | --- |
| Joint cheek position error | `4.9441e-5` | `0.0015` model units |
| Joint normal / tangent error | `0.0086183` / `0.0037591` | `0.02` radians |
| Fairing bending | `0.00202742` → `0.000878876` | at least 3% reduction |
| Fairing position / frame-corner error | `3.3039e-5` / `0.000234321` | `0.0015` model units |
| Brow brush target error | `9.0965e-5` | `0.0015` model units |
| Eyelid / lip gap error | `0.000105705` / `0.000112474` | `0.0015` model units |

The bending reduction is **56.65%**, measured on the selected finite subdivision
patch, not a global visual-quality score. The brush moves its sampled surface by
up to `0.0119132` model units. Gap edits target 90% of each original sampled gap;
their midpoint errors remain below `3e-8`. Every bound is independently checked
against represented geometry; final angular, projected and depth checks also pass.

## Visual review

The root reviewer inspected ten matched browser views: before/after neutral cage
front and angle, plus neutral, partial-blink and smile smooth views. Local cage
changes remain continuous without an obvious new tear or flipped region in those
views. The head remains a coarse fixture: round sockets, a blocky nose, small pose
excursions and visible cheek/feature pinching. These images demonstrate modeling
continuation, not a finished character or full blink closure.

| View | Before | After |
| --- | --- | --- |
| Neutral cage | [front](gpu/review-before-neutral-cage.png), [angle](gpu/review-before-neutral-cage-angle.png) | [front](gpu/review-after-neutral-cage.png), [angle](gpu/review-after-neutral-cage-angle.png) |
| Neutral smooth | [before](gpu/review-before-neutral-smooth.png) | [after](gpu/review-after-neutral-smooth.png) |
| Partial blink | [before](gpu/review-before-blink-smooth.png) | [after](gpu/review-after-blink-smooth.png) |
| Smile | [before](gpu/review-before-smile-smooth.png) | [after](gpu/review-after-smile-smooth.png) |

Open the [editable-cage snapshot](gpu/after-neutral-cage.html) or
[smooth snapshot](gpu/after-neutral-smooth.html) through a local HTTP server.
Edits use the headless API; these viewers are immutable inspection snapshots.

## Review and interpretation

All constraints enter one coupled projected objective. Fairing adds the same finite
subdivision umbrella residual used by the previous patch-fairing primitive; weights
do not override final authored tolerances. The final objective is evaluated against
represented surface samples, separately from the solver's internal affine estimate.
Review restored that distinction and retained the legacy public duplicate-address
rejection. Legacy surface/frame/view/fairing regressions pass alongside the new tests.

Curve profiles use physical model-space chord distances and local source-face
membership. Pinch depth is a length and scales tangential attraction by depth/width.
Near-coincident represented sample checks catch equivalent addresses and use
relative scale rather than an absolute tiny-geometry cutoff. Original f64 target
audits prevent a target lost during f32 conversion from silently passing.

Initial local driver attempts exposed insufficient motion support near a fixed
landmark and nonconvergence with weak regularization. The accepted workflow places
its authored cheek sample deeper inside the editable region and uses explicit
regularization settings; the requested motion and positional/angular tolerances
were retained. The example bump uses a better-conditioned regularization, and the
spacing example regenerates between two feasible positive gaps. No engine bound
was relaxed to make these fixtures pass.

These operations constrain one-pass geometric triangle samples. They do not provide
analytic limit normals, global fairing, automatic silhouettes, exact geodesic brushes,
continuous rim-clearance guarantees or collision-safe interpolation between poses.
Surface landmark locks use their stated tolerances; cage pins remain exact.

## Verification gate

The final [workspace gate](checks/summary.json) passes formatting, strict workspace
Clippy, the release build, **1,426 Rust tests with zero failures and 1
existing ignored manual diagnostic**, and **24 Python runner tests**.
The full workspace includes model, document/native, CLI and actual GPU regressions.
Explicit-reference and Apple M5 Pro/Metal protocol smoke both pass with exact mesh
agreement. See [derived test counts](test-counts.json) and the [Rust log](checks/tests.log).

Three GPT-6.1 Sol agents implemented and checked the model/document paths; the root
reviewer integrated discovery, examples and the connected workflow, reviewed shared
solver behavior and API bounds, and ran the final gate and visual review. Focused
coverage includes contradictory constraints, precision loss, depth bounds, finite
bending, brush masks/profile semantics, paired gaps, Scalar regeneration, native
capability guards and transactional rejection. Failed exploratory fixture runs and
superseded lint/format attempts are not counted as accepted evidence.

The [retention audit](retention-checks.json) verifies 211 frozen runtime/build inputs,
the accepted driver/helpers/fixture/examples, six protocol hashes and 28 exported
native/GLB artifact hashes. Compressed native/protocol hashes cover their decompressed
bytes; the source fixture hash covers its original gzip bytes. The tested binary
matches the connected-workflow binary exactly. [Documentation checks](docs-checks.json)
verify local link paths; the four example programs also execute successfully.

## Reproduction

Use the pinned toolchain and Cargo.lock from the workspace root, with a new output
path each time. Retained evidence must not be overwritten.

```sh
python3 scripts/check.py gpu --out artifacts/local/constrained-check-new
python3 scripts/verify_constrained_subdivision.py \
  --binary target/release/mesh-cli --mode both \
  --out artifacts/local/constrained-head-new
```

`--probe` is an edit-only diagnostic mode and is not the full acceptance run.
The gate records `CARGO_PROFILE_RELEASE_LTO=off` as a verification build setting;
repository profiles and engine optimization scope remain unchanged.

Implementation commit: `6cbe619`. Frozen CLI SHA-256:
`66a527534a310569dba33ffcfde92de5ed5c4ed1c2f25f549b7a4b680068113b`.
The source manifest records 211 runtime/build input hashes; workflow summary hashes
identify the accepted driver, helpers and inherited compressed fixture independently.
