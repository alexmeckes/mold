# Full-profile junction acceptance

This milestone extends the same curved-panel fixture used by
[surface topology transitions](surface-topology-transitions.md). Optimization is
paused. The replacement region must include the three-way junction's floor,
floor collar, walls, shoulder collar and shoulder transition. Its exact boundary
and all exterior geometry and fields remain fixed. Incoming sections retain the
original physical widths and depths; interior floor and wall vertices may reshape.
An outer-shoulder replacement alone does not satisfy this scope.

The [standalone boundary-row example](examples/boundary-row-control.jsonl)
shows the separate bounded control operation. Boundary controls must cover complete incoming rows, with explicit physical
spacing and directions at each station. The passing fixture first applies existing
[constrained subdivision fairing](constrained-subdivision-modeling.md) with exact
incoming-section pins, then replaces the guided core and authors the three rows.
A later fairing solve can consume the row controls as pins when feasible.
Each fairing operation must satisfy its authored constraints and reduce its
finite bending objective before subsequent topology edits. Final physical locks
are audited again after face retirement. Comparing that intermediate bending
objective does not establish a final bending improvement across changed topology.
Solver success alone does not establish a junction-quality improvement.

The independent acceptance evaluator retains the original ten physical 17-by-17
sample grids and targets, including both junction targets. Targets come from the
original frozen source and recipes, including during parameter regeneration.
Every candidate requires all 2,890 samples; missing or layered samples fail.
All height, normal and finite normal variation measurements and every regression
are reported. Junction normal RMS must improve by at least a predeclared one percent against both the legacy
represented target and the independent analytic target. These finite represented
triangle measurements do not establish analytic continuity or limit-surface bounds.

The focused offline probe accepts an already published complete finite-subdivision
mesh. Its default comparison is the retained surface-topology-transition result:

```sh
python3 scripts/verify_full_profile_junctions.py \
  --candidate artifacts/local/my-junction/quality/model.mesh.json.gz \
  --out artifacts/local/my-junction-quality
python3 -m unittest discover -s scripts -p test_full_profile_junctions.py
```

The output directory must be new. The probe records input hashes, complete quality
measurements and every domain delta, including on failure of the improvement gate.
It provides independent physical quality evidence; backend execution, topology,
exports and native recovery require separate construction evidence. Preserve the
native 64 MiB bound and the 1,024-face shell-source limit. Scoped immutable
references must retain original coordinates, represented diagonals and fields,
and must be compared against full-reference construction before acceptance.

For fast existing-fairing feasibility, load and bake the retained authoring native
checkpoint before applying the bounded 56-face solve and one complete finite
subdivision pass:

```sh
python3 scripts/verify_full_profile_junctions.py --fair-native-probe \
  --binary target/release/mesh-cli --out artifacts/local/my-fair-feasibility
```

This probe records the discovered contract, exact loaded cage, executor and binary
hash. It demonstrates composition feasibility for the existing fairing operation;
it does not establish full-profile replacement, row-control, native-regeneration
or GPU acceptance. The default bending weight is `0.2`; the declared one-percent
junction gate remains unchanged across experiments.

Incoming-section witnesses use three distinct ordered chains, with every edge
assigned to one of the five physical bands. Their outside shoulder segments can
follow the existing scalloped source mesh. Frozen orthogonal source frames measure
the projected full endpoint-to-endpoint width, wall-to-wall width and floor depth; world-axis bounding boxes
and total chain lengths are reported separately. Exact retained positions and
edge fields preserve these finite physical dimensions. Separate exterior-face
checks cover corner UVs, colors, material and shading.

## Boundary-row authoring

`boundary_row_control` places the first interior cage row beside an authored
boundary span. Discover its current contract with `describe_operation` before
adapting the [standalone example](examples/boundary-row-control.jsonl):

```sh
cargo run --release -p mesh-cli -- run --reference < docs/examples/boundary-row-control.jsonl
```

