# Physical support loops on faceted collars

`offset_surface_edge_loop` cuts a parallel support loop into an explicitly selected
side of an internal loop on a bounded faceted surface. It unfolds each source
quad's represented triangles and measures `distance` in that development. The
operation partitions those same triangles, preserving the represented source
surface and its boundary within the documented precision. Optimization is paused.

Discover `{"command":"describe_operation","operation":"offset_surface_edge_loop"}`.
The direct operation takes `edges`, `side_faces`, positive finite `distance` and
`miter_limit` in `[1,64]`. Selection edits take a separately named side-face
selection. Programs take a separately count-checked face `side_faces` target;
both targets resolve again during regeneration.

## Physical distance and supported geometry

Supply 3..256 distinct edges forming one simple connected closed internal loop,
with exactly one distinct selected quad per edge. Each root edge must have two
oppositely oriented incident faces. Selected side faces form one conforming
unholed quad collar with a simple opposite boundary; each root-to-opposite rail
has exactly two selected incident faces. Ordinary planar quads and explicit
`zero_two` / `one_three` warped quads are supported, subject to the existing
[stored quad diagonal contract](quad-and-hard-surface-modeling.md). The other side of the root
loop can have another valid polygon layout.

For each selected quad, its root edge is the x axis of a development. The two
source triangles are rigidly unfolded around their shared diagonal, retaining
all their edge lengths and orientation. The new support line is `y = distance`.
Thus distance means signed perpendicular distance to the root edge's supporting
line in this particular development. Every new support segment, including the
part across the second triangle, satisfies that distance. This is an intrinsic
physical measurement on the source facets, rather than a common rail fraction.
It is not an arbitrary-surface shortest-geodesic or smooth limit-surface offset.

The parallel must intersect both rails and the source diagonal strictly inside
their lengths. Both opposite vertices must be beyond the parallel. Neighboring
quad developments must produce the same intersection on their shared rail within
final feature precision. This compatibility condition rejects many skewed or
arbitrarily warped collars; the operation does not move existing rails or join
incompatible hits with an extra transition. Compatible faceted cylinders and
explicitly warped collars are covered by independent tests. Different rail
lengths are allowed and generally produce different split fractions.

There is one miter policy: intersections remain on the existing rails. At every
root corner, the physical length along the rail from its root to the new point,
divided by `distance`, must not exceed `miter_limit`. The two incident developments
must agree on that point. This is a bounded miter construction; there are no round
or bevel corner alternatives. Boundary edges, open/disconnected/branched loops,
wrong sides, incompatible rail hits, ambiguous folds, collapsed remainders and
invalid source or candidate contacts reject atomically.

## Triangle partitions and continuation

Each source quad's two triangles are individually clipped by the parallel. Each
source triangle becomes one triangle and one planar quad, producing four logical
faces per selected quad: two in `strip`, next to the root, and two in `modified`,
next to the opposite boundary. Both parts of the original stored diagonal become
explicit logical edges. Children have no stored quad diagonal; their ordinary
planarity follows their containing source triangle. Parent-face provenance records
the source quad on every child. Unselected faces retain their diagonal metadata.

These partitions preserve the existing piecewise planar shape, including the
crease across a warped quad's represented diagonal. They are mixed triangle/quad
topology. A quad-only shell, quad loop cut, or second invocation on `modified`
therefore cannot be assumed to accept them. Use a complete-component
[variable shell](variable-shell.md) for a housing wall; a focused test cuts a
faceted cylindrical sheet and shells the resulting mixed surface into a closed
oriented mesh. Use [internal planar offsets](internal-edge-offset.md) when its
stricter coplanar collar contract applies and two quad children are required.

## Precision, resources and attributes

Bounds precede whole-source validation: source plus candidate is at most 4096
faces, 16384 vertices, 32768 edges and 16384 derived triangles. With `N` root
edges, the net additions are `2N` vertices, `3N` faces, `5N` edges and `4N` derived
triangles. The new loop has `2N` edges and vertices because it crosses each source
diagonal as well as each shared rail.

Construction uses f64. The final feature dimension includes `distance`, root
edge lengths, both new loop segments in every quad, both parts of intersected
rails/diagonals, and triangle altitudes in each partition. Original selected
coordinates before interpolation, developed coordinates and represented positions
are bounded to `1e8` times that feature. f32 placement error, agreement between
neighboring rail hits, source-edge/triangle residuals and physical distance
residuals are bounded to `2e-6` times the feature. Represented distance is audited
using the containing triangle's isometry, including on the second unfolded facet.
Every child triangle retains source orientation, followed by whole-candidate
validation. Planning does not mutate its input.

UV0, independently authored optional UV1, and colors use the containing source
triangle's affine corner field. Original corners retain their values. Source
seams remain independently sampled per face; missing optional fields remain
absent. Material and shading inherit from the parent quad. Because every child
stays inside one source triangle, its affine interior field is preserved within
f32 precision. Channel conversion is bounded to `2e-6 * max(1, channel magnitude)`.
Original vertices and unselected face data remain unchanged. Surviving edge
policies remain unchanged; split rail pieces inherit the old rail's seam/crease.
New support and source-diagonal edges are unseamed with crease zero.

## Named roles and runnable example

Face roles are `strip` and `modified`. Edge roles are `root`, `loop`, and
`source_diagonals`; the latter contains both fragments of each source diagonal.
Vertex role `loop` includes both rail and diagonal intersections. For output
prefix `support`, consume `support.strip`, `support.modified`,
`support.edges.loop`, `support.edges.source_diagonals`, and
`support.vertices.loop`. Generated IDs are revision scoped; clients must preserve
u64 values losslessly. See the [agent guide](agent-guide.md).

Run the [editable housing-collar example](examples/surface-support-loop.jsonl):

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/surface-support-loop.jsonl
```

It constructs an open 16-sided cylindrical forearm sheet with an internal ring at
x = -2, selects the adjacent collar x = [-3,-2], and cuts at distance 0.25 toward
x = -3. The new support loop has 32 edges at x = -2.25, including facet-diagonal
crossings. Parameter regeneration changes its distance to 0.35 and moves it to
x = -2.35. Primary and secondary targets each require exactly 16 source elements.
The [focused geometry tests](../crates/mesh-model/tests/surface_support_loop.rs)
cover independent planar and unfolded warped distances, source surface area,
nonuniform rails, attributes, shell continuation, precision and atomic failures.
