# Subdivision form controls verification

This milestone adds `subdivision_directional_handles`, `subdivision_frame_fit` and
`subdivision_view_contour_fit`. They expose source-normal/axis/plane sample motion,
explicit geometric triangle-frame fitting, and authored orthographic contour
correspondences through direct Rust operations, named selections, scalar programs
and JSONL. The revision-guarded `sample_subdivision_frames` query exposes current
represented points, triangles, normals and oriented tangents. See the
[feature guide](../../docs/subdivision-form-controls.md).

Optimization remains paused. The CPU plans and validates these bounded inverse
solves; actual Apple M5 Pro / Metal and explicit CPU reference executors construct
candidates from the resulting recipes. There is no CPU fallback from a failing
GPU executor, and this milestone establishes no performance or scaling claim.

## Connected head workflow

The workflow continues the previous retained head checkpoint with four edits:
cheek motion along its frozen source normal, eyelid normal fitting, lip normal and
tangent fitting with an authored center, and cheek contour fitting in an oblique
orthographic view. Correspondences are explicit. The view test does not claim that
the chosen samples are automatically detected silhouette edges.

The source and edited cage remain closed, single-component meshes with 982
vertices, 1,960 edges and 980 quads (Euler characteristic 2). Subdivision gives
3,922 vertices, 3,920 quads and 7,840 triangles. Every edit retains topology, IDs,
UV channels, colors, materials, shading and edge fields. Patch boundaries, explicit
pins and outside vertices remain exact. Each stage independently audits actual
ordinary-subdivision sample positions and triangle orientations, rather than
accepting CPU/GPU equality alone as geometric proof.

The before and after native checkpoints reload exactly, and the same frozen
partial-blink and smile controls execute from both. Both source and edited cages
are subdivided and exported in neutral, partial-blink and smile poses. These are
engineering poses on a coarse fixture; they do not certify full eyelid closure or
finished character art.

## Accepted results

The [workflow summary](summary.json) passes with **18 exact CPU/Metal mesh pairs**
and **12 byte-identical GLB pairs**. All **24 GLB exports** have zero validator
errors and warnings using glTF Validator 2.0.0-dev.3.10; informational unused
attribute messages remain in the [individual reports](gpu/after-neutral-cage.glb.validation.json).
The [GPU evidence](gpu/evidence.json) and [reference evidence](reference/evidence.json)
retain independent geometric measurements:

| Control | Measured final error | Authored bound |
| --- | --- | --- |
| Cheek normal motion | 0.000005445 distance; 0.00000000372 forbidden motion | 0.0004 |
| Eyelid normal | 0.00041431 radians | 0.012 radians |
| Lip normal / tangent | 0.00044229 / 0.00026242 radians | 0.012 radians |
| Oblique cheek contour | 0.000072152 projected distance | 0.0004 |
| View depth, all cage vertices and samples | 0.0000000298 distance | 0.0002 |

Distances are model units. The edits are intentionally small; they exercise fitting
and contract enforcement rather than a large visual redesign. Both native
checkpoints replay exactly, and posed exports retain the frozen partial-blink and
smile controls. The three documented JSONL examples pass all **27 responses** on
the [explicit reference executor](examples/summary.json).

Visual review covered ten matched views: neutral cages from front and angle,
and neutral, partial-blink and smile smooth surfaces before and after the edits.
The cage remains continuous at this inspection scale. Existing cheek pinching,
small circular eye/lip features and uneven shading remain visible; neither the
renders nor the numerical audits certify finished anatomy or collision-free full
closure. Compare the [before cage](gpu/review-before-neutral-cage-angle.png),
[after cage](gpu/review-after-neutral-cage-angle.png),
[before smooth surface](gpu/review-before-neutral-smooth.png) and
[after smooth surface](gpu/review-after-neutral-smooth.png).

Native and mesh JSON snapshots are stored as deterministic gzip files. Hashes for
native files and protocols cover decompressed bytes; the inherited fixture hash
covers its original compressed file. [Retention checks](retention-checks.json)
verify 207 current runtime/build inputs, the frozen binary, driver, helpers, fixture,
examples, six complete protocol logs and 28 native/GLB artifact hashes.
The [source manifest](source-manifest.json) ties the accepted binary to the source.

## Full regression gate

The [full GPU gate](checks/summary.json) passes **1,408 Rust tests**, zero
failures and one existing ignored manual Metal diagnostic, plus **24 Python runner
tests**, formatting, strict workspace Clippy, release build and both explicit CPU
reference and actual Metal protocol smoke checks. The smoke meshes match exactly.
The [test count summary](test-counts.json) is derived from the complete
[test log](checks/tests.log). The final source also passed
[post-review Clippy](final-clippy.log) and [formatting](final-format.log).
The gate and connected head workflow used the same SHA-256-identified binary.
`CARGO_PROFILE_RELEASE_LTO=off` is a verification build setting; no engine
optimization was introduced.

[Documentation path checks](docs-checks.json) and the executed examples supplement
the runtime gate. Execution and review were performed on this Mac; GPU validation
here covers Apple M5 Pro / Metal, not other hardware or backends.

## Numerical and recovery review

The projected solve measures only its authored orthonormal axes, with full
cage-motion regularization and displacement-ball constraints. Independent tests
check an oblique one-free-vertex solution against an analytic active-radius result.
A relative pivot audit rejects ill-conditioned projected blocks; the identity
surface-handle path retains its original computation and precision behavior.

Frame inputs require mutually orthogonal normal/tangent directions within 1e-10.
Final angular errors compare against the original normalized authored tangent,
not merely an orthogonalized surrogate. Normalization supports well-conditioned
small meshes and extreme finite direction magnitudes. Every exact authored corner
target is audited after shared-corner coalescing, and target casting cannot hide
an error-bound violation. View origins and polyline operands are conditioned
against the minimum source edge to reject cancellation-dominated lifting.

A deliberately infeasible cheek handle rejects atomically after a preceding
private selection command; neither command publishes. The first complete driver
attempt also exposed an inherited replay request-ID collision. The engine correctly
rejected it. The accepted driver owns its replay-ID namespace; no request-deduplication
or native-history safeguards were relaxed. Checkpoints retain the inherited history
plus a batched replay of this workflow's successful commands. This is distinct
history, not history compaction.

## Scope and reproduction

These are explicit one-pass Catmull–Clark samples and geometric child-triangle
frames. They are not analytic limit-surface derivatives, smooth normal-field or G1
continuity guarantees, automatic silhouette extraction, perspective fitting, or a
certificate over every unsampled surface point. The common patch, precision,
resource, displacement, topology and field contracts remain in force.

Run from the repository root using the pinned toolchain and Cargo.lock. Always
choose new output paths under `artifacts/local/`:

```sh
python3 scripts/check.py gpu --out artifacts/local/subdivision-form-check-new
python3 scripts/verify_subdivision_form_controls.py \
  --binary target/release/mesh-cli --mode both \
  --out artifacts/local/subdivision-form-workflow-new
```

Implementation commit: `643e1f1` (runtime source). Accepted frozen CLI SHA-256:
`7c12bde3c864e2ab492c58019b5bbcbeef1e6ceacb5ce3d2de8f0e1247d8eae9`.
The source manifest records 207 runtime/build input hashes. Workflow summary hashes
identify the accepted driver, inherited fixture and helper scripts independently;
the replay-ID driver correction followed the runtime implementation commit.
