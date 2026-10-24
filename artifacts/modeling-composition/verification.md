# Connected profiles and detail-first shell composition

This milestone adds two separately discoverable operations: `quad_profile_network_blended`
and `directional_quad_shell`. Rust, named-selection, Scalar-program and JSONL paths
share the same contracts; native history and receipts require `modeling_composition_v1`.
Optimization remains paused. CPU planning and publication validation remain part of
GPU recipe execution; no performance or agent-success claim is made.

## Accepted behavior

- Uniform curved wall sections continue through bounded turns and shared branching
  junctions. Turn, T and X cases exercise signed depths and field preservation.
  Leaf taper domains must remain disjoint and cannot cross unrelated runs.
- New leaf ends add conforming longitudinal samples through floor collars, wall
  bands and shoulder collars, with ten-quad cores and four regular controls per
  cap. The public `vertices.end_grid_controls` role includes all four controls.
- Authored-direction shelling translates the detailed source into two skins. This
  permits detail-first construction on the [previously rejected receiver
  surface](retained-source-shell/README.md).
  Thickness measures paired-vertex separation along the normalized direction;
  local normal-plane separation is smaller on sloped faces.
- Legacy curved/refined profiles and averaged-normal shell operations retain their
  existing construction policies. Shared shoulder indexing now handles unequal
  inner/outer sample counts without changing equal-count behavior.

All existing geometry, field, precision, contact and resource checks remain active.
This is bounded construction, not arbitrary network blending or general offsetting.
An oblique Y fixture still rejects the convex-template precision audit. Optional
cap rows can construct valid cages and still fail subsequent subdivision precision.

## End quality

The [independent CPU report](end-quality/README.md) compares old zero/one-row and
new zero-row ends after one actual kernel subdivision pass. Both depth signs and
both ends use identical physical sampling regions and the same authored target.
For the lower 25×25 floor grid against the old one-row cap, RMS normal error falls
**8.02544° → 5.44258°**, maximum normal error **26.66455° → 21.31556°**, and RMS
height error **0.01426325 → 0.01048560**. Broader floor, wall and root bands also
improve RMS/maximum shape errors.

Raw normal variation does not uniformly improve: that floor region's RMS rises
6.68280 → 6.91849 radians/unit and maximum rises 35.08504 → 49.15785. Visible
pinching may remain. These finite measurements do not establish analytic tangent
continuity, continuous extrema or uniformly smoother shading.

## Native Blender comparison

The [six-case native suite](blender-final/README.md) executes real BMesh cutting/beveling,
region extrusion, Simple Deform and finite Catmull–Clark subdivision using
Blender 5.1.1. Three scales and two source orientations produce 36 compared stages.
Every oriented-polygon/cage-position comparison passes at absolute tolerance
`2e-6`; the largest coordinate difference is `4.76837158203125e-7`.

Both systems explicitly trim differing bevel end bands before comparison. The
native shell is directional extrusion, not a Solidify equivalence claim. Native
Subdivision disables limit projection to match one finite subdivision pass. UV0
and seam differences are pinned by stage; constant color, material, shading and
crease policies match. UV1 is absent, and differing derived triangles prevent a
claim of identical represented warped surfaces. The custom branched-profile
operation itself has no native Blender equivalence claim.

## Editable branched panel

The [retained workflow](workflow/README.md) records eight exact CPU/Metal mesh
pairs and six byte-identical GLB pairs. All twelve exports validate with zero
errors and warnings in the [Khronos reports](checks/glb/). A separate CPU-derived
intersection query on the saved final Metal mesh reports
[no intersections](checks/final-intersections.json).

The [runnable program](../../docs/examples/modeling-composition.jsonl) builds one
four-edge tree with a shared T junction and a right-angle turn. A compact source
has 144 quads; the detailed sheet has 419 quads, the directional shell 886, and
one finite subdivision pass 3,544. Explicit smooth shading follows subdivision.
Source adjustments, the graph, whole-sheet shelling and later edits use semantic,
count-checked targets rather than persistent numeric IDs.

The acceptance driver independently checks shared floor connectivity, the authored
Hermite taper, physical wall samples, all twelve regular end controls, 44 untouched
outside faces and their fields, every represented skin translation, and shell
volume `25 × 0.0625 = 1.5625`. It also checks bending invariants and subdivision
counts, then exercises editable recovery at both shell and final stages.

Reproduce with fresh output directories and an already-built CLI:

```sh
python3 scripts/verify_modeling_composition.py --out artifacts/local/my-modeling-composition
python3 scripts/blender_composition_compare.py --out artifacts/local/my-composition-blender
python3 scripts/verify_blended_end_quality.py --out artifacts/local/my-composition-ends
python3 scripts/check.py gpu --out artifacts/local/my-composition-gate
```

The first driver requires a real GPU by default and runs explicit-reference and
actual GPU executors. `--mode reference` is available for CPU-only diagnosis; it
must not be reported as GPU verification. Blender is only a comparison dependency.


## Review and final-binary audit

The [visual review](review/README.md) records both cage and smooth-shaded views.
Implementation review corrected an unequal-ring shoulder index and ensured that
all four interior end controls are published per cap. An independent Sol 6.1 review
of the shared shell refactor, f64 program path and native guards found no further
concrete issues.

The final CLI SHA-256 is
`d8ed64a3fbc0198320cea7bba3d49d099a52ce7e4c957b29b8f7df23b5394ed9`.
After refreshing the missing junction/turn discovery roles, the
[final-binary audit](checks/final-binary/summary.json) reran the complete documented
example on CPU and Metal. Both full meshes and GLB bytes exactly match the retained
workflow; the newly documented roles are discoverable. The final native Blender
suite uses this same binary and asserts all 42 complete raw mesh pairs during the
run, in addition to the 36 native comparisons.


## Final regression gate

The [final gate](checks/final-gate/summary.json) passes **1686 Rust tests,
zero failures and 1 existing ignored diagnostic**, **51 Python tests**, formatting,
strict workspace Clippy, release build, explicit-reference protocol smoke and actual
Apple M5 Pro / Metal smoke with exact mesh equality. Root executed:

```sh
python3 scripts/check.py gpu --out artifacts/local/modeling-composition-gate-final
```

The pinned Rust 1.98.1 toolchain and committed Cargo.lock were used with
`CARGO_PROFILE_RELEASE_LTO=off`, as recorded by the runner. No optimization or
production execution defaults changed. [Test counts](checks/test-counts.json)
are computed from the final run only.

The [initial gate](checks/initial-gate/summary.json) stopped because the native
capability-order test's explicit expected list omitted the newly appended
`modeling_composition_v1` entry. The existing prefix order was unchanged. The
expected list was corrected, its [focused check](checks/native-order-correction.log)
passed, and the complete gate above was rerun successfully. That initial failure
has not been hidden or included in the final passing count.
