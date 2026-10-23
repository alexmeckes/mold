# Physical surface-offset bands

`surface_offset_band` partitions an existing triangle patch with connected closed
parallel cut loops. Use the resulting strips for eyelid and lip support topology.
It retains the represented faceted surface: it does not shrink a polygon toward its
centroid, move the cage, or add thickness.

The selected patch must have a single consistent isometric development into a plane.
Planar patches and bounded folded/developable patches work; a patch with nonzero
intrinsic curvature or overlapping developed triangles rejects. This is not a
general geodesic offset operation on a doubly curved head. Author a suitable local
faceted patch and its corridors explicitly. No anatomy or shortest route is inferred.

## Inputs and distance convention

The direct operation is `Operation::SurfaceOffsetBand { faces, params }`, where
`surface_offset_band::Params` contains:

- `curve`: a [surface trace](surface-trace.md) with `closed: true` and 3–24 spans.
  Every span names an ordered corridor of edge-adjacent triangles and barycentric
  start/end weights in the stored triangle corner order. Span endpoints join on the
  actual mesh, and the complete developed curve must be simple.
- `distances`: 2–8 strictly increasing finite signed physical distances, in model
  units. Positive distance is left of the directed curve when viewed from the
  oriented surface normal. A counterclockwise curve therefore has positive inward
  parallels. Negative distances create outward parallels; zero cuts the curve itself.
- `miter_limit`: finite in `[1,64]`, bounding corner displacement divided by the
  absolute offset distance. A rectangular corner requires at least `sqrt(2)`.
- `mark_seam`: whether to mark the generated parallels as seams. The nested
  `curve.mark_seam` value is ignored; this outer field controls generated edges.

Each authored straight span is offset by its signed perpendicular distance in the
isometric development. At a bend, adjacent offset lines intersect in a miter. The
width is the physical perpendicular distance to the supporting span lines; the
corner miter can be farther from the original bend. This is a mitered parallel
contract, not a rounded closest-distance level set. Each output segment follows
source facets when it crosses a crease.

All requested parallels must remain within the selected patch, be simple, preserve
the curve's orientation, remain strictly nested, and avoid contacts with existing
vertices, source boundaries or each other. Reversals, collapsed inward parallels,
ambiguous crossings and excessive miters reject the complete plan. Each adjacent
pair of distances must produce one connected face band.

## Selection and program APIs

`SelectionOperation::SurfaceOffsetBand { params }` uses
`program_facial::SelectionBand`. Its `curve` is
`program_anatomy::SelectionTrace`: every route entry names a separate exactly-one-face
selection, independently resolved in the current revision. The primary selection
contains all triangles of the developable patch, including room for outward offsets.

Program `Edit::SurfaceOffsetBand { params }` uses `program_facial::ProgramBand`.
The curve's route entries are count-checked face `Target`s with both `min_count` and
`max_count` equal to one. Its barycentric controls, distances and miter limit are
scalars, so a parameter can drive a symmetric pair using scales `-1` and `1`.
Resolve all corridor targets again on regeneration. Use named results for subsequent
material edits or other supported modeling operations.

Direct JSONL shape, with illustrative revision-local triangle IDs:

```json
{"kind":"surface_offset_band","parameters":{"faces":[5,6],"params":{"curve":{"spans":[{"route":[5,6],"start":[0.2,0.6,0.2],"end":[0.5,0.3,0.2]},{"route":[6],"start":[0.5,0.3,0.2],"end":[0.2,0.3,0.5]},{"route":[6,5],"start":[0.2,0.3,0.5],"end":[0.2,0.3,0.5]},{"route":[5],"start":[0.2,0.3,0.5],"end":[0.2,0.6,0.2]}],"closed":true,"mark_seam":false},"distances":[-0.04,0.04],"miter_limit":2,"mark_seam":true}}}
```

Those weights describe the flat two-triangle fixture used by the
[geometry tests](../crates/mesh-model/tests/surface_offset_band.rs), with vertices
`(-1,0,0)`, `(0,0,0)`, `(0,1,0)` in face 5 and `(0,0,0)`, `(1,0,0)`, `(0,1,0)` in
face 6. They are not persistent construction IDs. Discover the current operation via
`describe_operation` and use named selections/count-checked targets in saved work.
The [document tests](../crates/mesh-document/tests/facial_bands.rs) contain a complete
semantic scalar program and native continuation checks.

## Results and preservation

Named face outputs are `band` (the union of all adjacent strips), `band_0`,
`band_1`, … (the strip between each adjacent pair of distances), and `modified`
(the current descendants of the selected patch). Edge outputs are `loops` and
`loop_0`, `loop_1`, … in distance order; vertex output `loops` contains all loop
vertices. Standard explicit-plan boundary/created roles are also available.
Document edge and vertex names receive their usual `edges.` and `vertices.` prefixes.

Every loop is an actual connected degree-two edge cycle in the existing surface.
The output can contain triangles, polygons and polygons with holes. It does not
promise an all-quad collar. Existing source vertices retain their positions. Source
facets are partitioned, face ancestry reaches the original face, and material and
shading ownership remain face-local. UV0, UV1 and corner colors are interpolated
within their source face, preserving chart discontinuities. Split source edges
retain seams and crease weights. Incident unselected polygons can be conformed at
shared cuts and must satisfy the existing knife's planar/affine-field restrictions.

## Bounds, precision and validation

The primary selection accepts at most 64 distinct live triangles. The inherited
surface-trace source bound is 2,048 faces, 8,192 vertices/edges and 4,096 derived
triangles. Each generated parallel accepts at most 64 face intervals; intermediate
selected descendants may not exceed 128 cells. The underlying knife enforces
additional intermediate/candidate face, vertex, corner and triangulation budgets.
A large number of requested loops or narrow remainders can exhaust those bounds.

The planner checks consistent unfolding, non-overlap of developed triangles, signed
physical offsets, curve simplicity/nesting, complete face-owned routes, connected
bands, closed final cut cycles and full mesh validation. It audits final represented
positions against the smallest incident edge or triangle altitude, including narrow
remainders. Unrepresentable narrow bands, large translated coordinates and
ill-conditioned facets reject; acceptance does not depend on a remote large face.
All work is planned on a private clone, so failure publishes no partial band.

Geometry planning and audits execute on the CPU. The selected executor constructs
the resulting recipe; CPU reference tests do not certify actual GPU execution.
The independent rectangle tests check physical loop bounds and the analytic strip
area `2 * half_width * perimeter` on both a flat sheet and a folded sheet, in
addition to preservation, multiple signed bands and rejection cases.
