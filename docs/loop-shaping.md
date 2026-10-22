# Circularize and space simple edge loops

`circularize_loop` reshapes a selected closed edge loop onto an explicit circle or
ellipse. `space_loop` redistributes selected loop or chain vertices along the
original source polyline, retaining explicit pins. Both change positions in one
atomic operation; polygon connectivity, IDs and all attached attributes remain
unchanged. Optimization is paused.

Discover the current inputs with:

```json
{"command":"describe_operation","operation":"circularize_loop"}
{"command":"describe_operation","operation":"space_loop"}
```

The direct operations take distinct live `edges`. Their induced graph must be one
connected, simple, unbranched loop or open chain. Edge input order and stored edge
endpoint direction do not affect the result. Circularization requires a closed
loop of 3..256 edges. Spacing accepts 2..256 edges, with at least three edges for a
closed loop. Operations do not infer neighboring loops or grow the selection.

## Circularization frame and blending

`circularize_loop` takes `center`, `normal`, `axis`, `radii` and `strength`. Frame
coordinates must be finite. Normal and axis must be nonzero and perpendicular:
the absolute dot product of their normalized directions must be at most `1e-6`.
The frame is normalized and tiny accepted perpendicularity error is removed.
`axis` defines the first ellipse axis; `normal × axis` defines its second axis.
Both radii must be positive and finite; equal radii define a circle.

For a source position `p`, let `u` and `v` be those orthonormal axes, `c` the center,
and `a,b` the radii. Define `x = dot(p-c,u)/a`, `y = dot(p-c,v)/b` and
`r = sqrt(x*x+y*y)`. The target is `c + a*u*x/r + b*v*y/r`.
A source vertex projecting exactly to the center rejects because its radial
direction is undefined. The operation retains each projected ellipse direction;
it does not replace the loop's angular distribution with equally spaced angles.
The target lies in the requested plane, so full strength removes source offsets
along its normal.

Both operations require finite `strength` in `(0,1]`, and evaluate simultaneously
from the unmodified source as `source + strength * (target-source)`. At partial
strength a circularized vertex generally lies between its source and ellipse.

## Arc spacing and pins

The direct `space_loop` input takes an explicit `pins` array of distinct selected
path vertex IDs. Open-chain endpoints are always implicit pins. Closed loops
require at least one explicit pin; it fixes the phase of the redistribution.
There may be at most 256 explicit pins. Every supplied pin must belong to the
selected graph; pins elsewhere on the mesh reject.

Each consecutive pin pair bounds an independent interval of the source path.
For `n` source edges of total source arc length `L` between those pins, its interior
vertex `i` is sampled at source arc length `i*L/n`, interpolating within the original
source edge containing that distance. Loop intervals wrap through the closing
edge. Pins retain their source position exactly, including at partial strength.
A single loop pin defines one interval around the whole loop.

Arc samples may shortcut bends when the result reconnects consecutive vertices;
resulting straight edge lengths can differ from one another. The operation spaces
samples on the original polyline; it does not straighten the path or solve for
equal final Euclidean edge lengths. Degenerate or intersecting candidates reject.

Named selection operations consume an edge selection. Spacing can additionally
name a vertex selection in `pins`; omitting it supplies no explicit pins and is
valid for chains. Program edits use a count-checked edge `Target`; optional spacing
pins use a separate count-checked vertex `Target` and are resolved again during
regeneration. Circularization frame coordinates, radii and strength, and spacing
strength, support scalar parameter expressions in programs. Use named outputs or
semantic queries; references and numeric IDs remain revision scoped and require
lossless u64 handling.

## Geometry, fields and outputs

Sources are bounded to 4096 faces, 16384 vertices, 32768 edges and 16384 derived
triangles. Entity and triangle budgets precede expensive source validation. The
selected graph may affect 1..1024 faces, each with 3..64 corners and no holes.
Ordinary polygons must remain planar within `2e-7` times local extent. Explicit
quad diagonals are retained, including on warped quads accepted by the existing
fold validator. Every old affected triangle must retain a strictly positive dot
product between its old and new normals. This conservative constraint can reject
moves requiring a new polygon triangulation.

Targets are calculated in f64, then rounded to f32 within `2e-6` times the minimum
local dimension: intended travel and all incident old/new edge lengths. Coordinate
magnitude must be at most `1e8` times that dimension. Motion below `1e-12` times the
minimum incident edge length is treated as arithmetic noise; an otherwise requested
movement that rounds back to the source rejects. Circularization also bounds the
largest absolute frame-center coordinate, radius and source-minus-center coordinate
to `1e8` times that same local dimension, preventing cancellation from a remote
ellipse frame from producing an inaccurate local target. It additionally bounds
`max(radii) * max(abs(source-center)) / min(radii) / r` by that same amount,
where `r` is the normalized ellipse-direction length defined above. This accounts
for error amplification near the normal axis and on highly anisotropic ellipses.
This conditioning audit uses incident edge length before treating tiny computed motion as arithmetic noise;
a computed no-op cannot bypass it. Already-shaped input with a well-conditioned
frame can succeed with an empty moved role. Source and full candidate topology and spatial contacts
are checked, so contacts with remote components also reject atomically.

UV0, optional UV1, corner colors, material, shading, seam, crease and stored diagonal
values remain exactly attached to existing corners, faces and edges. These fields
deform with the mesh and are not sampled again in world space. Untouched positions
remain unchanged and no entities are created.

Both operations publish face role `faces` for all incident faces, with self ancestry;
vertex role `moved` contains only vertices whose represented positions changed;
edge role `loop` contains the selected edges, including for an open chain.
Spacing additionally publishes vertex role `pins`, including implicit chain
endpoints. With output prefix `shape`, document names include `shape.faces`,
`shape.vertices.moved`, `shape.edges.loop` and, for spacing, `shape.vertices.pins`.

The focused [geometry tests](../crates/mesh-model/tests/loop_shaping.rs) use analytic
ellipse targets and independently calculated arc samples, exercise pins and input
order, and check attribute preservation and atomic rejection. See the
[agent guide](agent-guide.md) for transaction previews and recovery and the
[program guide](parameterized-modeling.md) for count-checked dependencies.

## Runnable JSONL examples

Run [circularize-loop.jsonl](examples/circularize-loop.jsonl) in a fresh session:

```sh
cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/circularize-loop.jsonl
```

Run [space-loop.jsonl](examples/space-loop.jsonl) in a fresh session:

```sh
cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/space-loop.jsonl
```
