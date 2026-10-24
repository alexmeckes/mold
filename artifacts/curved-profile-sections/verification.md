# Curved profile sections — verification

Recorded October 24, 2026, from baseline `c9e60ae`. Three Sol 6.1 agents implemented
the profile geometry, end topology and API/native integration. The root reviewed
the changes and ran the receiver workflow, independent geometry checks, fixed-view
inspection and regression gate. Optimization remains paused.

## Contract and review

`quad_profile_network_curved` adds physical sampled wall sections, authored cubic
Hermite depth fades and zero through four annular cap-floor rows. It is exposed
through Rust, named selections, Scalar programs and JSONL discovery, with native
capability `curved_profile_sections_v1`. All geometric controls retain f64 through
program compilation and native persistence. Old network/refined operations retain
their replay behavior.

The initial scope is one interior straight graph edge on a bounded convex planar
quad disk, with finite taper caps and mandatory floor/shoulder collars. Branches,
turns, stations, legacy support fractions, boundary mouths and other cap kinds
reject. Wall sections are polylines, and end rows are cap-floor annuli rather than
longitudinal stations. Intermediate annuli are regular; each inner core still has
one valence-six vertex and four valence-three interface vertices, plus two
controlled valence-three poles. This is not general automatic quad retopology.

Every generated point samples the product of its transverse wall depth and one
common longitudinal fade measured over the authored taper length. Wider contour
tips retain their XY placement and lie flat beyond that interval. This differs
intentionally from legacy wall-cap depth interpolation. Review checks independent
nonzero-slope expectations for ribs and channels, physical row/pole placement,
affine UV transfer and exact outside fields, translated/rotated placement, and
explicit oblique-input rejection under the existing f32 bound. The actual GPU
test compares both depth signs with zero, one and two rows against the reference.

See the [feature guide](../../docs/curved-profile-sections.md),
[editable example](../../docs/examples/curved-profile-receiver.jsonl) and
[acceptance driver](../../scripts/verify_curved_profiles.py).

## Receiver construction and limits

The example retains the original source grid, connected shallow channel with its
true boundary outlet, rib outer/floor half-widths 0.3125/0.25, depth 0.25, taper
length 0.25, base shell thickness 0.0625, centering, rigid orientation and authored
40-degree bend over length 16. New rib controls are wall offset/depth
0.03125/0.1875, floor/shoulder collars 0.09375/0.0625, zero end slopes, one annular
row at fraction 0.5 and initial pole fraction 0.375.

The construction order changes: the legacy channeled sheet becomes a centered
shell first, then the curved rib replaces sixteen planar outer faces at z=0.03125.
It is a **solid raised rib on the formed body**, not a uniform-thickness formed
rib. Explicit diagonals are cleared only on that validated planar patch. The
completed body is centered, oriented, bent and subdivided in the original order.

Tested attempts to shell the curved rib afterward rejected existing triangle
reversal or feature-relative f32 bounds. A narrow end row at fraction 0.25 also
failed subdivision's source-edge-relative f32 bound. Row 0.5 permits the original
bend-then-subdivide sequence; no precision, fold or topology bound was relaxed.
[Development rejection notes](development/README.md) distinguish the final fade
policy from an abandoned prototype. These probes do not prove all other layouts
must fail.

The body has **792 base-shell quads → 928 quads with rib → 3,712 subdivision
quads**. Its final mesh has 3,714 vertices, 7,424 edges, one closed component and
Euler characteristic two. The separate open diagnostic surface has 498 cage
quads and 1,992 subdivided quads. These diagnostic surfaces support shape
comparison without conflating the previous formed rib and the new solid rib.

Independent workflow checks cover physical channel witnesses and the outlet,
exact preservation of 97 outside diagnostic faces and their fields, cap depth,
wall knots, four controlled valence-three poles, twenty annular faces and twelve
core faces. The solid rib matches the diagnostic profile translated onto the
outer plane and retains all 776 nonreplaced base-shell faces and positions exactly.
Normal shell offsets, the bend mapping and closed subdivision topology are
checked independently of CPU/GPU agreement.

## Measured surface tradeoffs

Both one-pass diagnostic subdivision surfaces are sampled on the same 25×25
physical XY lattice in each cap floor. The baseline is the previous refined and
faired linear profile; both variants are evaluated against the **same new curved
Hermite target**, an intentional shape change. Four-point physical stencils
measure normals for both represented surfaces and the target. The measurements
describe finite triangulated samples, not analytic continuity or continuous
extrema. See [raw comparison](gpu/surface-comparison.json) and
[metric implementation](../../scripts/curved_profile_metrics.py).

The two caps give essentially identical results:

| Measurement | Previous profile | Curved profile |
| --- | ---: | ---: |
| RMS height error | 0.020464 | 0.014263 |
| Maximum height error | 0.037420 | 0.035394 |
| RMS normal error | 10.9837° | 8.0254° |
| Maximum normal error | 24.1814° | 26.6646° |
| RMS finite normal variation, radians/unit | 5.9244 | 6.6828 |
| Maximum finite normal variation, radians/unit | 33.7145 | 35.0850 |

RMS height error falls about 30.3% and RMS normal error about 26.9%. Peak normal
error and raw normal variation worsen. The result supports better average fit to
the newly authored shape, **not uniformly smoother transitions**. Fixed-view
inspection shows softer cap shading in places, but visible pinching/lumpiness
remains near the end corners. This does not automatically produce a production
quality transition.

| Previous diagnostic surface | New diagnostic surface |
| --- | --- |
| ![Previous cap detail](baseline-detail.png) | ![Curved cap detail](curved-detail.png) |

![Completed solid-rib receiver](receiver-isometric.png)

## Checks and reproducibility

The receiver workflow passes on explicit reference execution and **Apple M5 Pro /
Metal**. **Twelve mesh pairs match exactly**, including both actual pole
regenerations; **ten GLB pairs are byte-identical**. All twenty GLBs pass glTF
Validator 2.0.0-dev.3.10 with zero errors and warnings. See the
[workflow summary](summary.json) and [export validation](glb-validation-summary.json).

Private preview/discard, commit/replay, pole regeneration, atomic parameter and
invalid-row rejection, undo/redo and native reload with continued regeneration
pass at both the open cage and final closed resolution. Both native checkpoints
retain baseline history; subsequent editing after reload is compared to canonical
regenerated content. Discovery, named-selection edits and native capability guards
cover current state, history and abandoned request receipts in Rust tests.

The root's full `python3 scripts/check.py gpu` gate passes **1,662 Rust tests**,
zero failures and **one existing ignored manual diagnostic**, plus **38 Python
tests**, formatting, strict workspace/all-target Clippy, release build and
reference/actual Metal protocol smoke with exact mesh comparison. The run uses
pinned Rust 1.98.1 and `CARGO_PROFILE_RELEASE_LTO=off`; see the
[check summary](checks/summary.json) and [full test log](checks/tests.log.gz).

Topology planning and validation remain on the CPU; the actual Metal executor
constructs modeling recipes. There is no new performance, scaling or cross-backend
portability claim. The acceptance run checks binary and example hashes before and
after execution. A later source-comment correction changes no executable behavior.

Retained mesh/native JSON and the two recovery-stage protocol logs per executor
are gzip-compressed without changing their bytes. Other stage protocols remain
disposable local outputs. All GLBs, selected GPU viewers and screenshots are
directly usable; the manifest hashes retained files. Reproduce with the pinned
Rust toolchain and fresh ignored directories:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/verify_curved_profiles.py --out artifacts/local/my-curved-profiles
python3 scripts/check.py gpu --out artifacts/local/my-curved-profile-gate
```
