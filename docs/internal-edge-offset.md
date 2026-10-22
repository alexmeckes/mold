# Internal physical support loops

`offset_internal_edge_loop` splits a selected side of one existing internal edge
loop into a parallel support loop and an attached quad strip. The positive
physical `distance` points into the explicitly selected side faces. Existing
vertex positions and the surface boundary remain fixed; occupied area is
preserved. Optimization is paused.

Discover the current contract with
`{"command":"describe_operation","operation":"offset_internal_edge_loop"}`.
The direct operation takes `edges`, `side_faces`, `distance` and `miter_limit`.
Selections supply two independently resolved targets: the primary edge selection
and a named side-face selection. Programs use an edge `Target` and a separately
count-checked face `side_faces` target. Both are resolved during regeneration.

## Supported collar

Select 3..256 distinct edges forming one simple connected closed internal loop.
Every edge has exactly two oppositely oriented incident faces, exactly one of
which is selected in `side_faces`. Supply exactly one distinct selected face per
edge. Selected faces must be ordinary planar unholed quads forming a conforming
collar with a simple opposite loop. Every shared collar rail joins an original
loop vertex to its opposite vertex and has exactly two selected incident faces.
The unselected opposite side of the original loop can contain other polygon
layouts, provided the complete source remains valid.

For oriented selected-face normal `n` and loop tangent `t`, the offset direction
is `n × t`. At each corner, preceding and following unit offset directions `a,b`
produce displacement `distance * (a+b)/(1+dot(a,b))`. Its length divided by
`distance` must not exceed explicit `miter_limit` in `[1,64]`. Distance must be
positive and finite. There is one miter corner policy.

The physical miter must lie strictly inside the existing collar rail. A skew
collar whose rails miss those miter positions is unsupported. Each selected quad
becomes two quads: an attached strip next to the original loop and a remainder
next to the opposite loop. Rails split at shared vertices, keeping neighboring
quads conforming. An offset cannot reach or cross the opposite loop. Open chains,
branching or disconnected loops, boundary edges, inconsistent side faces,
warped/explicit-diagonal quads, collapsed or reversed loops, and spatial overlaps
reject atomically. Use [boundary offsets](edge-offset.md) to extend a boundary
with additional surface area.

## Precision and budgets

Work budgets precede expensive source validation. Source plus candidate is bounded
to 4096 faces, 16384 vertices, 32768 edges and 16384 derived triangles. For `N`
selected edges, construction creates `N` vertices and `2N` replacement quads,
removing `N` source quads: net `N` additional faces and `2N` additional edges.

Targets are computed in f64. The final feature dimension is the minimum of
`distance`, original loop edge lengths, new loop edge lengths and remaining
collar rail lengths. Selected-face planarity and f64/represented-f32 physical
distance, plane and rail residuals are bounded to `2e-6` times that dimension.
Source and displacement operands, including before cancellation, and represented
coordinates are bounded to `1e8` times the final feature. f32 conversion error is
at most `2e-6` times the feature. These bounds are rechecked after the final loop
and collar remainder dimensions are known. Whole-source and candidate validation
check topology, fields, triangulation and spatial contacts; every replacement
triangle must face the original selected-face normal. Failure changes no source
state.

## Attributes and named outputs

Replacement faces inherit the source material, shading and face provenance. New
UV0, independently authored optional UV1, and color corners linearly sample each
source face's rail endpoint values at the new point. Original corners retain
exact values, and adjacent source seams remain independently sampled. These are
corner-sample semantics: retriangulation can change a piecewise-affine interior
field. No UV1 channel is created where the source face lacks one.

All original vertex positions and unselected face data remain unchanged.
Surviving edge IDs and seam/crease policies remain unchanged; both split rail
segments inherit the source rail's seam and crease. New parallel support edges
have crease zero and are unseamed.

Face roles `strip` and `modified` contain attached strips and remaining collar
quads, respectively. Edge role `root` contains original selected loop edges;
`loop` contains the newly created parallel loop. Vertex role `loop` contains its
vertices. With output prefix `support`, document names include `support.strip`,
`support.modified`, `support.edges.loop` and `support.vertices.loop`. Continue an
offset with `support.edges.loop` and `support.modified` as the two targets.

Consume named outputs or count-checked semantic selections; generated IDs are
revision scoped and clients must handle u64 IDs losslessly. See the
[agent guide](agent-guide.md) and [program guide](parameterized-modeling.md).

Run the [editable example](examples/offset-internal-edge-loop.jsonl):

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/offset-internal-edge-loop.jsonl
```

It creates a size-four plane, insets its sole face by one unit, then splits the
outer collar at distance 0.25 from the inset loop. The new loop lies at x/y
`±1.25`, the surface area remains 16, and parameter regeneration changes the
distance to 0.5. Both targets require exactly four elements.

The [focused geometry tests](../crates/mesh-model/tests/internal_edge_offset.rs)
check independent coordinates and area, both explicit sides, continuation,
oblique/reversed surfaces, attributes, edge policies, precision and atomic
rejection.