The example creates a four-by-four quad grid, declares its quad diagonals, and
controls two consecutive stations while retaining a separate interior pin. All
eight requests must return `ok:true`. The two inspections report 25 vertices,
40 edges, 16 faces and 16 boundary edges, at revisions 1 and 2. The named
`rows.vertices.controls` and `rows.vertices.row_0` outputs each contain two
vertices; `rows.vertices.pinned` contains one. Changing `spacing` from `0.95` to
`0.9` regenerates those outputs, so resolve references again at the new revision.
This small interface example does not establish a full-junction quality result.

Select a connected oriented disk of 1..64 distinct quads with at most 81 patch
vertices. Every selected interior vertex must have its complete face fan inside
the disk. A uniquely matched `boundary_anchor` and positive `anchor_tolerance`
choose the start of the disk's oriented boundary order. Each of 1..16 `rows`
contains a `start_station`, 2..32 consecutive `directions`, and the same number
of `spacing` values. A row may wrap past the end of that boundary order. Station
indices address this anchored local topology; they are not generated vertex IDs.
Upstream topology or anchor changes require checking the row again.

Each stated boundary station must have exactly one adjacent interior vertex.
These interior controls must be distinct and form a connected row. Unsupported
corners, overlapping spans and shared controls reject. A complete incoming
profile needs stations across its floor, collars, walls and shoulder transitions;
a selection confined to the floor does not control its full section. The existing
scalloped shoulder can require a wider local disk to include complete control
vertex fans. Check the entire requested span rather than inferring it from one
tangent guide.

Directions must be finite and resolvably nonzero. The operation normalizes each
direction and places its control at `boundary_position + spacing * direction`.
`spacing` is a positive straight-line distance in model units, at most `1e6`;
it is not a fraction or a geodesic length. Directions must point into the current
patch. No tangent-plane projection is inferred. The cage boundary, all
unaddressed positions, topology, edge policies and fields remain exact. Optional
pins resolve separately and must be distinct patch vertices outside the controls.
Use explicit quad diagonals for controls that can warp their incident quads;
ordinary undeclared polygons must retain their planar contract.

Positive `max_displacement` bounds every authored and represented control motion;
positive `max_distance` bounds the conservative bidirectional represented surface
distance. Both are at most `1e6`. Precision, triangle orientation and final quad
validity are checked before publication. `max_boundary_angle_radians` lies in
`(0,pi/2]` and checks every represented boundary triangle against its unchanged
exterior neighbor. With explicit `allow_sheet_boundary:true`, a free sheet edge
instead compares against its original selected triangle. This is a finite cage
slope audit, not an analytic G1 or subdivision limit-surface guarantee.

The operation has direct, named-selection and Scalar program interfaces. Keep
all authored geometric controls as f64 values and count-check the face and pin
targets independently. Consume `vertices.controls` or the numbered
`vertices.row_N` outputs for downstream constraints. To retain these cage rows
while finishing another bounded disk, pass their independently resolved controls
as pins to the existing `subdivision_constrained_fair`; its own topology,
resource, constraint and bending-reduction requirements still apply. Recheck the
final represented result after composition. Native recovery for both row controls
and profile junctions requires `full_profile_junctions_v1`.

## Junction core replacement inside a full profile

`profile_junction_patch` selects one oriented connected disk of 1..256 distinct
quads. The retained junction fixture uses a 170-face context selection reaching its
floor, floor collar, walls and shoulder collar. The complete 230-face composed
blend also includes the outer shoulder transition through the three row subdisks. The operation rebuilds
only the central ten-quad star and its first edge-adjacent collar. That core must
fit the existing 64-face replacement bound and lie strictly inside the selected
disk. The surrounding selected faces retain their topology, positions and fields.
This is a bounded center-pole redistribution inside a full profile, rather than
a general full-profile remesher.

Discover `profile_junction_patch` through `describe_operation` before authoring
controls. Its `params` has the following shape; the coordinates and incoming
indices must come from the actual selected disk. This fragment describes controls,
not a runnable geometric example:

