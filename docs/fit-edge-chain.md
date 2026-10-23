# Fit an existing open edge chain to an authored curve

`fit_edge_chain` preserves mesh connectivity, IDs and attached fields while moving
one existing open chain toward an authored polyline. Direct operations use `edges`,
selection edits use a named edge selection, and construction programs use a
count-checked edge target. Native checkpoints require `fit_edge_chain_v1`.
Discover the complete parameter schema and limits with `describe_operation`.

Supply 2..1024 finite `points` and 2..256 `landmarks` using the existing
`{source, point_index, pinned}` shape. Each source position must match exactly one
selected vertex at represented f32 precision. First and last landmarks must identify
the two chain endpoints, have `pinned: true`, and correspond exactly to the first
and last authored points. Their positions therefore remain unchanged. Interior
landmarks follow the same traversal, have strictly increasing point indices, and
can optionally be pinned. Edge input order and generated IDs do not select the
traversal. Source anchors are revision-scoped; parameterize them when preceding
program steps move the cage.

Each landmark interval samples its authored polyline at equal arclength intervals
in an independent f64 chart. Unpinned landmarks map to their authored points;
interior samples need not coincide with every authored corner. Strength in (0,1]
interpolates simultaneously from source positions toward those targets. Endpoints
remain fixed even at partial strength.

By default only chain vertices move. Optional `deformation` supplies an explicit
neighboring active vertex region containing the entire chain. Direct operations
use `{vertices: [vertex IDs], params: {iterations, tolerance}}`; selection edits
use a vertex selection name for `vertices`. Program edits use
`{vertices: <count-checked vertex Target>, iterations, tolerance}`, where tolerance
supports scalar parameters. The bounded [ARAP solver](arap-deform.md) fixes exterior
vertices and pinned landmarks, imposes chain targets, and solves free region
vertices in one candidate. Each touched component needs noncollinear hard source
and target constraints; a straight chain alone cannot constrain a whole free
component, so retain suitable fixed exterior vertices. No boundary-only intermediate is published or validated.
The region supports triangles and explicit-diagonal quads, at most 4096 selected
vertices, 512 free vertices, and 256 authored targets (all non-pinned chain
vertices; a 256-edge open chain has 257 vertices, including two pinned endpoints). Source limits tighten to
4096 vertices, 8192 edges and 4096 faces when deformation is requested.

Without deformation, the [loop shaping](loop-shaping.md) bounds apply: 2..256
selected edges, 16384 source vertices, 32768 source edges, 4096 faces, and 1..1024
affected faces with 3..64 corners and no holes. Ordinary polygons must remain
planar. Existing normal orientation, quad-fold, complete candidate contact and
represented-precision guards reject invalid edits atomically. Arclength arithmetic
is audited relative to incident edge lengths and meaningful motion, including
conditioning before rounding to f32. There is no remeshing or automatic repair.

Named outputs are `faces`, `vertices.moved`, `vertices.pins`, `edges.chain`, and
`vertices.region` when deformation is supplied. Fields retain their original
corner, edge and face attachment rather than being resampled in world space.

The [runnable example](examples/fit-edge-chain.jsonl) creates a subdivided plane,
fits its two bottom boundary edges with pinned endpoints, and regenerates an
authored midpoint using a scalar parameter:

```sh
cargo run --release -p mesh-cli -- run --reference < docs/examples/fit-edge-chain.jsonl
```
