# Vertex slide on explicit edge rails

`vertex_slide` moves selected vertices toward adjacent unselected vertices along
existing source edges. All incident faces move together in one atomic operation;
vertex, edge and face IDs and polygon connectivity remain unchanged. This is a
bounded geometric slide without endpoint welding.

Discover its current direct and selection schemas with:

```json
{"command":"describe_operation","operation":"vertex_slide"}
```

The direct model input has `vertices`, `rails` and `factor`. Every rail is an ordered
`[moving_vertex, adjacent_unselected_target]` pair. Rails must cover every distinct
selected vertex exactly once, and each pair must already be an edge of the source
mesh. A target cannot itself be selected. The finite factor lies strictly between
zero and one. Each selected vertex is evaluated simultaneously from the original
source positions as `source + factor * (target - source)`.

Named selection operations instead take `direction`, `min_dot` and `factor`.
The direction must be finite and nonzero; `min_dot` lies in `[0,1]`. At each selected
vertex, the resolver considers edges to unselected neighbors and requires exactly
one whose normalized direction has dot product at least `min_dot` with the requested
normalized direction. Missing or ambiguous rails reject the whole operation.
Programs allow scalar expressions in `factor` and the three direction coordinates,
and resolve the count-checked vertex target and all rails again on regeneration.

## Geometry and precision bounds

Select 1..256 distinct live vertices affecting at most 1024 faces. Sources are
bounded to 4096 faces, 16384 vertices, 32768 edges and 16384 derived triangles.
Entity and derived-triangle budgets are checked before expensive geometric
validation. No output entities are added.

Affected faces must have 3..64 corners and no holes. Ordinary planar triangles and
simple polygons are supported; ordinary polygons must remain planar within `2e-7`
times their local extent. A slide cannot silently turn an ordinary polygon into a
warped quad. Affected quads with an explicit stored diagonal are supported, including
warped quads: the diagonal remains unchanged and the existing fold validator must
still accept its two represented triangles. Every original affected triangle must
retain a strictly positive dot product between its old and new normals. This
conservative rule rejects inverted or collapsed triangles and can reject a move
that would require changing a concave polygon's triangulation.

Targets are calculated in f64 and rounded to f32 only within `2e-6` times the
smallest relevant local dimension: distance traveled, remaining rail length, and
incident edge lengths before and after the move. Coordinate magnitude is bounded
to `1e8` times that dimension. Rounded motion must remain distinct from both the
source position and the target endpoint. Tiny moves at large coordinate offsets
can therefore reject. Source and complete candidate topology and spatial contacts
are validated; intersection with any remote mesh component fails atomically.
Unselected remote faces may retain holes or explicit diagonals.

## Attached fields and output roles

UV0, optional UV1, corner colors, material, shading, seam and crease values remain
exactly attached to their existing corners, faces and edges. Channels are not
resampled at the moved positions. Textures and color fields therefore deform with
the geometry; the contract preserves authored samples, not a world-space field.
Explicit quad diagonals also remain unchanged. Untouched positions and all IDs
remain unchanged.

The separate `set_quad_diagonal` operation also retains exact authored corner
arrays, including UV1 and colors, when a diagonal is set or cleared. That explicit
representation choice can change interior interpolation; clearing a warped quad
rejects. The [armor-panel workflow](armor-panel.md) reauthors planar UV0/UV1 before
clearing its diagonals so that field replacement is intentional.

`faces` names all affected faces, each with self ancestry. Vertex role `moved`
names the selected vertices, and edge role `rails` names their source edges.
With output prefix `slide`, document names are `slide.faces`,
`slide.vertices.moved` and `slide.edges.rails`. References remain revision scoped;
use named outputs and count-checked targets instead of persisting generated IDs.

Run the [semantic program example](examples/vertex-slide.jsonl) from the workspace
root:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --locked --release -p mesh-cli -- run --reference < docs/examples/vertex-slide.jsonl
```

It slides the two left boundary vertices of a square along their rightward edge
rails, then regenerates the factor parameter. See the [agent guide](agent-guide.md)
for atomic previews, replay, revision guards and native checkpoints. Actual GPU
execution constructs the recipe; logical planning and publication validation
remain on CPU, with no implicit reference fallback.
