# Rounded vertex bevel

`rounded_bevel_vertices` replaces an isolated convex trihedral corner with a
sampled curved quadratic patch. It trims the three incident planar faces to shared
parabolic boundary samples and fills the entire corner with oriented triangles.
It is useful for softening individual box or wedge corners on game props.
The existing [`bevel_vertices`](vertex-bevel.md) remains planar truncation.

Use `describe_operation` for the contract and typed schemas. The operation is
available as a direct model operation, document vertex-selection operation and
parameterized program edit. The [runnable program](examples/rounded-vertex-bevel.jsonl)
selects a corner by represented position with an exact count, then rounds it.
Named outputs are preferable to generated IDs; selections are revision scoped.

## Shape and sampling

`width` is the physical setback along each of the three incident edges. It is
**not a spherical radius**. Let `o` be the original corner and `e0,e1,e2` the unit
vectors from it toward its three neighbors. The underlying surface is

```text
p(a,b,c) = o + width * (a² e0 + b² e1 + c² e2)
a,b,c >= 0; a+b+c = 1
```

In local edge coordinates this is `sqrt(x/width)+sqrt(y/width)+sqrt(z/width)=1`.
The retained solid lies on the convex side of this surface. The formula also works
for skewed, well-conditioned trihedral corners; orthogonality is not required.
Each boundary is a parabola on its original source plane. The analytic tangent
plane equals that source plane along the open boundary arc. At the three edge
endpoints, two original sharp faces still meet and the analytic patch has a
singular tangent limit. This operation rounds the vertex locally; it does not
round the remaining lengths of the incident edges.

`segments` is `2..16` and uniformly samples barycentric coordinates. Each corner
produces `segments²` triangles and `(segments+1)(segments+2)/2` vertices, including
its shared boundary samples. These are chords of a curved surface. Higher sampling
improves the silhouette and the approximation to tangency; finite polygon samples
do not have exact tangent normals. Generated triangles use smooth shading, while
source faces retain their original shading. For an orthogonal corner, the analytic
removed volume is `width³/90`; finite sampling removes slightly more volume and
converges to this limit. Planar truncation removes `width³/6` instead.

## Supported neighborhoods and rejection

The source must be a validated, closed, consistently oriented manifold solid.
Each selected vertex must have exactly three incident edges and three ordinary
planar faces, with a convex outward fan. Its three unit edge vectors must have
absolute determinant at least `0.1`. The source faces may have at most 64 corners
after trimming and may not contain holes or stored quad diagonals. Each incident
face must lie within `width*2e-6` of the local plane through the selected corner
and its two neighbors, independently of the ordinary face validator's global
extent tolerance. Unchanged remote faces may have holes or stored quad diagonals.

`width` must be positive and finite and strictly less than one quarter of every
incident edge length. All other corners of each incident face must be outside the
containing cut tetrahedron and remain in the local convex wedge. A conservative
support check rejects any remote face whose axis-aligned box touches the edit's
containing box. This can reject a geometrically separated skewed neighborhood;
there is no implicit clipping or remote repair. The final result undergoes full
intersection, topology, field and solid orientation validation.

Select `1..32` unique vertices with disjoint source-face neighborhoods in one call.
Other original corners sharing faces can be rounded in subsequent operations; all
eight original box corners can be rounded this way. Regenerated targets must resolve
again at the current revision and retain a checked cardinality.

Bounds are checked before expensive source validation: at most 4096 source faces,
16384 source vertices, 32768 source edges and 16384 source triangles. The conservative
output estimate permits at most 16384 faces, 32768 vertices and 32768 triangles.
Represented positions must meet both a width-relative `1e-6` f32 error bound and a
`1e-3` bound relative to the nominal smallest sample scale `width/segments²`.
Ill-conditioned fans, unrepresentable widths, collapsed samples and invalid results
reject atomically without changing the source. No silent planar fallback occurs.

## Attributes and named outputs

Retained faces keep their IDs, materials, shading and all unchanged corner fields.
New boundary UV0, UV1 and colors use affine interpolation from the source corner
and its two neighboring corners, evaluated in f64 and audited before f32 conversion.
Trimmed original edges inherit their source seam and crease values. Remote entities
and fields remain unchanged.

The generated patch uses the material of the lowest incident FaceId and one
continuous barycentric UV0 chart. It also receives that chart as UV1 if any incident
face has UV1. Incident source faces retain their own optional UV1 coverage. Colors
must be present on all three incident faces or on none. Generated patch colors
average the three original corner colors and average each incident edge's two
source-chart color slopes, then evaluate those affine slopes at each patch sample.
This deliberately blends source color seams on the generated chart; retained source
charts keep their separate fields. New boundary edges are UV seams with crease zero;
interior patch edges have no seam and zero crease. Finite channel interpolation is
audited at `1e-6` relative to source channel scale (with scale floor 1).

| Role | Entities |
| --- | --- |
| `faces` | Modified original faces and generated rounded faces |
| `modified_faces` | Three retained trimmed faces per corner |
| `bevel_faces` | Generated curved-patch triangles |
| `vertices.cut_vertices` | All generated patch samples, including boundary samples |
| `edges.bevel_boundary` | `3*segments` shared patch/source boundary edges per corner |
| `edges.trimmed_edges` | Three shortened original edges per corner |

Face provenance maps each retained face to itself and each generated triangle to
all three incident source faces. Construction uses explicit recipe positions; CPU
planning and publication validation apply to both reference and GPU execution.
