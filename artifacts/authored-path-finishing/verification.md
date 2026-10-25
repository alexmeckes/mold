# Authored path finishing on curved game panels

The new `surface_profile_paths_finished` operation adds guided interior rows and
pole placement, physical junction blends and support spacing, rounded/tapered
endings, and shared-topology boundary outlets. Direct Rust operations, named face
selections, Scalar programs and JSONL expose the controls. Native recipes require
`authored_path_finishing_v1`; an empty finishing wrapper preserves the legacy plan
and roles. Optimization remains paused.

## Contract and review

The [feature guide](../../docs/authored-path-finishing.md) describes the finite
construction and exact limits. These remain bounded directional-chart operations,
with source-normal depth and original represented-triangle attribute sampling.
Topology planning and publication validation run on the CPU; the configured
executor constructs recipe positions. There is no silent GPU fallback.

Interior rows require a strict visibility-kernel pole and positive sampled cells.
They retain a terminal fan and can retain a high-valence pole. Junction support rows
lie on the open branch; original border stations and incoming dimensions outside
the transition remain fixed. Endings retain a positive finite tip section and use
sampled ellipse caps. Rounded and tapered styles differ in their longitudinal
section fade. Boundary outlets reuse two exact original join vertices, retire only
the supported mouth interval, and remain part of the indexed sheet topology.

Root review and regression checks addressed these concrete issues:

- Outlet validation now examines the full source before isolating the selected
  chart. Retired marked edges, unselected face owners and exterior vertex-only
  attachments reject. Mouth roles stay inside the physical opening, and collar
  roles include reused joins.
- Ending construction preserves the original variable section beyond its finite
  extent and gives deterministic results for reversed ending order. Overlapping
  opposed extents reject. Every generated section must satisfy the original
  width, collar and signed-depth bounds; cubic correction overshoots reject.
- Curved cap samples participate in local positivity, footprint-overlap and
  shoulder-triangulation checks. Finite triangulation changes are gated to the
  finishing path; legacy requests retain their construction.
- The acceptance exporter writes the mesh, GLB and viewer from the same revision
  before transaction recovery changes the document. An independent GLB decoder
  checks positions and the oriented declared triangle multiset.

Root's additional model test checks rotated +Z/+X charts and both depth signs,
exact source joins and untouched perimeter, restricted outlet roles, and retention
of a distant marked seam/crease edge.

## Reproducible checks

The frozen final release CLI is SHA-256
`dc69f1cd424c909060bda385a60e48916e3462b8e6ff233fd5702038a0c2f903`.
The [build and discovery record](checks/build-and-discovery/snapshot-d/README.md)
retains the pinned Rust 1.98.1 locked build, source hashes and raw log. Release
verification explicitly sets `CARGO_PROFILE_RELEASE_LTO=off`; Cargo profiles and
modeling algorithms are unchanged. The gate's release binary has the same hash.
Snapshot c is preserved and marked superseded by the generated-section guard.

The legacy CLI operation description remains byte-identical at 17,649 bytes.
Root's independent [request-schema checks](checks/request-schema/summary.json)
validate the full apply schema and complete program example, accept all four
finishing families structurally, and reject unknown fields and Scalar objects in
direct numeric controls. Structural schema validity does not prove geometric
feasibility.

The [full workspace gate](checks/workspace-gate/summary.json) passed formatting,
strict workspace Clippy, a release build, **1,769 Rust tests with zero failures**,
and reference/actual-GPU smoke with exact complete-mesh equality. The one ignored
test is the pre-existing manual diagnostic. The [test counts](checks/workspace-gate/test-counts.json)
come from every completed test binary, including doc tests. All ten finishing model
regressions, root's rotated-chart/signed-depth review and the seven-case actual-GPU
finishing comparison passed on the final source.

The final [Python suite](checks/python-final.log) passed **76 tests**. The
[input review](checks/final-input-review.json) records the only change during the
workspace gate: the acceptance fixture's changed ending length was adjusted from
1.125 (rejected by the unchanged precision guard) to 1.40625 (accepted), followed
by a complete Python-suite refresh. Rust source and tests stayed unchanged.
The [gate input manifest](checks/final-gate2-inputs.json) records all 700 inputs.

## Combined curved-panel workflow

The [editable recipe](../../docs/examples/authored-path-finishing.jsonl) curves the
source first, replaces the lower disk with a concave border, guided interior,
rounded junction and shared outlet, then adds a recessed upper groove with two
controlled endings. The authoring cage derives a directional shell of thickness
0.0625 and one finite subdivision pass.

| Stage | Vertices | Edges | Logical quads |
| --- | ---: | ---: | ---: |
| Curved source | 425 | 808 | 384 |
| Border plus untouched upper patch | 895 | 1,744 | 850 |
| Combined authoring cage | 1,069 | 2,092 | 1,024 |
| Directional shell | 2,138 | 4,272 | 2,136 |
| Subdivided finish | 8,546 | 17,088 | 8,544 |

The interior exposes 16 coarse stations, 32 guided row vertices and a terminal
pole of valence 16. Junction checks cover 30 sampled circle points, two support
stations and 11 original incoming-section witnesses. The outlet reuses two exact
source joins, has 13 mouth vertices and 12 one-sided mouth edges, and preserves
77 remaining source-rim vertices exactly. Each ending has 25 ellipse-band
witnesses; the rounded/linear fades have five/three sampled stations respectively.

All eight scalar controls independently change coordinate sets, rather than only
allocated IDs. Every resulting cage retains oriented topology, corner UVs, material
and face colors, with zero detected represented-triangle intersections. Both
baseline and combined changed recipes compose through shell and subdivision.
Native recovery checks private prepare/discard, replay, undo/redo, full payload
preservation after invalid edits, exact restored parameters, and derivation of
both finishes from reopened authoring cages. The standard finish matches the
native-derived baseline mesh and GLB exactly.

