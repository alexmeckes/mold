# Surface topology transitions

The bounded `generated_pole_patch`, `controlled_shoulder_transition` and
`tangent_junction_patch` operations expose construction choices as recipe controls.
Discover each operation
with `describe_operation`; direct operations, selection wrappers and program edits
have separate target shapes. Optimization remains paused. CPU planning and
publication validation accompany configured recipe execution; GPU execution
requires an actual adapter.

`generated_pole_patch` replaces a count-checked quad disk with a generated
rectangular grid containing an interior edge rotation. `boundary_anchor` selects
the start of the fixed boundary, `short_side` selects the grid width, and
`pole_cell` selects the rotated interior two-cell region. The other grid dimension
is half the boundary count minus `short_side`. The generated topology contains
two interior valence-three and two interior valence-five vertices; other interior
vertices have valence four. Fixed-boundary averaging determines the free positions,
with an optional immutable reference surface. `iterations` and `tolerance` bound
the solve. `max_distance` is a conservative bidirectional represented-surface
bound, inherited from patch replacement. Boundary geometry, exterior geometry and
supported fields remain exact. Consume `patch`, `vertices.interior`,
`vertices.poles_3` and `vertices.poles_5` after regeneration.

`controlled_shoulder_transition` joins two exposed open boundary loops. Direct
requests provide `first` and `second` edge arrays; selection wrappers use a
separately named second selection and programs use a separately count-checked
second target. Each rail has four through 64 edges. Counts must have the same
parity and differ by at most a factor of two. Anchors align their traversals.
`spacing` contains one through eight strictly increasing physical interpolation
fractions between zero and one. Unequal counts place the topology transition in
the interval identified by `transition_row`, strictly between generated rows.
`transition_starts` selects distinct nonoverlapping two-edge sectors in anchored
coarse order. Equal counts require row zero and no transition sectors. Existing
rails remain exact; inserted rows interpolate the explicit endpoint
correspondences. An optional immutable `reference` projects free row vertices
onto a represented source. Optional `replace_faces` identifies the existing
annulus to replace atomically, preserving its boundary even when one rail is the
actual sheet perimeter; ordinary face deletion cannot expose that unowned rail.
New three/five poles occur on interior rows. Optional `pole_bias` in `(0,0.5]`
moves each fine transition pole toward the next neighboring row by a fraction of
the available gap; omitted/null preserves the authored row fraction. This local
control can resolve collinear straight-rail sectors. Face role `shoulders`
and numbered `vertices.row_N` roles expose the generated result.

`tangent_junction_patch` replaces a bounded quad disk using the generated pole
layout in `base`. Three through four `incoming` controls address recipe-local
`boundary_station` indices, each with a `direction` and `cross_section` vector.
`blend_extent` places each adjacent interior continuation along its authored
direction; remaining free vertices use the bounded solve. Unsupported corners,
shared continuations and inconsistent tangent frames reject. The immutable
reference is optional. `max_boundary_angle_radians` in `(0,pi/2]` bounds actual adjacent
represented-triangle normals across every patch-boundary edge. Optional
`allow_sheet_boundary:true` supports original free sheet edges: their new owner
triangle is compared against the original selected source-owner triangle normal.
Every edge remains checked. `edges.sheet_boundary` and `edges.matched_boundary`
distinguish these cases; the free-edge check retains original slope rather than
asserting continuity to an exterior surface. This finite audit
is a geometric acceptance bound, not an analytic continuity guarantee. Named
`vertices.guide_N` and `vertices.tangent_guides` roles expose solved continuations.

The bounds below apply before publication; unsupported geometry rejects rather
than being repaired. The conservative resource checks count proposed additions
before retiring replacement interiors.

| Contract | Generated pole and tangent disks | Controlled shoulder |
| --- | --- | --- |
| Selected topology | 1–64 source quads; one even 16–64-vertex disk boundary; at most 64 generated quads and 64 interior points | Two disjoint 4–64-edge loops, same parity, ratio at most 2:1; optional replacement is a quad annulus of at most 256 faces |
| Layout | Width at least 4, height at least 3, width × height at most 64; rotated cell strictly interior | 1–8 increasing row fractions in `(0,1)`; unequal rails need at least two interior rows and an interior transition interval |
| Solve and represented distance | 1–4,096 iterations; relative residual tolerance `(0,1]`; finite `max_distance` in `(0,1e6]`, certified bidirectionally over complete represented triangle surfaces | Explicit physical rail interpolation; optional nearest-reference projection; no automatic correspondence search |
| Source resources | At most 4,096 faces, 16,384 vertices, 16,384 represented triangles and 32,768 edges | Same source bounds |
| Conservative addition checks | Source faces + proposed quads ≤ 4,096; source vertices + proposed interior points ≤ 16,384 | Source faces + larger rail count × (rows + 1) ≤ 16,384; source vertices + larger rail count × rows ≤ 65,536 |
| Precision | Finite authored f64 values; original operands and targets audited against local represented edges and triangle altitudes, coordinate bound `1e8 × scale`, rounding bound `2e-6 × scale` | Same feature-relative precision policy; spacing does not override it |
| Fields | Exact boundary/outside geometry, UV0, optional UV1/colors and edge policies; compatible interior fields sample the selected source; uniform material/shading; protected retired seams/creases reject | Exact retained rails/outside fields; replacement interior fields sample the old annulus; protected retired internal edges reject; bridge-chart interior edges are seams with crease zero; replacement interiors are continuous with seam false and crease zero |
| Immutable reference | 1–1,024 explicit reference faces; the embedded mesh also satisfies the source bounds; finite represented projection distance | Same reference contract |

