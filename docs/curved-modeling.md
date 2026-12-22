# Local surface insets and quad-chain bevels

`inset_surface_region` adds width-driven rings to a curved or concave triangle/quad disk.
`bevel_quad_chain` replaces a two-sided quad collar around an unbranched chain or
loop, including ordinary valence-four cage vertices. Both retain the outer
attachment to the source mesh, expose named continuation outputs, and reject an
invalid candidate atomically. Optimization remains paused.

Discover each authoritative contract and schema before constructing requests:

```json
{"command":"describe_operation","operation":"inset_surface_region"}
{"command":"describe_operation","operation":"bevel_quad_chain"}
```

These are direct model operations, named-selection operations and parameterized
program edits. Direct operations put `faces` or `edges` and `params` inside
`parameters`. Selection operations have `kind` and `params`; the named selection
supplies the entities. Programs use the selection shape inside an edit action and
resolve a count-checked `Target` again on regeneration. Inset targets must be faces
with bounds inside 2..32; bevel targets must be edges with bounds inside 2..64.
All geometric controls accept program Scalars. Inset ring controls compile to
f32; bevel width and profile coefficients retain f64 values through compilation,
selection, serialization and replay. Clients must also preserve u64 entity IDs
losslessly and treat resolved references as revision scoped.

## Surface-region inset

The direct parameter shape is:

```json
{"kind":"inset_surface_region","parameters":{"faces":[101,102],"params":{"rings":[{"width":0.08,"depth":0},{"width":0.14,"depth":-0.04}]}}}
```

The IDs illustrate the shape; obtain actual targets from named outputs or
count-checked queries. There is no projection-frame parameter. At each original
boundary vertex, the planner computes an area-weighted source normal, projects
the incoming and outgoing boundary directions into its tangent plane, and solves
the parallel supporting-line miter there. The authored `width` is the distance
from those two tangent supporting lines. On a planar disk this gives ordinary
physical inset miters, including concave corners. Each miter must be shorter than
eight widths.

On a curved disk, the tangent miter direction is projected into a compatible
incident source triangle. A bounded straight trace transports that direction
across source triangle edges; its intrinsic travel length is the original tangent
miter length. This is a local surface control, without a constant geodesic-distance
guarantee from the entire boundary. Different viable starting traces must finish
within `1e-7` times the shortest source edge. Ambiguous edge or vertex crossings,
escaping the selected disk, or exceeding 128 trace steps reject. Explicit source
quad diagonals determine the triangle surface used by the trace.

Every ring is absolute from the original boundary and surface. Ring widths must
be finite, positive and strictly increasing; depths must be finite and signed.
The magnitude of depth and each width cannot exceed 20 percent of the shortest
selected source face edge. After tracing, `depth` displaces a ring point along
the normalized barycentric interpolation of source vertex normals. Source vertex
normals sum the area vectors of incident selected faces, giving every corner of a
face the same face contribution. Each generated vertex samples source UV0,
optional UV1 and colors from its trace triangle before depth displacement.

The final cap retains the source triangle/quad graph. Its boundary maps to the last ring;
its interior vertices keep their source tangential positions and move only by the
last ring's depth along their frozen source normals. Interior fields are copied.
Triangular caps have no diagonal. Explicit quad caps retain their source diagonal;
an invalid result rejects without trying the alternate diagonal. Unmarked quad
caps and new bands retain the historical `zero_two` then `one_three` search.
Previously, explicit caps also searched diagonals; stored native snapshots remain
unchanged, but regenerating those older programs may produce a different cap or
reject. The inset does not redistribute cap interior vertices to make room for rings.
Narrow or strongly curved caps that cannot accommodate this construction reject.
New faces can span several source triangles, so zero-depth rings do not promise
identical coverage of the original piecewise triangle surface.

The selection must be a connected oriented disk of 2..32 distinct triangle/quad faces without
holes, with a simple 4..64-vertex boundary. Curved, explicitly warped source quads
are supported within the kernel's quad bounds. Adjacent source triangle normals
must have dot product at least 0.25, approximately a 75.5-degree fold limit. Source
interior vertices cannot attach to unselected faces. Material and shading must be
uniform; UV1 and colors must each be present on every selected face or absent on
every selected face. Shared-vertex UV0, UV1 and color values must agree. Retiring
an interior seam or nonzero crease rejects.

