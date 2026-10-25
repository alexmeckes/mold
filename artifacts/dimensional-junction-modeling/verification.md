# Dimensional junction modeling: partial acceptance

Optimization remains paused. This change adds two bounded modeling operations,
dimensional_profile_junction and boundary_blending_rows, with direct operations,
named selections, scalar programs, discovery, private previews, replay and native
capability checks. **The full requested workflow does not pass acceptance.**
Original curved-section support and strict f32 representability remain blockers;
the fixtures, dimensions and numerical guards were not weakened to obtain passes.

## Implemented and reviewed

Dimensional junctions shape selected interior profile bands using width, signed
depth, shoulder radius and blend length. The complete selected boundary, incoming
mouths and exterior fields remain exact. Supported central fans have 6..16 quads;
fans through ten retain alternating-core correspondence, while larger fans use a
bounded generated quartet. Both stages audit precision, followed by final
represented contact and original-to-final distance checks. This is a bounded
operation with required source topology, not arbitrary junction remeshing.

Multiple blending rows use incremental physical spacing at each depth/station,
explicit source continuation, slope falloff and named per-depth vertex roles.
The standalone two-depth example and a meaningful slope-falloff edit have exact
complete indexed CPU/Metal mesh equality. Existing constrained fairing can use
the row outputs as exact pins.

The final nominal independent Y has unequal 7/9/11 incoming samples and actual
floor, walls and upper shoulders. Its composed fairing on the 30-face subdisk reduces the measured
bending objective from 0.18936325535 to 0.15104834940, with all ten row pins exact.
Its finite position constraint error is about 0.04023246 under the authored 0.5
bound; this is not an exact position lock. Open subdivision covers all 1,156 frozen
physical quality samples. Coverage is not target fidelity: in the central region,
height RMS/max error is 0.0729466/0.314444 model units and normal RMS/max error is
18.9794/55.4843 degrees against the independent target. No Y fidelity threshold
or improvement over a baseline was established. Complete metrics are retained.

## Required failures

The unchanged original panel uses a genuine 242-face disk with all 45 physical
incoming samples. The operation rejects mixed signed heights about its straight
lip baseline. No candidate publishes, so the original 2,890-sample strict quality
gate is unmet. The prior result's known height/variation regressions are retained;
its normal improvement alone is not a joint quality pass.

The independent Y's exact vertical walls are incompatible with fixed-Z
directional shelling. The existing centered normal shell at thickness 0.0625
also rejects. At reported vertex 42, the nearest f32 x coordinate has error
8.259052775e-8, exceeding the unchanged 6.505636347e-8 local placement bound.
The independent arithmetic diagnostic verifies the rounding obstruction; it does
not independently reconstruct the kernel's local feature scale. Shell subdivision
cannot run without a published shell.

The frozen +10-degree branch variant rejects at coarse dimensional placement on
both explicit reference and actual Metal, with the published state unchanged.
The -10-degree variant constructs, but its normal shell also hits a precision
bound. See final run summaries for exact per-stage outcomes and any other rejected
variants; rejected stages are never counted as completed geometry.

## Verification scope

The focused model suite passes five tests, including T/Y/X construction, raised
relief, section dimensions, nonradial mouth frames and ten-star correspondence.
T/Y have unequal incoming counts; the positive X fixture uses equal counts.
There is no claim of an isolated combined-stage-motion-gap regression test.
The independent Python suite passes 99 tests. The complete workspace gate passes **1,819 Rust tests, 0 failed, 1 existing
ignored diagnostic**, plus strict Clippy, formatting and reference/actual-Metal
smoke with exact mesh equality. The first runner self-test stage had 97 Python
tests; the final separate Python run has 99.

The long workflow uses an immutable CLI snapshot with SHA-256
73a729388b7bce5222397e67f3b9242266f5667a02400292d1864f08e4ce257d.
A later metadata-only correction clarifies that the first core-valid template can
still fail final composed audits; geometry algorithms are unchanged. Final CLI
discovery and reference/Metal smoke use SHA-256
54e90daaf3cc2aa0147cda9e354e6842921801ebdd6a8af0e5461a5eee577e01.
The final contracts exactly match source; its row-example mesh equals the frozen
workflow executable. Implementation commit: 9703a12.

