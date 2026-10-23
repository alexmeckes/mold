# Quad-preserving boundary collar resampling

`quad_resample_boundary` changes the actual mouth of one regular quad collar while
retaining its pinned vertices and the complete opposite ring, including identity,
position and attachment to other faces. It replaces the collar with a shared,
conforming all-quad surface. The mouth must be a simple planar loop of 4..64 edges;
the opposite loop may be spatial. Each mouth edge must have exactly one distinct
incident quad, with consistent opposite-ring rails. Mouth vertices cannot attach
to faces outside this collar. The output count must equal the source count or
have an exact 2:1 ratio with an even coarse count of at least four. Both 8→16 and
16→8 are supported. Arbitrary ratios and mouths without a regular immediate collar reject.

The direct `Operation::QuadResampleBoundary` fields are `edges`, `seed`, `pins`,
and `count`. `seed` must be one explicitly pinned mouth vertex. Pins are distinct,
nonempty mouth vertices and cannot exceed the output count. Sampling follows
source winding from the seed. Each pin span receives one edge; remaining edges
are distributed by arc length using largest remainders with deterministic
seed-relative ties. Pins keep their exact IDs and positions. Exact coincident
source samples retain their IDs too. Other mouth vertices are removed, including
unpinned polygon corners if the sampling no longer reaches them; pin every corner
that must remain. The opposite boundary is never sampled or moved.

Unequal counts use the [explicit quad transition](quad-transition-bridge.md)
including a generated fine ring, rather than a triangle zipper or polygon faces
with redundant straight corners. An 8↔16 transition has 28 quads and 16 generated
transition-ring vertices, in addition to any newly sampled mouth vertices. Equal
counts produce one quad per mouth edge without an extra transition ring. Existing
source collar quads can be warped: their explicit stored diagonals define the
source surface, while this operation deliberately reconstructs its interior.

All collar owners require uniform material/shading and all-or-none UV1/colors.
Corner colors must agree at every shared source collar vertex, including the
fixed ring. Source faces outside the collar and their optional fields are retained.
Every reconstructed face owns a unit UV0 chart and, when enabled, a matching UV1
chart. The private mouth sampler also audits interpolation of source UV0/UV1, so
unresolved source-channel cancellation rejects even though final charts are new.
Colors use audited affine sampling. New mouth edge policies preserve each
covered source policy; merging conflicting seam/crease policies rejects and asks
for pins at policy transitions. Opposite edge policies stay unchanged. Other new
edges are seams with zero crease. Every reconstructed face records all replaced
collar faces as provenance. Source and generated topology budgets, geometric
intersection validation, f64 operand/f32 representation and local-feature bounds
match the [bridge contract](quad-transition-bridge.md).

Named face roles are `faces` and `resampled_faces`. Vertex roles include `loop`,
`pins`, `opposite`, `inserted` and `transition`; edge roles are `loop` and `opposite`.
`inserted` includes newly sampled mouth vertices and transition-ring vertices.
Consume `edges.loop` to continue with an attached extrusion or bridge, or shell the
complete connected output. After an increase, the fine mouth retains a regular immediate collar and can
be resampled again, using the generated transition ring as its fixed opposite.
After a decrease, the coarse mouth lacks a regular immediate collar and cannot
be resampled directly; edit the defining program or reconstruct from the
original regular collar instead. Generated references are revision scoped.

Selection edits target mouth edges and name separate `seed` and `pins` vertex
selections. Program edits use separately count-checked vertex targets: exactly one
seed and 1..count pins. All targets resolve again on regeneration. The runnable
[program example](examples/quad-resample-boundary.jsonl) reduces a 16-edge mouth to
eight, continues with an extrusion, and regenerates after changing source radius.
