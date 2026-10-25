# Surface-following profiles for curved armor

`surface_profile_network` adds curved-source runs, bounded T/Y junctions, closed
convex profile circuits and controllable terminations. Rust operations, semantic
selections, Scalar programs and JSONL expose the same contract. Persisted programs
and history require `surface_profile_networks_v1`. Optimization remains paused;
GPU recipes still use CPU topology planning and publication validation.

## Construction and limits

The [feature guide](../../docs/surface-profiles.md) and discovery metadata describe
the supported inputs. Trees select a quad disk; a closed circuit selects a quad
annulus. The explicit direction must produce a single-valued, nonoverlapping chart
whose source triangle normals satisfy the authored angle bound. Widths and collars
measure the base projected footprint. Signed depth follows interpolated normals
of the selected represented source triangles; it is not an analytic offset.

The original source diagonal controls base positions, normals and UV0/UV1/color
interpolation. Both source rims, unselected geometry and retained boundary fields
stay fixed. A numerical triangle overlay bounds zero-depth remeshed shoulder
height deviation along the projection direction, with a 1e-7 relative coverage
tolerance. This is a represented-surface contract, not analytic surface continuity.

Selected faces are bounded to 256, graph edges to 32, source faces to 4,096 and
merged output faces to 8,192. Source and output vertex/triangle bounds, fold and
contact checks remain unchanged. Partial-patch boundary mouths adjacent to
unselected geometry conservatively reject. Narrow or distant features and some
end-control combinations can fail precision even within scalar parameter bounds.

## Curved shoulder workflow

The [workflow evidence](workflow/README.md) starts with 64 explicit ZeroTwo quads
on a 16-by-16 footprint. It sets source heights to `curvature*x*x` before adding
details. Most faces form planar cylindrical strips; the oblique center requires
explicit warped quads. A closed recessed border replaces a 48-face annulus, then
a raised Y replaces the 16-face interior. The baseline Y has a widened, shallower
station on one arm and finite tapered ends.

| Stage | Vertices | Edges | Logical quads |
| --- | ---: | ---: | ---: |
| Curved source | 81 | 144 | 64 |
| Closed border | 681 | 1,344 | 664 |
| Detailed cage | 926 | 1,834 | 909 |
| Directional shell | 1,852 | 3,700 | 1,850 |
| One finite subdivision pass | 7,402 | 14,800 | 7,400 |

Independent checks cover oriented incidence, connectedness, Euler characteristic,
source curvature, the original perimeter, the border's retained central island,
normal-depth and section-width witnesses, shell volume and subdivision counts.
The shell volume is **16.0000000063**, against the independent expected **16**.
Across 2,496 finite shoulder samples, maximum source deviation is **0.009765625**
against the authored 0.25 bound; the planner separately audits the represented
triangle overlay. These samples are not a continuous analytic-surface certificate.

The complete explicit CPU-reference and actual Apple M5 Pro Metal runs pass.
All seven complete mesh pairs match exactly, and all seven GLB pairs are
byte-identical. CPU spatial queries find zero intersections in both reopened,
regenerated variants for both executors. All fourteen workflow GLBs pass
[Khronos validation](checks/workflow-gltf-validation.json) with zero errors and
warnings. Root [visually reviewed](review/README.md) the actual Metal cage and
finished mesh in shaded and wireframe views.

## Editable persistence and recovery

The complete recipe and authoring cage remain the editable source. Reopening both
baseline and changed native cages restores the independently expected parameter
objects, then `replace_program` derives their full shell/subdivision finishes.
The derived baseline matches an independently rebuilt full recipe canonically and
its GLB byte-for-byte. The changed case doubles curvature from 1/128 to 1/64,
changes rib depth 0.125 to 0.109375, half-width 0.5625 to 0.59375 and pole 0.25 to
0.375. Independent perimeter, depth and width witnesses verify real shape edits.

Private preview/discard, replay, undo/redo and ID-independent regeneration pass.
An excessive-curvature edit specifically reaches the source normal-angle guard;
its saved native payload remains identical except for the monotonic allocator
watermark. Baseline and changed authoring checkpoints occupy about 10.6 MB and
22.4 MB, within the unchanged 64 MiB native bound. Full high-detail history
persistence is not claimed; finished meshes are derived assets.

## Termination quality

The [reference quality measurement](end-quality/README.md) compares pole 0.25 and
0.5 after one actual finite Catmull–Clark pass on the same already curved source.
Both variants use the same fixed source-normal Hermite target, physical sample
grids and authored upper-arm frame. Both physical coordinates are inverted under
normal displacement; no fitted alignment is used.

Cap-floor mean absolute height error changes **0.00719496 → 0.00788818** and worst
height error **0.02493647 → 0.02570828**, both regressions. Mean normal error changes
**3.81199° → 3.82168°**, while worst normal error improves **14.31189° → 12.87285°**.
Isolated straight shoulders remain unchanged. The report retains RMS errors,
normal variation and regressions across all five sampled regions. These controls
do not imply generic smoothing, analytic tangent continuity or continuous extrema.

## Review and regression checks

Review corrected original-diagonal field sampling, full-source attachment checks,
chart conditioning and post-lift quad diagonal choice. Both admissible diagonals
are tested; selection favors the better minimum ideal/represented triangle
altitude. The existing global feature-relative f32 precision guard remains intact.
Early narrow or poorly placed fixtures rejected that guard; broader collars and
bounded controls were used rather than weakening tolerances.

The final API cleanup boxes only the new operation's parameter payload. An
[independent discovery audit](checks/discovery-box-audit/summary.json) verifies
that the complete operation contract and focused schemas are identical before
and after this internal representation change, with self-contained references.
The operation's new CPU tests cover runs, T/Y branches, circuits, rotated charts,
original-diagonal fields, termination controls and negative cases. Focused actual
Metal tests cover both signed depths and exact reference agreement.

The [final workspace gate](checks/final-gate/README.md) passes formatting, strict
workspace/all-targets Clippy, the release build, **1,724 Rust tests** and reference
plus actual Metal protocol smoke with exact mesh agreement. One existing manual
GPU diagnostic remains ignored; no tests failed. The gate's initial Python run
passed 59 tests; the [separate final run](checks/final-python-tests.log) passes all
**60 Python tests** after the last workflow-oracle test. Pinned Rust 1.98.1 and
Cargo.lock were used with `CARGO_PROFILE_RELEASE_LTO=off`.

The frozen CLI SHA-256 is
`a36c0256b0d526cdae1f5a179b9721f61673cf566e8fca207082ed136328c2f3`.
The [source hashes](checks/source-sha256.json) and retained manifests identify the
actual inputs. Sol 6.1 agents implemented geometry, API and workflow portions;
root reviewed the code, corrected verification gaps, inspected the actual Metal
output and ran the final gates. No optimization, general GPU scaling advantage,
Blender equivalence or finished game-asset quality is claimed.