## Fixed-region quality

These measurements compare one open-cage subdivision with frozen targets on
the same physical grids. The original five regions use the legacy represented
cage as their target, before and after finishing. The five additional regions
use independently defined incoming sections, zero-depth source surface, a local
rounded T, and the two authored ending profiles. These are distinct targets, not
interchangeable scores. The source row placement and lower floor-collar changes
are explicit recipe changes, so results describe the combined recipe rather than
isolating the causal effect of one control.

| Target and region | Worst height before → after | Worst normal before → after |
| --- | ---: | ---: |
| Legacy cage: border_floor_and_walls | 0.040455 → 0.036285 | 11.6952° → 12.7938° |
| Legacy cage: rounded_convex_turn | 0.091733 → 0.091733 | 16.3062° → 15.8751° |
| Legacy cage: rounded_concave_turn | 0.035119 → 0.033769 | 11.0099° → 11.0208° |
| Legacy cage: shared_branch_junction | 0.184719 → 0.293650 | 33.3176° → 45.2719° |
| Legacy cage: straight_groove_floor_and_walls | 0.074033 → 0.058484 | 10.3348° → 8.9023° |
| Authored target: independent_incoming_profile | 0.048433 → 0.048433 | 17.1739° → 17.1739° |
| Authored target: independent_zero_depth_interior | 0.008082 → 0.004591 | 1.1501° → 0.9484° |
| Authored target: shared_branch_junction | 0.117416 → 0.051076 | 24.1027° → 15.0680° |
| Authored target: independent_rounded_ending | 0.252091 → 0.126725 | 50.8725° → 23.6097° |
| Authored target: independent_tapered_ending | 0.220825 → 0.108671 | 46.5226° → 21.4229° |

The legacy-target junction worsens in mean, RMS and worst height and normal
deviation. The independently authored rounded-junction target improves in those
six measures, while its worst finite normal-variation measure worsens. The
guided interior remains a high-valence construction; its worst finite normal
variation also worsens despite smaller height and normal deviations. Ending
target errors improve for this fixture, but the finite construction does not
guarantee tangent continuity or general smoothing quality. All mean/RMS/worst
and finite-variation measurements remain in the [before](workflow/reference/quality_before/report.json)
and [after](workflow/reference/quality_after/report.json) reports.
The [changed variant](workflow/reference/quality_changed/report.json) retains those
same targets: its legacy-target junction worst normal error is 49.7965°, and its
independent interior worst normal error is 1.4041° (legacy 1.1501°, baseline
finished 0.9484°). Editable parameters are not an automatic quality ratchet.

## Paired execution, export and visual evidence

The frozen [paired run](workflow/summary.json) passed on explicit CPU reference
and actual Apple M5 Pro / Metal. [All 20 complete mesh pairs and 20 GLB byte pairs](workflow/comparison.json)
agree exactly: five main stages, the changed cage, two native-derived finishes,
eight individual scalar controls, the legacy cage and three quality surfaces.
Input hashes remained unchanged throughout the run. The [early focused probe](workflow/focused-probe/summary.json)
separately verified both complete recipes through closed subdivision.

All **40 GLBs** passed independent Khronos validation with **zero errors and zero
warnings**, split into [20 reference exports](checks/reference-gltf-validation.json)
and [20 Metal exports](checks/gpu-gltf-validation.json). The acceptance driver also
decodes each GLB independently and checks its positions and oriented triangles
against the corresponding same-revision mesh.

Authoring checkpoints stay below the unchanged 67,108,864-byte limit:

| Executor | Baseline bytes | Changed bytes |
| --- | ---: | ---: |
| CPU reference | 24,920,097 | 52,139,884 |
| Apple M5 Pro / Metal | 24,924,017 | 52,147,724 |

Their private previews, replay, invalid base/control edits, full rollback payloads
(except monotonically reserved allocator IDs), undo/redo, native reopening and
parameter-based finish derivation passed. All workflow intersection reports use
the CPU represented-triangle spatial query, separately from GPU recipe execution.

Root [visually reviewed](review/README.md) actual Metal cage and smooth outputs in
shaded and wireframe views, retaining screenshots and source-viewer hashes. The
[finished viewer](workflow/gpu/smooth/viewer.html) exposes the 8,544-quad result.
The central fan and junction waviness remain visible and documented.

Root's independent [retention review](checks/workflow-retention-review.json)
verified all **318 retained output files** against their original byte counts and
SHA-256 values, decompressed every compressed record, compared all 20 complete
mesh payloads and GLB byte streams, and confirmed every CPU/Metal quality metric
and frozen target/region definition exactly. [The retention manifest](workflow/files.json)
records lossless compression; no binary, failed probe or superseded workflow is
included. Existing evidence and benchmarks are unchanged.

## Limits

The combined example reaches the shell operation's unchanged 1,024-source-face
ceiling, leaving no face-budget margin. Authoring parameters can be individually
valid yet reject in combination because of footprint, section, precision or
resource constraints. The authoring cage and complete recipe are persisted;
finished shells and subdivision are derived assets. The native 64 MiB limit and
feature-relative f32 guards remain unchanged.

Quality evidence uses fixed physical regions without alignment, region shrinkage
or dropped uncovered samples. Additional independent dimensional targets supplement
the original legacy-cage target; neither proves continuous extrema, analytic fillet
continuity, geodesic accuracy or subdivision limit-surface quality. This milestone
makes no performance, general smoothing-quality or new Blender-parity claim.
