# Explicit face triangulation and triangle-pair quads

`triangulate_faces` publishes the kernel's existing deterministic surface
triangulation for selected faces. `triangles_to_quads` joins explicitly selected,
disjoint pairs of triangles into quads while retaining their original shared edge
as a stored surface diagonal. Neither operation moves vertices, smooths the
surface, interpolates fields, or automatically searches for triangle pairings.
Optimization is paused.

Discover the direct, selection and program inputs through `describe_operation` or
`schema`; the [agent guide](agent-guide.md) explains their different shapes. Direct
model calls are:

```rust,ignore
Operation::TriangulateFaces { faces: Vec<FaceId> }
Operation::TrianglesToQuads { edges: Vec<EdgeId> }
```

Document selection operations and program edits use `{"kind":"triangulate_faces"}`
or `{"kind":"triangles_to_quads"}`; their face or edge targets resolve separately.
Use count-checked semantic queries or named outputs rather than generated IDs.
References and source IDs remain revision scoped; clients must handle u64 values
losslessly.

## Triangulation

Select 1–256 distinct existing faces. Ordinary planar polygons may be concave and
may contain named holes. Explicit bounded warped quads use their stored
`quad_diagonal`; ordinary polygons use the same deterministic triangulation as
inspection and recipe construction. To choose a quad diagonal first, use the
existing `set_quad_diagonal` operation. This operation does not introduce a
separate triangulation heuristic or silently choose a different explicit diagonal.

An already triangular face retains its ID and every field. Other selected faces
are replaced by new triangle IDs, each with provenance back to its selected
parent. Their materials, flat/smooth fields and exact source corner UV0, optional
UV1 and RGBA values are copied without numerical interpolation. Non-affine and
independent neighboring fields remain intact because the represented triangles
are unchanged. Unselected faces and all vertex IDs/positions remain unchanged.

Original polygon boundary edges retain their IDs, seam and crease values. New
logical diagonals have seam `false` and crease `0`. A hole remains an unfilled void
with the same geometric boundary and boundary edge IDs. The resulting triangles
have no per-face hole descriptors; named edge roles `hole.<name>` retain selectable
hole boundaries. The role aggregates boundaries sharing that hole name across
selected source faces.

| Triangulation output | Meaning |
| --- | --- |
| `faces`, `triangles` | All selected-face triangles, including retained existing triangles |
| `edges.diagonals` | New logical triangulation edges |
| `edges.hole.<name>` | Retained boundary edges of selected source holes with this name |

## Explicit triangle pairs

Select 1–256 distinct existing interior edges. Every selected edge must have
exactly two ordinary triangular incident faces, with four distinct boundary
vertices and opposite winding on the shared edge. Pairs must be disjoint in
faces: a triangle cannot participate in two selected pairs. Other logical edges
in the mesh are unaffected.

The two triangles must have the same material and flat/smooth field. Their
optional UV1 and color channels must have matching presence. UV0, UV1 and color
values at both shared endpoints must agree exactly; their unique corner values
may vary freely. The removed shared edge must have seam `false` and crease `0`.
Protected edges, discontinuous charts, missing optional channels and conflicting
materials/shading are rejected rather than blended.

Each pair becomes a new quad with provenance to both source triangle IDs. The
quad always has an explicit stored diagonal, including on planar input. Its
oriented boundary is deterministic and the original shared edge becomes
`QuadDiagonal::ZeroTwo` in that boundary ordering. A different original boundary
ordering or `one_three` source diagonal can therefore become `zero_two` after
conversion while retaining the **same geometric diagonal and triangles**.

Keeping that diagonal preserves both the original piecewise-planar geometry and
the original piecewise-linear corner fields, even when the four corner samples
are non-affine. Retrangulating the result reproduces those exact oriented
triangles and corner values. The operation never tries the alternative diagonal
to make an otherwise invalid pair pass.

Concave planar pairs and bounded warped pairs are supported when their original
diagonal satisfies the existing [explicit quad contract](quad-and-hard-surface-modeling.md).
That contract rejects degenerate, crossed, touching, reversed or ambiguous folds;
triangle normals must have positive cosine strictly greater than `1e-6`. A right
angle fold cannot be represented as a supported quad. The full candidate receives
normal topology, triangulation and intersection validation.

| Pairing output | Meaning |
| --- | --- |
| `faces`, `quads` | Newly joined quads |

The removed shared edge is surface metadata, not a surviving logical edge, so
there is no live edge output for it. Surviving boundary edge IDs and policies are
retained. Both operations also provide the generic `vertices.created` (empty),
`vertices.border` and `edges.boundary` construction roles. Document prefixes and
program step names qualify these roles normally.

## Resource and execution bounds

Both operations check resource bounds before expensive geometric validation:
source meshes may contain at most 4,096 faces, 16,384 vertices, 32,768 logical edges
and 16,384 derived triangles. Every face must satisfy normal ring budgets,
including at most 64 corners per ring and 16 holes. Triangulation preflights result
counts to at most 16,384 faces and 49,152 edges; no new vertices or additional
represented triangles are created. Joining decreases the source face/edge counts.
No f32 placement audit is needed because all represented positions and corner
values are copied exactly.

Topology planning and validation run on CPU; the configured executor evaluates
the explicit construction recipes. An actual GPU execution failure never falls
back to reference execution. Private previews, atomic commit, request replay,
undo/redo and native persistence use the normal
[document transaction rules](modeling-foundation.md#transactions-history-and-persistence).
Rejected selections or failed later commands publish no candidate mesh.

## Runnable program and checks

From the workspace root:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/face-conversion.jsonl
```

The [complete JSONL example](examples/face-conversion.jsonl) creates a plane,
resolves exactly one upward face, triangulates it, then consumes exactly one
`triangulated.edges.diagonals` edge to reconstruct one explicit quad. Changing the
width parameter regenerates the semantic dependencies and gives
`paired.quads` one current face. Every response should report `ok:true`; generated
IDs change on regeneration. Removing `--reference` requests an actual adapter.

Focused tests cover exact triangle/field round trips for both stored diagonals on
planar and warped quads, a concave polygon with a named hole, concave pair joining,
selective identity preservation, independent areas/volume, disjoint pair handling,
protected/incompatible fields, resource/ID exhaustion, previews/replay/history,
parameter regeneration and native reopening. The GPU integration test compares
full returned meshes against explicit reference execution for warped conversions
and hole triangulation, plus an independent hole-area expectation.
