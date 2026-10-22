# Physical-distance boundary edge offsets

`offset_edge_loop` extends one selected closed planar boundary with a connected
quad strip. Its new frontier edges are parallel to the selected edges at the
requested physical `distance`. The sole corner policy is a miter, bounded by the
explicit `miter_limit`; the operation rejects a corner requiring a longer miter.
Optimization is paused.

Discover the current contract with
`{"command":"describe_operation","operation":"offset_edge_loop"}`.
The direct operation takes 3..256 distinct live `edges`, positive finite `distance`
and finite `miter_limit` in `[1,64]`. Each edge must have exactly one incident face.
The selected edges must form one simple connected closed loop; input order and
stored endpoint direction do not affect ordering. Interior loops, open chains,
branching and disconnected selections reject.

## Direction and geometry

Distance is positive and extends away from the existing incident face surface.
For consistently oriented incident faces with unit normal `n`, a boundary edge's
oriented unit tangent `t` offsets in direction `t × n`. At a corner with preceding
and following outward unit directions `a,b`, its displacement is
`distance * (a+b)/(1+dot(a,b))`. The displacement length divided by distance must
not exceed `miter_limit`. No rounded/beveled corner substitution occurs.

For an outer boundary this grows the occupied area. For an aperture boundary
whose incident faces surround the opening, it extends material into the aperture
and shrinks the hole. Individual incident polygons with holes are unsupported;
an aperture bounded by ordinary triangles/quads is supported. An offset cannot
cross or close an aperture, change loop topology or overlap existing geometry.

The loop and all incident face corners must be coplanar within `2e-6` times the
minimum distance and original/new frontier edge length, and incident triangle normals must have consistent orientation.
Each incident face has 3..64 corners and no holes. Each generated strip triangle
must face the original normal. Whole-source and candidate validation checks
triangulation, attributes, topology and spatial contacts, including other mesh
components. Failure leaves the source unchanged.

Sources are bounded to 4096 faces, 16384 vertices, 32768 edges and 16384 derived
triangles. Work budgets precede expensive source validation. At most 256 vertices
and 256 side quads are generated. Targets are computed in f64. Miter source/displacement operands are
bounded to `1e8` times the minimum distance and original/new frontier edge length,
including a final check after aperture shrinkage. Every f64 and represented-f32
edge endpoint offset must have signed outward distance equal to the requested
distance within `2e-6` times that minimum dimension, with the same plane residual. Final
coordinate magnitude must be at most `1e8` times the minimum distance, original
edge length and new frontier edge length; f32 rounding error must be at most
`2e-6` times that dimension. Reversing, unresolved, collapsed and intersecting
miters reject atomically.

## Fields, outputs and editable use

Existing vertex positions, face connectivity, IDs, UV0, optional UV1, corner colors,
material, shading, seam and crease values remain intact. Each new side inherits
its incident face's material, shading and ancestry; it receives an independent
unit UV0 chart and, when the owner has UV1, a matching unit UV1 chart. Its colors
sample the owner's source edge endpoints. Generated edges are seams and frontier
edges inherit their parallel source edge's crease. Source edge metadata remains
exactly as authored. Generated sides have explicit quad diagonals.

Face roles `sides` and `side_faces` contain all generated quads. Edge role `root`
contains selected source edges; `frontier` contains the new terminal loop. Vertex
role `frontier` contains its vertices. With output prefix `offset`, document names
include `offset.sides`, `offset.edges.root`, `offset.edges.frontier` and
`offset.vertices.frontier`. Consume the frontier for a subsequent boundary edit.

Named selection operations consume an edge selection. Program edits use a
count-checked edge `Target`; distance and miter limit accept scalar parameter
expressions. Re-resolve targets during regeneration and use named outputs or
semantic selections instead of generated IDs. References are revision scoped and
clients must preserve u64 IDs losslessly. See the [agent guide](agent-guide.md) and
[program guide](parameterized-modeling.md).

Run [offset-edge-loop.jsonl](examples/offset-edge-loop.jsonl) in a fresh session:

```sh
cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/offset-edge-loop.jsonl
```

The focused [geometry tests](../crates/mesh-model/tests/edge_offset.rs) independently
check positions and areas for square, concave, oblique and aperture boundaries,
metadata transfer, continuation and atomic failure.