With boundary count B, ring count R and original interior-vertex count I, there
are B*R+I generated guides and B*R+F generated faces for F selected faces. Both
counts are at most 64, and R is 1..4. The source has at most 16384 vertices,
32768 edges, 4096 faces and 16384 represented triangles. Conservative bounds
before retirement require source vertices plus guides <=16384 and source faces
plus generated faces <=4096. Original outer boundary positions and edge IDs,
outside faces, and retained edge seam/crease policies remain unchanged. New edges
have no seam or crease marks. Each new face records every selected source face as
its provenance.

| Entity | Named roles |
| --- | --- |
| Faces | `faces`, `cap`, `band`, `band_1` through `band_R` |
| Vertices | `loop_0` through `loop_R`, `outer`, `inner` |
| Edges | `loop_0` through `loop_R`, `outer`, `inner`, `loops` |

`loop_0` and `outer` address the retained original boundary. `loop_R` and `inner`
address the last ring. `band_N` is the band leading into ring N; `band` is their
union. Cap count equals the original selected face count. There is no `patch`
face-role alias for this operation.

## Quad-chain bevel

The direct parameter shape is:

```json
{"kind":"bevel_quad_chain","parameters":{"edges":[201,202,203],"params":{"width":0.12,"profile":[[1,0],[0.5625,0.0625],[0.25,0.25],[0.0625,0.5625],[0,1]]}}}
```

The selection is one connected unbranched open chain of at least two edges or a
closed loop of at least three edges, with at most 64 edges. Every selected edge
must have two oppositely oriented incident source quads, one per side. Each quad
belongs to exactly one selected edge. Nonterminal chain vertices must have exactly
four incident source edges and four incident faces, all in the selected edge
collar. The opposite source vertices form two simple disjoint outer rails. Source
quads may be explicitly nonplanar; triangles, branched junctions, overlapping
collars and arbitrary high-valence interior vertices are unsupported.

For each nonterminal chain vertex C, let L and R be its source transverse rail
neighbors. The setback points are
`SL = C + width*(L-C)/length(L-C)` and
`SR = C + width*(R-C)/length(R-C)`.
Thus `width` is a physical distance along each existing transverse rail edge. It
is not perpendicular distance from a fitted face plane or geodesic strip width.
Width must be positive and finite, and strictly less than half the length of
every active transverse rail edge.

A profile sample `[l,r]` creates `P = C + l*(SL-C) + r*(SR-C)`. There must be 2..17
samples, starting exactly at `[1,0]` and ending exactly at `[0,1]`. Both weights
are nonnegative, their sum is at most one, left weights strictly decrease and
right weights strictly increase. The remaining weight belongs to C. Two samples
give a straight chamfer. The five samples above approximate a quadratic rounded
section with four bands; this is an authored polygonal profile, without a
circular-radius guarantee.

Closed loops have the full authored section at every vertex. Open endpoints
retain their original vertex identities and collapse all profile samples to that
same tip. The first and last selected segments taper from zero width to the full
section, producing triangular bevel fans with quad shoulders. There is no separate
taper-length control, full-width end cap or junction solver. The construction
preserves the attachment to unselected faces at each endpoint. For authored
taper lengths, width stations and quad endings, use the separate
[controlled variant](controlled-curved-bevels.md); its bounded two-edge corner
operation also provides explicit miter/patch templates.

Chain orientation is deterministic from source topology, independent of input edge
order: an open chain starts at its lower-ID endpoint; a loop starts at its lowest
vertex ID and visits its lower-ID neighbor first. Left is the side whose face
boundary follows that chain direction. These side labels do not encode a global
axis or anatomical side, and may change after upstream topology changes.

Each pair of side faces must share material and shading, and agree on UV1/color
channel presence. If colors exist, both side owners must agree at each source
chain endpoint. Shoulders inherit their own source face's material and shading,
and linearly interpolate its UV0/UV1/colors along the transverse source edge.
Retained outer corners keep their source fields. Bevel bands inherit the common
material/shading and receive independent unit UV0 charts, plus matching unit UV1
charts when that channel exists. Their colors use the same convex combination of
source-chain and left/right setback samples as their position. Band boundaries
are seams. New longitudinal profile edges have zero crease.

