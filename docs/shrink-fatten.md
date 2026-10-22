# Signed vertex-normal shrink/fatten

`shrink_fatten` moves each selected vertex by a signed distance along its source
vertex normal. Positive distance follows the oriented normal; negative distance
opposes it. All selected vertices move simultaneously. Vertex, edge and face IDs,
polygon connectivity and stored quad diagonals remain unchanged.

Discover the direct and selection schemas before constructing a request:

```json
{"command":"describe_operation","operation":"shrink_fatten"}
```

The direct operation takes `vertices`, finite nonzero `distance`, and an explicit
`normal_mode`: `area_weighted` or `angle_weighted`. Selection operations consume a
named vertex selection and take the same distance and normal mode. Program edits
resolve a count-checked vertex target again on regeneration and allow a scalar
expression for distance. See the [agent guide](agent-guide.md) for selection,
preview, atomic transaction and recovery rules.

## Normal policy

Normals come from the complete represented source-triangle neighborhood of each
selected vertex, including triangles in incident unselected faces. Polygon
triangulation and explicit quad diagonals define that representation. Shading,
seam and crease flags do not split this geometric normal.

`area_weighted` sums each incident triangle's oriented area vector and normalizes
the result. `angle_weighted` sums each incident triangle's unit normal multiplied
by its interior angle at the vertex, then normalizes. Each vertex moves by exactly
`distance` times this unit source normal before f32 conversion. Normals are
calculated in f64 before any positions change; input selection order has no effect.

Area weighting can depend on a planar polygon's triangulation. For example, unequal
incident triangle areas produce a normal biased toward the larger triangle. Angle
weighting accumulates the polygon corner angle for coplanar constituent triangles,
so a box with all vertices selected has equal outward corner components and remains
planar. Shrink/fatten is a vertex displacement; it does not solve constant-distance
offset planes, create thickness, add closure or change topology. A selected vertex
with no incident triangles rejects as undefined. Near-cancelling normals also
reject before normalization: for `n` incident triangle contributions, the sum's
magnitude must exceed the sum of its positive weights times
`max(1e-8, 64 * f64::EPSILON * (n + 1) / 1e-6)`. This conservative conditioning
margin reserves a `1e-6` relative normalization-error budget and grows with the
number of contributions. It prevents tiny source-normal residuals from amplifying
f64 arithmetic noise into a displacement that passes the final f32 audit.

## Geometry and precision bounds

Select 1..256 distinct live vertices affecting 1..1024 faces. Sources are bounded
to 4096 faces, 16384 vertices, 32768 edges and 16384 derived triangles; entity and
triangle budgets are checked before expensive source validation. Affected faces
must have 3..64 corners and no holes. Unaffected remote faces may retain holes.

Ordinary polygons must remain planar within `2e-7` times local extent. Moving only
one corner of an ordinary quad out of its plane rejects. Explicit-diagonal quads
retain their diagonal and may remain warped if the existing fold validator accepts
their represented triangles. Every original affected triangle must retain a
strictly positive dot product between its old and new normals. This conservative
rule rejects collapsed or inverted triangles and can also reject a movement that
would require changing a concave polygon's triangulation.

Positions are evaluated in f64, then rounded to f32 with residual at most `2e-6`
times the smallest relevant local dimension: absolute distance and incident edge
lengths before and after movement. Coordinate magnitude is bounded to `1e8` times
that dimension. Represented movement must not vanish. Tiny displacements at large
coordinates can therefore reject. The complete source and candidate undergo
topology and spatial-contact validation, including intersections with remote
components. Any rejection leaves the source unchanged.

## Attached fields and named outputs

UV0, optional UV1, corner colors, material, shading, seams and creases remain exactly
attached to existing corners, faces and edges. They are not sampled again in world
space: authored fields deform with the geometry. Stored diagonals, all IDs and
untouched positions remain unchanged.

Face role `faces` contains all incident affected faces with self ancestry. Vertex
role `moved` contains every selected vertex. With output prefix `shape`, document
outputs are `shape.faces` and `shape.vertices.moved`. Consume these named outputs
or semantic count-checked targets; generated numeric IDs remain revision scoped.

Run the [semantic program example](examples/shrink-fatten.jsonl) from the workspace
root. It offsets all four plane vertices, consumes the named moved-vertex output,
then regenerates a signed-distance parameter:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --locked --release -p mesh-cli -- run --reference < docs/examples/shrink-fatten.jsonl
```

Logical planning and publication validation run on CPU. Reference execution is an
explicit diagnostic choice; actual GPU execution constructs the same recipe and
does not silently fall back to reference execution. See
[execution and publication](modeling-foundation.md#execution-and-publication).
