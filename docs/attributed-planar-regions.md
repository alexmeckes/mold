# Attributed planar region edits

`inset_region` and `extrude_region` accept an optional `attribute_policy`:
`"legacy"` (the default, omitted when serialized) or `"generated_charts"`.
Discover the exact direct, selection and program schemas through
`describe_operation` or `schema`; see the [agent guide](agent-guide.md).
The policy changes channel transfer and seam handling within the existing bounded
planar region operations. It does not change their geometric construction limits.

## Generated charts

Every selected face must have the same material and shading policy. UV1 and corner
colors independently require all-or-none presence across selected faces; either
channel may be absent. Missing channels are not synthesized. Unselected faces keep
their UV0, optional UV1, colors, material and shading samples exactly.

Extrusion retains each selected face's corner ordering, UV0, optional UV1 and RGBA
samples while moving its vertices. Consequently, distinct charts on adjacent
selected faces, including internal seams and creases, remain representable and
are retained. Generated cap edges inherit their original seam and crease values;
UV0 or UV1 discontinuities on retained cap charts also mark seams.

Inset replaces the selected region by one cap with the same outer and hole
boundaries. Each cap corner copies the original corner sample at that boundary
vertex, even though the vertex moves during the inset. Samples are retained rather
than reprojected or interpolated at the new position. All selected source corners
sharing a vertex must agree exactly in UV0 and every present optional channel.
Otherwise there is no unique retained sample and the operation rejects the edit.
Inset also rejects removal of any internal selected edge marked as a seam or with
positive crease. Interior vertices and unprotected internal partitions disappear;
no claim is made that the resulting single cap retains the former triangulation
or the former piecewise interpolation inside the polygon.

Each generated outer or hole wall (or inset rim quad) owns a separate UV0 unit
chart in its boundary order:

```text
original a: (0,0)   original b: (1,0)
new a:      (0,1)   new b:      (1,1)
```

The face corner order is `[original a, original b, new b, new a]`.
If selected UV1 is present, that quad receives the same unit chart in UV1. These
charts are local parameterizations; they are not packed atlases or a texel-density
promise. Every quad perimeter is explicitly marked as a seam, including edges
whose numeric UV endpoints happen to match another chart.

If colors are present, each generated quad takes RGBA values from the selected
source face owning its original boundary edge, in the order `[color(a), color(b),
color(b), color(a)]`. There is no blending between adjacent source charts.
Generated walls inherit that region's material and shading and have that boundary
owner as provenance. Inset caps have all selected faces as provenance; extrusion
caps retain their individual source face as provenance.

Original perimeter crease values remain on surviving perimeter edges and are
copied to their corresponding cap edges. Extrusion also transfers internal cap
edge policies. New vertical wall edges start with zero crease. Remote edge IDs,
seams and creases remain unchanged; a selected boundary shared with an unselected
face becomes a seam because it now borders a generated chart.

## Existing bounds and output roles

Selections remain connected through edges, coplanar and consistently oriented,
with ordinary faces and one outer boundary. Existing budgets remain 1024 selected
faces, 3..64 vertices per boundary and at most 16 holes. Inset retains the existing
positive-distance miter, boundary-collapse and geometry validation requirements;
extrusion accepts a finite nonzero signed distance. Distance-relative f32 precision
and final mesh validation continue to apply. Failures publish no partial edit.

Both operations publish `cap`, `outer_walls`, `sides` and named
`hole_walls.<name>` roles. Inset additionally publishes `inset` and `rim`;
extrusion publishes `top` and `side_faces`. Consume those named outputs or
count-checked program targets rather than generated IDs.

Legacy retains the prior behavior: selected UV0 must be continuous at shared
vertices, protected internal selected edges cannot be removed, and optional mesh
channels remain outside the region-edit contract. Existing requests that omit the
policy keep that behavior. See [mechanical modeling](mechanical-modeling.md) for
region geometry and [game assets](game-assets.md) for channel authoring.
