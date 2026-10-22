# Selective shape-preserving face subdivision

`subdivide_faces` adds topology to selected ordinary planar triangles and convex
quads without smoothing or moving existing vertices. `segments` is the number of
**equal edge intervals**, between 2 and 32 inclusive. A triangle becomes
`segments²` triangles; a quad becomes `segments²` quads. This operation is separate
from [Catmull–Clark refinement](solid-modeling.md), which changes the surface shape.
Optimization is paused.

The direct model operation is
`Operation::SubdivideFaces { faces: Vec<FaceId>, segments: u32 }`. Document
`SelectionOperation::SubdivideFaces` and program `Edit::SubdivideFaces` resolve a
face selection and take only `segments`. Use named outputs or count-checked
semantic program targets rather than persisting generated IDs. Fetch the current
contract with `{"command":"describe_operation","operation":"subdivide_faces"}`.

Selected faces must have three or four corners, no holes, no explicit quad
diagonal, and strictly positive turns. Concave or warped selected quads are
rejected. Planarity is audited in f64 with maximum plane distance at most
`2e-7 × longest boundary edge`. The operation does not approximate a warped quad
with a smooth or bilinear surface. It rejects an affected unselected neighbor
with an explicit quad diagonal as well, since converting that face into a larger
ordinary polygon would lose its triangulated-surface contract.

Triangles use a regular barycentric grid. Quads use a bilinear grid in their
original corner order, with weights `[(1-u)(1-v), u(1-v), uv, (1-u)v]`. These
weights preserve the planar polygonal region. Every shared selected edge is
sampled once and reused by every incident face, including mixed triangle/quad
selections. Each unselected incident face keeps its ID and receives the same
samples in its boundary rings. Outer and hole rings retain their winding, names
and ordering. Neighbor interiors are not subdivided. This avoids T junctions
without expanding the selection to an entire connected component.

## Attributes and identity

Generated corners interpolate UV0, optional UV1 and RGBA colors within their own
source face. Triangle interpolation is barycentric; quad interpolation is
**bilinear**, including non-affine source fields. Thus a quad field can differ
from interpolation over the source polygon's chosen triangulation. For example,
a scalar corner field `[0, 0, 1, 0]` has value `1/4` at the bilinear center.
Neighbor boundary samples interpolate linearly between that neighbor's original
corner values. Retriangulating a conformed neighbor may change a non-affine
interior field; boundary and retained corner samples are the contract, not full
interior-field equivalence. Adjacent charts are never averaged together. Optional channels
remain absent on descendants of faces that did not have them.

Children retain source material and flat/smooth shading. Existing vertex positions
and unaffected faces, edge IDs and fields survive unchanged. A selected parent is
replaced by fresh child face IDs; its provenance maps every child back to that
parent. Conformed neighbors retain self provenance. Descendants of split source
edges retain the source seam and crease. Fresh interior grid edges have seam
`false` and crease `0`; this operation adds no crease decay or smoothing.

| Output role | Meaning |
| --- | --- |
| `faces` | All selected-face children |
| `conformed` | Retained-ID unselected faces whose boundary gained samples |
| `vertices.inserted` | Shared edge samples and selected-face interior samples |
| `edges.descendants` | Pieces replacing split source edges |
| `edges.interior` | New edges inside selected source faces |

The generic construction roles `vertices.created`, `vertices.border` and
`edges.boundary` are also available. Roles can be empty. Document outputs use the
operation's `output_prefix`; a program uses its step name.

## Bounds, execution and recovery

Inputs are bounded before geometric validation: 1–256 distinct existing selected
faces, 2–32 edge intervals, at most 4,096 source faces, 16,384 source vertices,
32,768 source edges and 16,384 source derived triangles. Results are bounded to
8,192 faces, 32,768 vertices and 32,768 derived triangles. Each conformed ring
must remain within 64 corners; a neighbor with several split edges can therefore
reject a request that succeeds when all of its faces are selected.

New positions are computed in f64 and converted to f32 only when their conversion
error is at most `2e-6` times the local interval dimension. Edge samples use edge
length divided by `segments`; interior samples use the minimum adjacent-corner
altitude divided by `segments`. Large coordinate offsets or thin features can
fail this relative precision audit. Both the source and the full candidate pass
normal topology, triangulation and intersection validation. Failures leave the
published document unchanged, including failures in a later command of a
transaction.

Topology planning and validation run on CPU. The configured executor constructs
explicit position/corner recipes; GPU execution has no implicit reference
fallback. Use `prepare` to inspect a private candidate, `commit` to publish it, or
`discard` to release it. The normal [revision, replay and recovery rules](agent-guide.md#revisions-previews-and-recovery)
apply.

## Runnable program

Run from the workspace root:

```sh
cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/face-subdivision.jsonl
```

The [complete JSONL example](examples/face-subdivision.jsonl) makes a box, selects
exactly one upward face through a count-checked normal query, and subdivides it
into nine quads. The other four adjacent faces gain shared edge samples; the
opposite face keeps its original boundary. The result has 14 polygon faces. It
then changes the width parameter and regenerates through the same semantic
query. `grid.faces` resolves to nine current descendants after each generation;
generated IDs change. Every response should report `ok:true`. Removing
`--reference` requests an actual GPU adapter.
