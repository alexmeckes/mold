# Authored paths on curved game panels

`surface_profile_paths` adds four connected modeling capabilities: authored paths
independent of source edges, sampled circular turns with station width/depth
controls, concave closed borders, and a branch joined through shared topology.
Rust operations, face selections, Scalar programs and JSONL expose the same
contract. Native recipes require `surface_profile_paths_v1`. Optimization remains
paused; GPU recipe construction still uses CPU topology planning and publication
validation.

## Construction and limits

The [feature guide](../../docs/authored-surface-paths.md) describes the supported
layouts: one open path, one closed path, or one closed path followed by one branch
sharing exactly one endpoint with a cycle node. Node indices belong to the authored
recipe. They are independent of generated mesh IDs. Positive-radius degree-two
corners use tangent-circle samples; radius-zero nodes use bounded miters, branch
attachments stay unrounded, and leaf ends use square caps.

Projection defines a directional chart. Widths are half widths; widths, collars
and radii measure that chart. Signed depth follows interpolated area-weighted
normals of the original represented source triangles. These are finite sampled
surfaces, without geodesic or analytic fillet guarantees. Station wall knots scale
by the local width gap and depth; collars retain their physical distances.

The selected source is a bounded quad disk with alternating represented perimeter
midpoints. Its original perimeter and unselected exterior remain exact. The whole
selected interior is replaced, including the region inside a closed border.
Original source diagonals govern position and UV0/UV1/color sampling. Marked retired
interior edges and unsupported field discontinuities reject.

Inputs allow 2–32 nodes, one or two paths, 2–8 segments per rounded turn and up to
256 selected source quads. Source and output topology budgets, contact/fold checks
and the global feature-relative f32 precision guard remain intact. Adjacent
fillets, section footprints and branch angles must fit. Narrow or distant details
can reject even when every scalar lies within its declared range.

## Editable panel workflow

The [paired workflow](workflow/README.md) starts with a 16-by-24 unit-cell grid,
curves it, replaces its lower disk with the authored border, and replaces the upper
patch with the groove. The combined authoring cage stays below the shell's
independent 1,024-face source bound.

| Stage | Vertices | Edges | Logical quads |
| --- | ---: | ---: | ---: |
| Curved source | 425 | 808 | 384 |
| Concave border and branch | 725 | 1,408 | 684 |
| Combined authoring cage | 719 | 1,396 | 678 |
| Directional shell | 1,438 | 2,872 | 1,436 |
| One finite subdivision pass | 5,746 | 11,488 | 5,744 |

Independent checks verify oriented manifold incidence, connectedness, Euler
characteristic, source curvature, off-edge authored positions, tangent-circle
samples, default and station section dimensions, the complete expanded centerline
graph, source-normal displacement and original exterior fields. The border has
17 expanded stations and 34 split centerline edges; its shared junction has three
arms, one cycle and one leaf. The border preserves 128 upper exterior faces; the
upper groove preserves all 556 constructed border faces. The original 80 perimeter
vertices remain exact.

The directional shell uses physical thickness **0.0625**. Measured signed volume
is **23.9999999924**, against the independent expected **24**. The initial 0.03125
shell built but its subdivision exceeded the existing source-edge-relative f32
bound. Both saved cages passed focused downstream checks after increasing the
physical thickness, before the frozen final acceptance runs. No guard changed.
Across 2,952 finite zero-depth shoulder samples, the largest directional source
deviation is **0.0625**, below the authored **0.25** bound; the planner separately
checks represented-triangle overlays.

Complete explicit CPU-reference and actual Apple M5 Pro Metal runs pass.
[All eight complete mesh pairs and eight GLB pairs](workflow/comparison.json) agree
exactly, including both reopened variants and the open-cage quality subdivision.
Root independently [checked the retained hashes and paired bytes](checks/workflow-retention-review.json).
All sixteen workflow GLBs pass [Khronos validation](checks/workflow-gltf-validation.json)
with zero errors and warnings. Root [visually reviewed](review/README.md) the actual
Metal cage and finish in shaded and wireframe views.

The main border uses four rounded convex corners, one rounded concave corner and
one shared straight junction with a reinforcing branch. An adjacent upper patch
adds a separate variable-section recessed groove. This groove is straight; rounded
negative-depth turns are separately covered by model tests. An early upper rounded
groove fixture exceeded the unchanged precision bound and is not passed evidence.
The source is curved before detailing, with height `curvature*x*x`.

## Persistence and recovery

The complete recipe and authoring cage remain editable. The changed case adjusts
curvature from 1/128 to 9/1024, concave-corner radius from 3 to 3.125, Y from 3.5 to
3.375, half width from 0.9375 to 1, floor half width from 0.5625 to 0.625 and depth
from 0.4375 to 0.375. Independent station, circle, expanded-graph and source-normal
witnesses check the resulting geometry.