Outside faces and surviving source vertices remain exact. Every retained edge
keeps its ID and seam/crease policy. A shortened transverse edge inherits the
source transverse edge's seam and crease. Retired selected chain edges must be
unmarked: a seam or nonzero crease rejects because it has no unique profile
successor. Shoulders record their own source face as provenance; each bevel band
records both source side faces.

The source has at most 32768 edges, 16384 vertices, 4096 faces and 16384 represented
triangles. For N chain vertices, E selected edges and S profile samples,
conservative pre-retirement bounds require source vertices plus N*S <=16384 and
source faces plus E*(S+1) <=4096.

| Entity | Named roles |
| --- | --- |
| Faces | `faces`, `bevel`, `shoulders`, `tips`, `profile_0` through `profile_(S-2)` |
| Vertices | `profile_0` through `profile_(S-1)`, `rail_left`, `rail_right`, `tips` |
| Edges | `profile_0` through `profile_(S-1)`, `rail_left`, `rail_right`, `tips` |

Face `profile_j` contains the band between samples j and j+1; edge/vertex
`profile_j` contains sample row j. `rail_left` and `rail_right` are the generated
setback rows, rather than the retained outer source rails. Face `tips` contains
the tapered bevel triangles; vertex `tips` contains the two retained source
endpoints; edge `tips` contains bevel fan edges incident to them. All tip roles are
empty for closed loops.

## Precision, transactions and continuation

Both planners validate the source and build a private replacement. They audit
original f64 target triangle orientation and local feature size, represented f32
placement and face validity, and full-mesh intersections on both original finite
f64 targets and represented publication triangles. Exact dyadic intersection
predicates preserve the kernel's existing allowed shared-edge/vertex contact
policy. Folded faces, collapsed features, unintended contacts and incompatible
attributes reject atomically.

A target coordinate must stay within `1e8` times the applicable local feature;
f32 rounding error must stay within `2e-6` times that feature. The feature audit
includes resulting edge lengths and original triangle altitudes. Inset placement
also includes the shortest source edge, successive width gaps and nonzero depth
differences; bevel initial placement uses width before the resulting-face audit.
Tiny edits that disappear after representation or become unresolved at a large
translation reject. Neither operation promises a smooth subdivision limit
surface, preserved volume, automatic topology inference or a global offset metric.

Document outputs prefix edge roles with `edges.` and vertex roles with
`vertices.`. The shared explicit-plan adapter also exposes `vertices.created`,
`vertices.border` and `edges.boundary`; these generic roles may be empty. For
example, a bevel with `output_prefix:"rounded"` publishes
`rounded.bevel`, `rounded.edges.rail_left` and `rounded.vertices.tips`. Resolve
these after publication, check cardinality, and use count-checked targets again
on regeneration. Use private `prepare`/`commit` previews when combining edits;
a later failure publishes none of the batch. Native checkpoints require
append-only capability `curved_modeling_tools_v1`, including operation usage in
programs, history or replay receipts.

The combined [shoulder-armor JSONL example](examples/curved-shoulder-armor.jsonl)
and [verification driver](../scripts/verify_curved_modeling.py) construct a
procedural quad grid, bend it through 160 degrees, add a surface inset ring, bevel
an open curved rim, and subdivide once. The editable open modeling surface has
32 cage faces (28 quads and four tapered-tip triangles), then 124 subdivision
quads. This is a surface study, with no solid thickness. The additional thin-shell
attempt rejects at the existing f32 feature precision bound around small tip
faces; the driver checks that the rejection preserves the published program.

The driver checks independent cylindrical inset samples, oriented topology,
original boundary retention before subdivision, parameter regeneration, private
preview/replay, native continuation and late-failure rollback. Reference and
actual Metal meshes agree exactly for the cage, subdivision and final surface;
all six GLB exports validate without errors or warnings. See the retained
verification report (`artifacts/curved-modeling/verification.md`, archived).

Subdivision retains its preferred `zero_two` child diagonal whenever valid and
uses `one_three` only if the preferred child fails the same quad audit. This is
needed at two tapered-tip children in the example. Both-invalid children and
intersections still reject. The coarse cage retains concentrated topology and
visible pinching around its open ends; it is not a production character mesh.
GPU execution still includes CPU planning and publication validation, and this
acceptance workflow establishes no performance or scaling result.
