# Attached boundary spin and screw extrusion

`spin_extrude` extends an existing oriented mesh boundary by sampled rotation about
an explicit world-space axis. Optional signed axial travel makes a screw strip.
This operation attaches new sides to existing faces; it does not construct an
isolated profile or Boolean-union separate parts. Optimization remains paused.

Discover the authoritative direct and selection schemas:

```sh
cargo run --locked --release -p mesh-cli -- run --reference <<'JSONL'
{"command":"describe_operation","operation":"spin_extrude"}
JSONL
```

The direct operation has this shape; the IDs below are illustrative and require a
compatible current mesh:

```json
{"kind":"spin_extrude","parameters":{"edges":[9],"center":[0,-2,0],"axis":[1,0,0],"angle_degrees":90,"axial_distance":0,"segments":4}}
```

Document selection operations omit `edges`; programs use a count-checked edge
`Target`. Resolve semantic selections or named outputs on each regeneration rather
than retaining numeric IDs. References are revision scoped, and clients must
preserve lossless u64 values. See the [agent guide](agent-guide.md),
[program guide](parameterized-modeling.md), and
[straight boundary extrusion](extrusion-primitives.md).

## Boundary and sampling contract

Select 1–1024 distinct edges forming one simple connected chain or closed loop.
Every edge must have exactly one incident face. Source face winding determines
strip orientation and ordering, independently of edge selection order. Branches,
disconnected chains, mixed winding and two-face edges are rejected. A closed solid
has no eligible boundary. Existing source faces and vertices stay in place.

`center` and `axis` must contain finite values; the axis must be nonzero and is
normalized in f64. Rotation follows the right-hand rule around that axis.
`angle_degrees` must be finite, nonzero and within ±1440 degrees. Choose 1–256
segments with at most 45 degrees of rotation per segment. `axial_distance` is a
finite signed distance along the normalized axis, independently of the angle's
sign. At sample fraction `t`, each source endpoint is rotated through
`t * angle_degrees` and translated by `t * axial_distance * normalized_axis`.

Source endpoints within `1e-8 * shortest_selected_edge_length` of the axis are
rejected. Axis pole fans and degenerate collapsed strip edges are unsupported.
Generated sides are explicit quads with stored diagonals, so the sampled surface
is polygonal. Degenerate, crossing or excessively folded quads fail validation.

Zero-travel rotations of 360 degrees or more are rejected. An attached source edge
already has one incident face; adding both the initial and terminal side at a
welded full-turn seam would create three incident faces. Full and multiple turns
with nonzero axial travel retain a separate terminal ring and open frontier.
There is no implicit closure or vertex welding. Small pitch can still cause
self-overlap and is rejected by complete candidate validation.

## Attributes and named outputs

Each new side inherits its incident source face's material and shading. It receives
an independent unit UV0 quad chart, plus a matching UV1 chart when that owner has
UV1. When the owner has corner colors, its two endpoint samples extend unchanged
along the strip. Optional channels follow each owner individually. Each generated
edge is a UV seam; existing source edges retain their exact authored seam and
crease metadata. Crease values transfer to corresponding edges at every new ring.
Generated side provenance names its incident source face. Unrelated faces and
attributes remain intact.

Face roles `sides` and `side_faces` contain all generated sides. Edge role `root`
contains the selected source edges; `top` and `frontier` both identify the terminal
boundary, suitable for a subsequent boundary extrusion. Vertex roles `top` and
`frontier` contain terminal vertices. `ring_1` through `ring_N` contain sampled new
vertices. Document outputs prefix edge and vertex roles, for example
`turned.edges.frontier` and `turned.vertices.ring_2`.

## Precision, work bounds and atomicity

Source bounds are 4096 faces, 16384 vertices, 32768 edges and exactly estimated 16384 derived
triangles; this estimate is checked before source geometry validation. At most
16384 side faces and 65536 new vertices can be generated. Global mesh and spatial
intersection-work bounds still apply.

Rotation and translation use f64 source-relative Rodrigues displacement
`source + (cos(theta)-1)*radial + sin(theta)*tangent + travel*t*axis`, followed by an
explicit represented-f32 audit. This avoids reconstructing a source point by
adding a potentially remote center and cancelling its axial projection.
The audit dimension is the smaller of the shortest selected edge and the minimum
sample displacement over selected endpoints. Endpoint displacement combines the
rotation chord and per-segment axial travel. Coordinates must fit within
`dimension * 1e8`, with rounding error at most `dimension * 2e-6`. Before applying
rotations, every center component and source-minus-center component must also be
within `dimension * 1e8`, conservatively bounding f64 subtraction and axis-projection
conditioning before the f32 audit. A remote center can therefore be rejected even
when it describes the same geometric axis as a nearby center shifted along the
axis; use a nearby representative point on that axis. Tiny sampling steps or
remote coordinates can also be rejected despite finite input values.

The entire candidate is validated for topology, attributes, triangulation and
geometric contacts, including intersections with the source and remote geometry.
Planning does not mutate the source, and document transactions publish all edits
or none. `--reference` explicitly selects CPU diagnostic recipe execution; GPU
execution uses the configured adapter and does not silently fall back to the CPU.

## Runnable JSONL examples

Run [spin-extrude.jsonl](examples/spin-extrude.jsonl) in a fresh session:

```sh
cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/spin-extrude.jsonl
```