The tangent disk additionally requires three through four independent incoming
frames, positive `blend_extent`, and a finite angle bound in `(0,pi/2]`. Rejected
small extents must be redesigned within the precision contract. The integration
fixture uses extent `0.5`; this is a new tangent control, with all original profile
widths, depths, collars, radii and quality targets retained.

The integration fixture must preserve the authored-path-finishing source, profile
dimensions, outlet, curvature and directional shell thickness. Its 1,024-quad
finished cage already reaches the independent shell source-face ceiling. Replacing
the 48-face interior fill with a 4-by-12 generated grid preserves that count.
Replacing the upper 126-face shoulder transition between 36- and 48-edge rails
with two generated interior rows also preserves it: the three intervals contain
36, 42 and 48 quads. The physical shoulder collar is retained. The local
33-face outer-shoulder tangent disk becomes a 32-face patch, leaving a
1,023-quad cage. These are topology
replacements within the original face budget; the native 64 MiB bound remains.

Quality uses the same ten physical 17-by-17 grids as the previous finishing
workflow: five original legacy represented-cage targets and five independent
straight-profile, zero-depth-interior, local analytic junction and authored-ending
targets. Targets and regions are constructed from the original frozen recipes and
source, including during parameter edits. Every grid requires all 289 samples;
coverage failures reject measurement. Reports retain height and normal mean,
RMS and worst errors, finite normal variation, every regression and explicit
coverage. The current finished cage is the comparison baseline. These finite
represented-triangle measurements do not establish continuous extrema, analytic
tangent continuity, limit-surface quality or a performance advantage.

Native replay requires `surface_topology_transitions_v1`. Recipe controls use
lossless authored f64 values; mesh references remain revision-scoped u64 values.
Use named outputs and count-checked targets rather than generated numeric IDs.

The [compact recipe template](examples/surface-topology-transitions.jsonl) requires
the acceptance driver to embed the frozen original source reference. Run it through
the commands below; piping this template directly to the CLI is unsupported and
rejects the shoulder transition at the existing feature-relative precision guard.
The driver saves the exact enriched full recipe with its run. This reference
supplies the original represented curvature and does not change precision bounds.
To retain editable history within 64 MiB, references contain exact original source
submeshes: 256 lower-panel faces for the pole patch, 128 upper-panel faces for
the shoulder annulus, and 50 faces covering the tangent patch plus its unchanged
0.25 projection reach. Original coordinates, diagonals and fields are preserved.
A focused checkpoint probe compares complete baseline and edited cages with the
full-reference results before accepting this representation change. The complete
original source remains the immutable dimensional and quality reference.
Run against an already built release CLI into a fresh ignored directory:

```sh
python3 scripts/verify_surface_topology_transitions.py --mode reference --probe \
  --out artifacts/local/my-topology-probe
python3 scripts/verify_surface_topology_transitions.py --mode both \
  --out artifacts/local/my-topology-workflow
python3 -m unittest discover -s scripts -p test_surface_topology_transitions.py
```

The baseline uses the unchanged finished recipe and must reproduce the complete
retained authoring cage exactly. An optional `--baseline-binary` selects a frozen
historical executable; input hashes record both executables. The new tangent
patch lies in the zero-depth outer shoulder adjacent to the branch junction.
Its scope preserves the original floor, wall and collar geometry. Acceptance
checks those indexed physical profile faces, vertices, edges and fields exactly,
and independently audits generated interior valences, physical row placement and
actual triangle angles across the tangent patch boundary. Structural acceptance
and measured quality are reported separately; all quality regressions remain.

The recorded reference/Metal run retains 1,023 cage quads under the original
1,024-quad shell-source ceiling. All ten original 17×17 quality grids retain
complete coverage. The independent zero-depth interior improves height RMS from
0.002780023 to 0.001880169 and normal RMS from 0.387708° to 0.305313°.
The shared-junction variation RMS improves only about 0.0285%; its worst variation
and worst normal error do not change. Junction normal RMS increases from
12.893386° to 12.894767° against the legacy represented target and from 5.217898°
to 5.221310° against the independent analytic target. Convex-turn and tapered-ending
height errors also regress. These measurements establish the bounded editable
primitives and an interior improvement, not a general junction-quality win.

See the verification report (`artifacts/surface-topology-transitions/verification.md`, archived)
for all twelve backend pairs, native recovery, export validation and fixed-grid
quality results, including regressions.
