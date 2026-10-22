# Physical offsets of open boundary chains

`offset_edge_chain` attaches one planar quad strip to an open boundary chain.
Its frontier has the requested physical perpendicular distance from every root
edge. Existing root vertices and faces are reused. Discover its typed contract
with `{"command":"describe_operation","operation":"offset_edge_chain"}`.

Select 1..256 distinct boundary edges forming one connected, consistently wound,
open chain. Each selected edge has exactly one incident face. Incident faces must
have 3..64 corners, no holes, a common plane and consistent normals. Input edge
order is irrelevant. Closed loops use [offset_edge_loop](edge-offset.md).

Positive `distance` extends away from each incident face in direction `t × n`.
Interior corners use physical miters, with displacement-to-distance ratio bounded
by explicit `miter_limit` in `[1,64]`. Endpoint treatment is mandatory:

- `{"kind":"butt"}` offsets endpoints perpendicularly to their terminal edge.
- `{"kind":"tangent_extension","start":0.2,"end":0.4}` additionally extends the
  frontier start backward and end forward along their respective oriented edge
  tangents. Extensions are finite, nonnegative physical distances. Chain orientation
  follows the incident face winding. Root endpoints stay fixed.

The frontier remains open; the operation creates no end caps. The two endpoint
connector edges are published as `edges.ends`. Crossing, collapsing or inverted
strips, unstable miters, source contacts and unsupported topology reject atomically.
Tangent extension may contact nearby unselected geometry and is not an implicit trim.

The source budget is 4096 faces, 16384 vertices, 32768 edges and 16384 derived
triangles, checked before expensive validation. At most 257 vertices and 256 quads
are generated. Targets and uncancelled source/displacement operands are computed
in f64. Final feature scale includes distance, source/frontier edge lengths and
both generated-triangle altitudes. Operand magnitude is bounded by `1e8` times
that scale. Every generated coordinate must represent in f32 within `2e-6` times
that scale. Original and represented targets must retain the requested signed
perpendicular distance and common plane within the same tolerance.

Existing positions, connectivity, IDs and fields are retained. New sides inherit
owner material and shading, with independent unit UV0 charts. UV1 exists on each
side exactly when its owner has it, using the same unit chart. Colors copy the
source edge endpoints onto their parallel frontier endpoints. New edges are seams;
frontier creases copy their source edges. Source seam/crease values remain exact.
New faces store explicit quad diagonals and owner ancestry.

Face roles `sides` and `side_faces` contain generated quads. Edge roles `root`,
`frontier` and `ends` contain the selected roots, parallel frontier and endpoint
connectors. Vertex roles `frontier` and `endpoints` contain all new vertices and
the two new endpoints. Use these named outputs for continuation. Selection edits
consume edges; programs use a count-checked edge target and scalar expressions for
distance, miter limit and endpoint extensions. References are revision scoped;
clients must preserve u64 IDs losslessly.

Run the parameter-regeneration example from the workspace root:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/offset-edge-chain.jsonl
```

[Focused tests](../crates/mesh-model/tests/open_edge_offset.rs) independently check
physical coordinates, area, continuation, attributes and atomic rejections.
See the [agent guide](agent-guide.md) for transaction recovery.

Native programs, history and retained request receipts using this operation
require `boundary_shape_primitives_v1`; the guard also detects use after undo and
branching. See [native persistence](modeling-foundation.md#transactions-history-and-persistence).
