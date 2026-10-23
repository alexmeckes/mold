# Curved quad inset bands

`quad_inset_band` replaces exactly one quad cage face with nested four-sided
rings and an inner quad cap. Ordinary planar quads and explicitly declared warped
quads are supported. Its original four boundary vertices and edges stay shared
with neighboring faces: this produces connected all-quad topology for bounded
eye, lip and cavity edits without opening a hole in a closed head.

Discover the complete direct and selection schemas with
`{"command":"describe_operation","operation":"quad_inset_band"}`. Program edits
use the same `params` shape, with scalar controls for each ring fraction and normal
offset. Select the face through a named output or a count-checked target; do not
retain generated face IDs between revisions.

## Chart controls

The source face's ordered corners define a bilinear chart:

```text
P(u,v) = (1-u)(1-v)P0 + u(1-v)P1 + uvP2 + (1-u)vP3.
```

Each ring has `fraction` and optional `normal_offset` (default zero). Fractions
must strictly increase in `(0, 0.5)`. For fraction `f`, the four chart coordinates
are `(f,f)`, `(1-f,f)`, `(1-f,1-f)`, `(f,1-f)`. These are dimensionless chart
fractions, not physical widths or geodesic distances. A warped quad's bilinear
interior may differ from its stored two-triangle surface.

`normal_offset` is an absolute signed world-space displacement from this original
chart, along `normalize(dP/du × dP/dv)` evaluated at each generated corner. Positive
values follow the source winding; negative values can form a capped cavity. An
offset is not accumulated from the preceding ring, and it cannot exceed the
shortest source boundary edge in absolute magnitude. Positions are sampled cage
geometry, not an analytic rounded surface or a promise about a subdivision limit.

Selection operation parameters:

```json
{
  "kind": "quad_inset_band",
  "params": {
    "rings": [
      {"fraction": 0.08, "normal_offset": 0.01},
      {"fraction": 0.18, "normal_offset": -0.04},
      {"fraction": 0.28, "normal_offset": -0.10}
    ]
  }
}
```

The operation accepts 1–16 rings, adding four vertices and four band quads per
ring plus one cap in place of the source face. A two-ring isolated quad therefore
has 12 vertices, 20 edges and 9 faces. Source limits are 4096 faces, 16384 vertices,
32768 edges and 16384 triangulation triangles; the candidate must also fit 4096
faces and 16384 vertices.

## Fields, validation and outputs

Material and face shading copy from the source. UV0, existing UV1 and corner colors
are bilinearly interpolated in the source chart, including when normal offsets
move geometry. Original boundary corner samples remain exact; neighboring faces
and their corner-field seams remain unchanged. Original boundary edge identities,
seam masks and crease values remain exact. New edges begin uncreased and without
seam masks. Generated faces store an explicit valid quad diagonal, preferring the
source diagonal and trying the other diagonal when necessary.

Source and generated quads must have strictly convex corners in one positive
source area frame. Singular/reversed chart normals, invalid quad folds, collapsed
edges or triangle altitudes, unrepresentable local features, winding reversals
and intersections reject the complete plan. Position placement and rounding are
audited against the resulting local feature scale; large translated coordinates
with unresolved small rings reject. This is a bounded replacement operation,
not automatic anatomy layout or arbitrary concave-polygon inset.

| Output | Contents |
| --- | --- |
| `faces` | Every replacement face |
| `band` | All annular band faces |
| `band_N` | Four faces between loop N and loop N+1, starting at zero |
| `cap` | One innermost quad |
| `edges.loop_N`, `vertices.loop_N` | Each four-sided ring; loop 0 is the retained source boundary |
| `edges.outer`, `vertices.outer` | Retained source boundary |
| `edges.inner`, `vertices.inner` | Innermost generated ring |
| `edges.loops` | Union of all ring edges |

Every generated face records the source face as provenance. Later replacement
operations can prune retired entities from these outputs; provenance does not
automatically rebind every name. Resolve fresh outputs or use a
[live component](live-component-selections.md) seeded by a count-checked semantic
face query when subdivision should consume the complete evolving head.

A complete closed all-quad component can undergo ordinary smooth
[Catmull–Clark subdivision](solid-modeling.md), including the cap and surrounding
face rings. Authored rings set cage structure; they do not infer eyelid or lip
anatomy. Use [quad patch replacement](quad-patch-replace.md) for mixed triangle/quad
disks and [quad strip removal](quad-strip-remove.md) for eligible redundant rings.
