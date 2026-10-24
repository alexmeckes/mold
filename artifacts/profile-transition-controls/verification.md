# Profile transition controls — verification

Recorded October 24, 2026, from baseline `92ffbda`. Three Sol 6.1 agents implemented
geometry, crease-aware fairing and API/native integration. The root reviewed the
changes and ran the connected receiver acceptance, independent physical checks,
fixed-view comparison and workspace gate. Optimization remains paused.

## Scope

`quad_profile_network_refined` adds independently authored physical floor/shoulder
collars and optional explicit taper-cap pole placement. It retains the original
profile rails and outside source geometry. The new collar moves the irregular
shoulder fill away from the feature; it does not replace that fill with a general
regular quad parameterization. Explicit taper poles require the supported unsplit
convex cap template and reject incompatible inputs.

`subdivision_crease_fair` uses one-pass semi-sharp Catmull–Clark masks, excludes
crease residual centers, freezes positive-crease endpoints and protects the extra
fractional/dart support vertices. It requires represented objective improvement,
convergence and the existing motion, precision, winding and contact audits. This
is finite patch fairing, not general limit-surface or joint position/frame/view
constraint locking. Old profile and fairing operations retain their replay behavior.

Both are exposed through typed operations, named selections, Scalar programs and
JSONL discovery. Crease fairing also has a revision-guarded prospective inspection.
`profile_transition_controls_v1` guards current content, undo/redo history and
abandoned receipts. Profile scalar controls retain f64; fairing solver controls
retain their existing f32 representation.

See the [guide](../../docs/profile-transition-controls.md),
[editable example](../../docs/examples/transition-receiver.jsonl) and
[acceptance driver](../../scripts/verify_profile_transitions.py).

## Unchanged receiver dimensions

The receiver retains the previous source grid/cropping, channel stations, profile
widths/depths, taper length, true outlet, center offset, shell thickness, rigid
orientation and bend. In particular the rib outer/floor half-widths remain
0.3125/0.25, height 0.25 and taper length 0.25. The shell remains centered at total
thickness 0.0625. The authored 40-degree bend over length 16 still covers 21.875
degrees across the source span 8.75.

Only the rib uses the refined network: floor collar 0.09375, shoulder collar
0.0625 and initial pole fraction 0.375. Each six-face taper disk is faired separately
with strength 1, 256 iterations, tolerance 1e-5 and a physical motion radius 0.0625.
The broad shallow channel retains the original network constructor.

Initial narrow-collar inputs failed the existing shell feature-relative f32
placement bound. Refining the shallow channel also produced unsupported shell
inputs. The accepted wider rib collars pass without changing the original feature
dimensions or relaxing any precision audit. [Rejected layouts](rejected-layouts.json)
retain two exact CLI diagnostics. Local cage validity does not guarantee every
downstream shell/deformation composition.

Independent checks cover the original cross-sections, junction/turn locations,
rib projected floor area 0.75, original taper tips, actual boundary outlet, retained
outside faces/edges and UV1/colors/materials. Additional physical collar witnesses
and the four actual valence-three pole coordinates are recorded in
[independent collar checks](independent-collar-checks.json).

Fairing is measured with a frozen source normalization, and all crease endpoints
and vertices outside the two free cap interiors are exact. The receiver cap disks
have smooth interior fans inside a creased asset. Separate model tests compare
binary, fractional and dart masks to actual subdivision, including exact evaluated
rail vertex/edge samples. A separate cap-control test verifies actual subdivided
surface motion, rather than only cage-coordinate movement.

## Surface comparison

The two pre-shell one-pass subdivision surfaces are sampled at the same 25×25
physical XY lattice in each rib-cap floor, with the original affine ramp as the
height target. Both surfaces must cover every sample; multiple distinct heights
reject. Finite normals use identical physical four-point height stencils, not
cage valence or differently normalized graph objectives.

See [raw surface comparison](gpu/surface-comparison.json) and
[metric implementation](../../scripts/profile_transition_metrics.py). Normal
variation is reported separately from shape error. These are finite triangulated
surface samples, not continuous extrema or analytic limit-surface guarantees.

Both cap regions show approximately **34.48% lower RMS ramp-height error**
(0.0076799 → 0.0050321), **25.67% lower maximum height error**
(0.0317029 → 0.0235632), and **38.31% lower RMS transverse residual range**
(0.0124269 → 0.0076658). This is better retention of the authored affine cap shape.

The tradeoff is **20.58% higher RMS finite normal variation**
(4.9133 → 5.9244 radians per model unit). Its maximum is nearly unchanged
(33.7921 → 33.7145, about 0.23% lower). The evidence therefore supports improved
sampled shape retention, not uniformly smoother transitions or elimination of
all pinching. The cap fairing objective itself falls from 0.00032552083333333754
to approximately 1.82e-32 on each disk, with maximum cage motion 0.0338291;
that topology-dependent objective is not used as the cross-topology quality claim.

The baseline/final shaded captures use the same viewer size, camera actions and
wireframe setting. Visual review is supplementary to the geometry checks.

The fixed-view comparison shows a modest improvement in the rib's lower edge
and end transition shading; visible end pinching remains. The shallow channel and
outer housing silhouette remain visually unchanged. These controls do not yet
produce a uniformly smooth production-quality rib transition automatically.

| Baseline | Refined |
| --- | --- |
| ![Baseline receiver](baseline-front.png) | ![Refined receiver](receiver-front.png) |
| ![Baseline oblique](baseline-oblique.png) | ![Refined oblique](receiver-oblique.png) |

## Checks and execution

The root's complete `python3 scripts/check.py gpu` gate passed **1647 Rust
tests**, zero failures and **1 existing ignored diagnostic**, plus **36 Python
tests**, formatting, strict workspace Clippy, release build and reference/actual
Metal protocol smoke. The gate uses pinned Rust 1.98.1 with
`CARGO_PROFILE_RELEASE_LTO=off`. See [check summary](checks/summary.json) and
[complete Rust test log](checks/tests.log.gz).

The connected workflow passes on explicit reference execution and **Apple M5 Pro /
Metal**: **12 mesh pairs match exactly**, including both parameter regenerations;
**10 GLB pairs are byte-identical**. All **20 GLBs** pass glTF Validator
2.0.0-dev.3.10 with zero errors/warnings. The receiver has **462 flat quads → 992
shell quads → 3,968 final subdivision quads**, ending in one closed component with
3,970 vertices. See [workflow summary](summary.json) and
[GLB validation](gltf-validation.json).

All modeling topology and fairing solves are planned on the CPU. The actual Metal
executor constructs recipes, followed by CPU publication validation. No speedup,
performance or cross-backend-portability claim is made.

The driver verifies private preview/discard, commit/replay, bounded width
regeneration, atomic rejection, undo/redo and continued editing after native
reload. Flat-cage native files retain full tested undo/redo history. Final native
files retain the baseline checkpoint to stay inside the existing native-size limit;
reopening then regeneration is checked against canonical content.

Retained JSON snapshots/protocol/native files are gzip-compressed without changing
their contents; viewers and GLBs are directly usable. The manifest hashes retained
files. Reproduce with the pinned toolchain and a fresh ignored output directory:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/verify_profile_transitions.py --out artifacts/local/my-transition-check
python3 scripts/check.py gpu --out artifacts/local/my-transition-gate
```