```text
{
  boundary_anchor: [f64, f64, f64],
  center_anchor: [f64, f64, f64],
  radial_anchor: [f64, f64, f64],
  anchor_tolerance: f64,
  phase: 0 or 1,
  max_motion: f64,
  max_distance: f64,
  iterations: u32,
  tolerance: f64,
  incoming: [
    {boundary_start: u32, boundary_count: u32},
    {boundary_start: u32, boundary_count: u32},
    {boundary_start: u32, boundary_count: u32}
  ],
  position_guides: [
    {anchor: [f64, f64, f64], position: [f64, f64, f64]}
  ]
}
```

Each anchor must match exactly one eligible source vertex within the positive
`anchor_tolerance`. `boundary_anchor` starts the full disk's oriented boundary;
`center_anchor` identifies its interior junction vertex, which must have a complete
ten-quad fan. `radial_anchor` identifies one radial neighbor and starts the fan's
oriented traversal. `phase` chooses one of the two alternating pairings. Five
interior edge rotations redistribute the center's valence from ten to five without
adding faces. These controls address local topology and geometry, rather than
persistent numeric IDs.

`incoming` contains exactly three disjoint spans of the anchored full boundary.
Each span has at least five vertices, may wrap around the boundary origin, and
cannot exceed the boundary count. The operation retains every span position
exactly. It does not infer profile bands: verify that each chosen span represents
the intended incoming cross-section. Separate physical section witnesses can
check widths, depth, fields and continuation through the original profile.

A bounded corner repair moves free core interior vertices in a plane determined
by the source core's area normal. It preserves the core boundary and uses the
same source-derived frame after a rigid transform or winding reversal. Its
positive corner-area target is `0.01` times the squared shortest core-boundary
edge. `tolerance`, in `(0,1]`, bounds the remaining positive area deficit divided
by that squared edge length, including after representation. `iterations` is
1..4096. A small deficit alone does not certify a valid patch: strict represented
convexity, orientation, contact and precision checks still apply.

Optional `position_guides` supplies at most 64 finite authored positions. Each
`anchor` must uniquely match a distinct core interior vertex; its `position` stays
pinned during the corner repair. Unaddressed core interior vertices remain free.
All geometric values retain f64 through Scalar programs. Guides must satisfy the
same ideal and represented precision, motion, corner and conservative surface
distance checks as automatic placement. Thin geometry can reject automatic
placement even when explicit representable authored guides can express a valid
patch. Successful cage placement also does not guarantee that a later subdivision
operation satisfies its own precision bounds.

Guide anchors and positions describe the current source geometry. Upstream
curvature, section or topology changes can invalidate them. Reinspect the source,
reauthor the affected guides and incoming spans, and resolve count-checked targets
again before regeneration. Do not round authored f64 controls to repair a rejected
placement.

`max_motion` and `max_distance` are positive finite physical distances, each at
most `1e6`. Motion bounds cover both ideal and represented generated core positions;
the distance bound conservatively compares the original and replacement represented
triangle surfaces. The source and output retain all existing global resource
bounds. Core replacement requires uniform material and shading, continuous UV0,
and all-or-none continuous UV1 and color fields. Retired interior seams or creases
reject. Every face, vertex and field outside the core remains exact, including the
full selected boundary and incoming sections.

Face roles `faces` and `patch` cover the full selected descendant disk; `core`
covers only its replacement faces. Vertex and edge `boundary` roles describe the
full disk, while `core_boundary` describes the retained replacement boundary.
Vertex `interior`, `junction_center`, `poles_3` and `poles_5`, and edge `interior`,
belong to the core. Numbered `vertices.incoming_section_N` roles expose the three
retained spans. Resolve these roles after every regeneration.

Compose row controls and existing constrained fairing on independently resolved
smaller disks. Their existing limits still apply: neither the 170-face fixture
region nor a general full patch above 64 faces can be passed directly to those
bounded tools. Keep authored rows as separately resolved pins where appropriate,
then audit the final candidate's constraints and frozen quality targets. The
operation itself makes no quality-improvement or analytic-continuity guarantee.

The complete fixture is the [compact JSONL template](examples/full-profile-junctions.jsonl).
The acceptance driver restores its three exact original source submeshes, as in
the previous milestone. Piping the compact template directly to the CLI is unsupported.
Run the full workflow with an already built binary into a new directory:

