# Authored three-boundary branch surfaces

`branch_surface` joins three existing open boundary loops into one connected
all-quad T/Y transition. It builds shared central seams and two extraordinary
valence-six junction vertices. It does not infer a fit: the caller authors the
central paths and port correspondence. The [example](examples/branch-surface.jsonl)
creates three uncapped tubes pointing in different directions, joins their inner
ports and regenerates the junction height.

The direct operation takes `first`, `second`, `third` edge lists and `params`:

- `anchors`: three world-space points identifying the first vertex of each loop.
- `anchor_tolerance`: positive finite nearest-vertex tolerance; ties reject.
- `junction_paths`: three explicit world-space U-to-V paths.
- `segments`: 1..16 linear collar spans.

All loops must be simple, disjoint, equal-sized, even-length open boundaries of
4..64 edges. Each selected edge has exactly one incident owner face. Loop order
follows that owner's winding, beginning at its explicit anchor; edge-list order
has no effect. Each junction path has exactly N/2+1 points. The three first points
must agree exactly at U and the three last points must agree exactly at V, with
U distinct from V. Path interiors become actual shared mesh vertices and edges.

Port I's central ring traverses path I from U to V, then path (I+1) modulo 3 from
V to U. Each source loop's anchor corresponds to U. Its next N/2 samples follow
path I to V; its remaining samples follow the neighboring path back to U. Linear
interpolation adds `segments-1` intermediate collar rings. Every collar cell is
one explicit-diagonal quad; no caps or Boolean overlaps simulate the junction.
A layout with three outward-facing tubes, U above the branch plane, V below it,
and three radial path interiors forms a useful Y-shaped pair of pants. N=4 uses
one interior sample per path; larger even N allow more authored contour control.

Existing vertices, faces, edges and their attributes remain exact. Each generated
face inherits its source boundary owner material, shading and provenance. It gets
a deterministic unit-square UV0 chart, a matching UV1 chart if its owner has UV1,
and endpoint colors extended along its corresponding rails. Fields are local to
each collar; differing charts or colors across central seams remain discontinuous.
New edges are seams with zero crease. Existing edge seam/crease policies survive.

Source limits are 4096 faces, 16384 vertices, 32768 edges and 16384 derived triangles.
Final budgets are 16384 faces and a conservative 32768-vertex estimate. Finite
controls and original operands must resolve relative to the smallest final
triangle altitude. Invalid quad folds, collapsed rails, mismatched correspondence,
port/seam orientation failures and source/generated geometric intersections reject
atomically. The selected port and central seam incidences are audited as exactly
two opposite edge uses. Other source boundaries may remain open.

Face roles are `faces`, `junction` (the innermost collar span), and
`port.I.faces`. Vertex roles are `vertices.port.I`, `vertices.junction.I`,
`vertices.junction_ends`, and `vertices.inserted`. Edge roles are `edges.port.I`
and `edges.seam.I`. I is 0, 1, or 2 in first/second/third order. Source ports keep
their original IDs. Use named outputs and count-checked targets for continuation.

Selection edits name separate `second` and `third` edge selections. Program edits
take separate count-checked `second` and `third` edge targets, resolved again on
regeneration, and scalar-valued anchors/path coordinates/tolerance. Use discovery
for exact JSON shapes. A subsequent [quad shell](quad-shell.md) can consume the
entire open connected branch component to create a hollow enclosure with quad
walls around the remaining apertures, provided its offset geometry passes audits.

This bounded construction does not automatically resample unequal ports, optimize
junction shape, match derivatives, or repair intersecting guides. Author port
geometry and paths together; unsupported layouts reject rather than moving an
existing boundary or publishing disconnected pieces.