Root visually reviewed the reference cage and final nominal open subdivision in
isometric and top views. The open surface is connected with three incoming mouths
and visible density variation; there are no visible cracks or missing faces.
This is neither a finished shelled asset nor independent proof of surface quality.
CPU topology planning, configured recipe execution and CPU publication validation
remain distinct. No performance or scaling claim is made.

The dimensional edit checkpoints each start from the saved baseline. Current
CPU/Metal cage files remain within the unchanged 64 MiB bound (largest observed
9,522,255 bytes); this size evidence covers those independently restored edits.
It does not establish a bound on indefinitely accumulated editing history.

## Final workflow results

| Frozen input variants | Actual reference and Metal results |
| --- | --- |
| Baseline and eight dimensional edits | Nine cages, native recovery, row/fairing audits and complete open subdivisions per backend; all 1,156 samples covered per variant |
| Second branch angle −10° | Cage, native recovery and open subdivision on both backends; all 1,156 samples covered |
| Second branch angle +10° | Atomic coarse-placement rejection on both backends; no candidate or downstream geometry |
| Normal shell, thickness 0.0625 | Rejected on both backends for all ten constructed variants; shell subdivisions unexecuted |
| Unchanged original curved panel | Atomic mixed-sign section rejection; original joint quality acceptance unmet |

There are **20 exact complete indexed CPU/Metal mesh pairs** and **20 exact GLB
byte pairs**: eighteen from the baseline/edit matrix and two from the −10° source.
The +10° rejection contributes no geometry pair. All 40 GLBs pass Khronos glTF
Validator 2.0.0-dev.3.10 with zero errors and zero warnings; 600 informational
unused-object/tangent notices remain. File sizes and SHA-256 hashes were independently
rechecked. Root also compared all nine complete baseline/edit quality reports and
all eight dimensional-edit reports between executors; they match exactly.

All eight dimensional edits move matched source controls by more than 0.001 model
units. Their maximum measured motions range from 0.00988021 to 0.07602672 model
units. Each of the nine baseline/edit variants audits ten physical blending
controls, with target error at most 2.39793e-7, and its reported finite fairing
objective strictly decreases. There are twenty native cage checkpoints across
the ten constructed variants and two actual backends. These successes do not
clear the required shell and original-panel failures or establish Y target fidelity.

## Remaining work

Support curved section baselines while preserving the complete original physical
bands, then satisfy the unchanged joint quality gates on the original panel.
Resolve the frozen angle and shell representability failures through an explicit
geometry/coordinate representation design, without rounding authored targets or
loosening precision guards. Rerun the same frozen variant matrix and shell finishes
after those changes.

The read-only residual design review recommends an optional immutable background
reference and explicit recipe-local section-band spans for curved sources. This
would measure signed relief against the actual background while retaining the
original collar and floor proportions. Simply removing the mixed-sign rejection
would not provide those semantics. Supporting the exact shell target needs
higher-precision geometry or persistent local coordinates; temporary recentering
followed by conversion back to world-f32 cannot meet the existing target bound.
These are proposed follow-ups, not implemented capabilities.

## Evidence index

- [Full workspace gate](workspace-gate/summary.json) and [root review](review/review.json).
- [Final baseline/edit backend comparison](runs/matrix-comparison/summary.json).
- [−10° source comparison](runs/angle-minus/summary.json) and [+10° atomic rejections](runs/angle-plus-comparison/summary.json).
- [Original panel rejection](original-panel/report.json) and [prior strict quality metrics](prior-strict-quality/report.json).
- [Standalone row example](rows-example/reference.jsonl) and [falloff edit](rows-falloff/report.json).
- [Final API discovery](api-discovery/summary.json), [GLB validation](glb-validation/final-manifest.json), and [portable gzip replay](portable-replay/summary.json).
- [Portable fixtures and replay instructions](README.md) and [payload hashes](manifest.json).

The portable gzip replay successfully loads the retained +10° source and target
catalog, then reproduces the same atomic placement rejection. Its expected exit
status is failure; this verifies evidence transport, not geometry acceptance.