```sh
python3 scripts/verify_full_profile_junctions.py --workflow --staged --mode both \
  --binary target/release/mesh-cli --out artifacts/local/my-full-profile-workflow
```

The tested order is pinned finite fairing, guided core replacement, three complete
15-station boundary-row edits, then directional shelling and subdivision. The row
targets are explicit dyadic Cartesian offsets of `1/1024` model units toward the
junction, expressed through authored directions and physical spacing. Incoming
boundary positions remain exact. The editable guide test changes one authored Z
coordinate by `1/1048576` model units within its declared baseline ±`1/1048576`
range; the row queries include this range. This is a narrow source-dependent test.
Changing the upstream profile requires reviewing the anchors, guides, sample locks
and row selections again.

Persistence uses two explicit artifacts. The complete original construction plus
the new finishing recipe reproduced the accepted cage exactly and saved a
35,059,821-byte baseline native file. Saving that full program after the guide edit
rejected at the unchanged 64 MiB native bound. The finishing checkpoint therefore
keeps the five new operations editable over an exact frozen upstream cage. The
complete upstream construction recipe and its full baseline native remain separate,
regenerable evidence. Upstream curvature and path controls are not parameters of
the active finishing program; rebuilding them requires refreshing that program's
base. No native format, serialization or resource bound changes support this split.

The final positional lock is an independent physical XY correspondence on the
complete one-pass subdivision triangle surface. Its original source face retires
during replacement. This explicit height witness does not claim that the retired
sample address remains valid, nor that it measures an analytic limit surface.

## Recorded result and regressions

The explicit-reference and Apple M5 Pro/Metal runs pass the frozen one-percent
junction gate for both the baseline and actual guide-coordinate edit. All ten
17×17 grids retain all 2,890 samples, without alignment or omitted samples.

| Frozen junction target | Prior normal RMS | Baseline normal RMS | Edited normal RMS | Baseline / edited reduction |
| --- | ---: | ---: | ---: | ---: |
| Legacy represented cage | 12.894767° | 12.748782° | 12.748783° | 1.132129% / 1.132122% |
| Independent analytic target | 5.221310° | 5.006161° | 5.006162° | 4.120592% / 4.120569% |

Junction finite normal variation **regresses**: RMS increases from 1.319549 to
1.338411 radians per unit (1.42948%), and the worst value increases from 4.434289
to 4.741799 (6.93483%). Junction worst height error, mean absolute height error
and mean normal error also increase. The border floor/walls, concave turn and
zero-depth interior contain additional regressions. Both complete per-domain
reports retain every height, normal and variation metric and every increase.
Long, skewed quads remain; the result establishes the declared finite normal-RMS
improvement with these explicit tradeoffs.

The cage remains 1,023 quads and 1,068 vertices. The 230-face composed blend covers
all five bands; the profile operation uses 170 context faces and replaces only
30 core quads. Three disjoint row disks contain 33, 32 and 31 quads, with all 45
station controls independently matching their authored targets exactly. The
junction center valence decreases from ten to five. The core interior has seven
valence-three, two valence-four and six valence-five vertices.

All eight reference/Metal stage pairs have equal complete indexed meshes and
byte-identical GLBs. Independent Khronos validation finds zero errors and zero
warnings in all 16 GLBs. Independent shell checks match the complete represented
centered-offset vertex multisets, with zero transverse movement and half-thickness
rounding error at most `2.98e-8` model units. This is a represented f32 thickness
audit. The final physical lock errors are `0.000336765` and `0.000337277`, both
within `0.02` model units.

The staged native baseline/edit sizes are 52,604,143 / 63,614,485 bytes for
reference and 52,604,783 / 63,615,685 bytes for Metal. They retain earlier upstream
history while exposing the five finishing steps as the active program. The tested
single guide edit fits the existing bound; further accumulated edit history is
not guaranteed to fit. Preview commit/discard, request replay, undo/redo, reopening
and both baseline/edited downstream derivations pass. The rejected interval edit
fails early parameter validation and preserves revision, program, selections,
history and request ledger, apart from the documented allocator allowance.