Private preview/discard, replay, undo/redo and regeneration all pass on both
executors. Replacing the concave radius with 100 reaches the overlapping-radii
guard at the named border step. The complete saved native payload remains exact
apart from its monotonic allocator watermark.

Baseline and changed authoring checkpoints occupy approximately **16.3 MB** and
**33.8 MB**, within the unchanged **64 MiB** native bound; exact per-executor sizes
are in the workflow manifest. Each cage is reopened, its full saved parameter map
is independently checked, and the complete recipe derives the shell/subdivision
finish. Both derived variants have zero detected intersections through the CPU
represented-triangle spatial query. The derived baseline matches a separately
rebuilt full recipe canonically and its GLB byte-for-byte. Finished high-detail
history persistence is not claimed; finished geometry remains a derived asset.

## Finite subdivision quality

Five fixed 17-by-17 grids compare one actual finite subdivision of the open cage
with the original represented cage. CPU and Metal metrics agree exactly. Distances
use authored model units; angular values are degrees. The [complete reports](workflow/gpu-run/gpu/report.json)
retain mean, RMS, worst and finite normal-variation measurements.

| Region | RMS height deviation | Worst height deviation | RMS normal deviation | Worst normal deviation |
| --- | ---: | ---: | ---: | ---: |
| Border floor/walls | 0.013146 | 0.040455 | 5.3255° | 11.6952° |
| Convex turn | 0.017399 | 0.091733 | 4.0756° | 16.3062° |
| Concave turn | 0.012695 | 0.035119 | 4.4880° | 11.0099° |
| Shared junction | 0.036531 | 0.184719 | 9.2420° | 33.3176° |
| Groove floor/walls | 0.032931 | 0.074033 | 3.8509° | 10.3348° |

The shared branch has the largest measured shape loss: **0.184719** worst height
and **33.3176°** worst normal deviation. These values quantify finite
shape loss and do not establish an improvement in smoothing.

The closed interior can use a high-valence pole. Quads alone do not guarantee good
subdivision flow or uniform smoothing. Finite measurements compare one actual
subdivision of the open cage against the original represented cage at fixed XY
samples; they measure shape deviation, without an analytic target or a generic
improvement claim. Visual review and these finite grids do not certify continuous
extrema, tangent continuity or production asset quality.

## Review and regression checks

Root reviewed topology construction, original-source field interpolation, f64
placement targets, preservation of exterior geometry, atomic recovery and the
independent acceptance oracles. Review kept true f64 chart targets through final
world lifting and checks represented geometry against those targets. Both quad
diagonals are evaluated before choosing the better conditioned valid one. The
concave shoulder template uses a bounded auxiliary ring when its kernel and
radial-separation checks permit; unsupported configurations still reject.

The Sol 6.1 API agent ran the [final workspace gate](checks/final-gate/README.md):
formatting, strict workspace/all-targets Clippy, release build, **1,744 Rust tests**
and reference plus actual Metal protocol smoke all pass. Root independently parsed
the raw results: zero failures and one ignored manual copy-before-compute timestamp
diagnostic. The smoke meshes match exactly. The new tests cover both depth signs,
true oblique projection, original source diagonals and non-affine UV0/UV1/colors,
attached exterior preservation, node/section edits, malformed layouts, source
angle/deviation limits, f64 Scalar compilation, API discovery and native recovery.

The gate's initial Python stage passed 66 tests. After the workflow's volume
inspector correction, root ran the [final Python suite](checks/final-python/README.md):
all **67 tests** pass with unchanged script hashes. These are CPU Python tests;
mocked smoke labels inside runner tests are not actual GPU evidence. Pinned Rust
1.98.1 and Cargo.lock were used with `CARGO_PROFILE_RELEASE_LTO=off`.

The [independent discovery review](checks/discovery-review/README.md) validates the
focused schemas and direct example, and confirms that three legacy
operation descriptions are unchanged. The geometry acceptance runs use frozen CLI
`3d208b4a28fc23d23685f34bc0ab31e9a294ab6d1af2f417aab6bd89733b8b0b`.
Final discovery uses
`653b35830a7854406a5c7f86460ef59b874cc19d85d98db5eb3d0cad820c9a72`.
The [complete command-schema review](checks/command-schema/README.md) also verifies
that numeric direct fields and Scalar program fields remain distinct in `apply`.
Between these builds, final review clarified exactly three contract prose strings
and added model tests. Production Rust, WGSL, schema source, Cargo inputs and the
toolchain were unchanged; new schemas/examples are identical. The final workspace
gate covers the final bundle. Retained manifests distinguish these binaries.

Sol 6.1 agents implemented geometry, API and workflow portions; root reviewed code,
oracles and output evidence. No performance optimization, general GPU scaling
advantage or Blender equivalence is claimed.
