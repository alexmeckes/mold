# Unequal-count all-quad bridges

`quad_transition_bridge` attaches two existing open boundary loops using a bounded
2:1 transition. Both complete endpoint vertex loops, source faces, source corner
fields, and existing edge policies remain unchanged. It does not resample or drop
endpoint vertices. The smaller loop must have an even count from 4 through 32;
the larger loop has twice that count, at most 64. Other ratios reject.

The direct `Operation::QuadTransitionBridge` fields are `first`, `second`,
`first_anchor`, `second_anchor`, and `anchor_tolerance`. Anchors are finite world
positions, each uniquely nearest to a boundary vertex within the positive finite
tolerance. The loops must be simple, closed, disjoint, oriented open boundaries.
The first source winding determines correspondence; the second source winding is
reversed while retaining its anchor. Caller-selected anchors set the pole phase.
Bad correspondence, folded quads, intersections and collapsed features reject.

For each two coarse edges and four fine edges, the explicit transition template
has three quads. A generated fine ring separates this template from the real fine
endpoint using ordinary quads. Its rail fraction is 1/2, except indices `4k+2`
which use 5/8, measured from the coarse side toward the fine side. These unequal
fractions keep four real quad corners on straight polyline profiles; a straight or
collapsed corner rejects. There are `7n/2` new quads and `2n` new vertices for a
coarse count `n`: 28 quads and 16 vertices for 8↔16. Coarse odd vertices carry the
increased-valence poles; generated fine-ring indices `4k+2` carry the
reduced-valence poles. Topological valence also depends on the existing endpoint
surface. This is a sampled construction, without derivative matching.

All incident boundary owners must share material and shading. UV1 and corner colors
must each be present on every owner or absent on every owner. Shared source
vertices must have identical colors across all owner corners, including corners
away from the selected boundary. Conflicting metadata or color seams reject rather
than choose an arbitrary parent. Source UV0/UV1 charts stay unchanged. Every new
quad gets an explicit unit square UV0 chart and, if enabled, a matching UV1 chart;
new edges are seams with zero crease, and existing edge policies are retained.
New colors interpolate the source endpoint colors with the same geometric weights,
with finite, channel-relative precision and cancellation audits. Every new face
records all boundary owner faces as provenance.

Source budgets are at most 4,096 faces, 16,384 vertices, 32,768 edges and 16,384
triangulation triangles. Output budgets are checked before source spatial
validation, with at most 16,384 faces and 65,536 vertices. Source operands, final
edge lengths, triangle altitudes, generated f64 targets and their f32 placement
are audited against the actual smallest feature. Planning validates a private
candidate atomically before producing a recipe.

Named face roles are `faces` and `bridge`. Vertex roles are `first`, `second`,
`inserted`, `transition`, `coarse_poles`, and `fine_poles`; edge roles are `first`
and `second`. Document outputs prefix the vertex and edge roles with `vertices.`
and `edges.`. References are revision scoped. Consume count-checked outputs rather
than generated numeric IDs.

Selection edits target the first edge selection and name `second` as a separate
edge selection. Program edits target the first edges and use a separately
count-checked edge `Target` in `second`; anchor coordinates accept `Scalar` values.
Both selections resolve again during parameter regeneration. The runnable
[program example](examples/quad-transition-bridge.jsonl) bridges a resampled 8-edge
mouth to a 16-edge socket and regenerates after changing both source radii.
The connected all-quad surface can be extruded or shelled using complete current
component selections; this operation does not close remaining open ends.

See [flexible quad connections](flexible-quad-connections.md) for generated
three-to-five-spoke fills and bridges supporting additional same-parity ratios.
