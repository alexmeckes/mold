# Quad editing and hard-surface modeling

This milestone adds bounded loop/ring queries, loop cuts, edge slides, coplanar edge
dissolve, explicit nonplanar quads, circular profile bevels, and effective flat/smooth
shading. These are functional modeling additions. Optimization remains on hold.

## Quad topology tools

Logical quads retain four corner vertices, per-corner UVs, materials, stable face
identity and source ancestry independently of their rendering triangles.

| Tool | Contract |
| --- | --- |
| `edge_ring` query | Follow opposite edges through a quad strip from one seed. Nonquad/holed incident faces reject; boundaries terminate the strip. At most 129 edges. |
| `edge_loop` query | Continue through the unique opposite edge at regular interior valence-four quad vertices. Boundaries, poles and nonquad neighborhoods terminate. At most 128 edges. |
| `edge_bounds` query | Select edges whose axis-aligned endpoint bounds intersect or lie inside the supplied box. Approximate bounds selection, not exact segment/box clipping. |
| `loop_cut` | Split a strictly convex planar quad strip from a single seed at `factor` in `(0,1)`, at most 128 faces. Shared edges get shared new vertices; child faces get fresh IDs and parent ancestry. |
| `edge_slide` | Move the selected edges' endpoint vertices along explicitly supplied adjacent rails at `factor` in `(0,1)`. At most 128 edges and 256 affected faces; affected quads must remain convex and planar. |
| `dissolve_edges` | Merge 1–32 disjoint pairs of coplanar faces across interior edges. Reject seam/crease protection, incompatible material/shading, discontinuous shared-edge UVs, holes and nonsimple unions. |

Loop-cut interpolation follows the seed edge's lower-ID endpoint toward its higher-ID
endpoint. Orientation is propagated through the strip; inconsistent closure rejects.
Source corner UVs are interpolated separately per face, preserving UV discontinuities.
Split descendants of a seam/creased edge inherit its flags. The cut creates face roles
`faces`/`modified_faces`, edge roles `cut_edges`/`split_edges`, and vertex role
`cut_vertices`. Document names use prefixes such as `support.edges.cut_edges`.

The low-level slide operation is `EdgeSlide { edges, rails, factor }`, where each rail
is `[moving_vertex, adjacent_unselected_vertex]`. Rails must cover moving vertices
exactly once. Existing IDs and corner UV values remain; UVs are not automatically
reparameterized to the changed geometry. Direction is supplied by choosing the rail,
not by a negative factor. Named-selection/program slides instead take `direction`,
`min_dot` and `factor`: each moving vertex must have exactly one eligible unselected
neighbor aligned with the normalized direction. Zero/nonfinite directions, invalid
thresholds and ambiguous/missing rails reject. This lets programs regenerate without
persisting temporary vertex IDs.

Dissolve retires both parent faces and publishes a fresh face with both ancestors.
Surviving boundary vertices and corner UV values remain, including collinear corners;
it is not a vertex simplifier. New triangulation can change interpolation inside a
polygon even when boundary UVs are unchanged. Dissolving two coplanar triangles can
produce a quad; dissolving a quad pair can produce an n-gon. It is not automatic
quad remeshing.

## Explicit nonplanar quads

Ordinary polygons retain the planar contract. To opt a four-corner, hole-free face
into a piecewise-planar surface, set `quad_diagonal` to `zero_two` or `one_three`
with `set_quad_diagonal`. The chosen diagonal is stored in the native mesh and
survives GPU reconstruction, affine transforms, undo/redo and save/reopen.

The two triangles must be nondegenerate and consistently oriented, with cosine of
the normal angle greater than `1e-6`. Fold eligibility uses exact dyadic arithmetic
on the represented f32 coordinates; projected boundary and diagonal checks reject
crossings/touches. Numerically ambiguous projection cases may reject. This bounded
contract excludes folds near or beyond 90 degrees. It does not define a bilinear
patch or a subdivision limit surface.

Changing the diagonal explicitly changes the surface of a warped quad. UV0, optional
UV1 and color corner arrays stay attached exactly, but interior interpolation can
change even on a planar quad. Clearing the diagonal is permitted only when the face
passes ordinary planar validation. Legacy topology
operations reject affected explicit-diagonal faces rather than silently changing
their surface definition. Transform, deletion and metadata edits remain available;
quad tools retain their own planar eligibility checks. There is no automatic
triangle-to-quad conversion or all-quad sweep option in this milestone. The later
[face-conversion tools](face-conversion.md) provide explicit, disjoint triangle-pair
joining while retaining the original shared diagonal.

## Broader bevels

`bevel_profile { edges, width, segments }` supports **one convex interior prismatic
edge**, with trivalent endpoints, simple planar incident faces, perpendicular end
caps and matching cross-section directions at both ends. Its interior angle is
bounded to approximately 11–169 degrees. Width is tangent travel along each adjacent
face from the old edge. It must be positive and less than half each incident
cross-section edge length. Segments range from 1 to 16; one segment is a chamfer,
more segments sample a circular fillet.

Positions use affine source-vertex GPU recipes. Ordered f32 recipe arithmetic is
checked against a local f64 arc target with error bounded by `2e-6 * width`;
coordinates beyond `1e8 * width` reject to protect that approximate audit. The
check is an eligibility filter, not an exact numerical certificate. Full returned
geometry still receives spatial/topology validation.

Modified faces retain IDs,
materials and shading, with interpolated boundary UVs. New strips inherit the
lower-ID adjacent face's material/shading and have a continuous unit UV chart.
Their ancestry includes both adjacent faces. Tangent boundaries remain uncreased;
flat adjacent faces or explicit crease attributes can split smoothing.

Protected seam/crease neighborhoods, tapered endpoints, unsuitable end caps and
connected multi-edge profile bevels reject. Existing `bevel` and `bevel_edges`
retain their separate orthogonal single-segment contracts, including shared miters
and three-edge corner patches. The separate [fillet network](mechanical-modeling.md)
now supports complete orthogonal convex trivalent networks with spherical corners.
The [partial fillet extension](angled-modeling.md) adds orthogonal chains/cycles
with planar ends and cylindrical miters; nonorthogonal rounded junctions remain unsupported.

## Shading and export

`set_face_shading` selects `flat` or `smooth`. The engine derives area-weighted
triangle-corner normals. Smooth normals join only through adjacent smooth faces;
flat faces, boundaries and edges with `crease > 0` split smoothing. Crease magnitude
is currently a binary shading barrier, not subdivision sharpness. UV seams alone
do not force a normal split. Authored arbitrary normals are absent. The later [solid tools](solid-modeling.md)
provide bounded Catmull–Clark refinement.

The snapshot viewer uses these normals. OBJ export writes `vn` and indexed
`v/vt/vn` corners, retains ordinary planar polygon faces, and triangulates explicit
quad diagonals and holed faces to preserve their physical surface. OBJ import still
diagnoses and drops authored normals/smoothing metadata; native checkpoints retain
our shading controls and quad surface definitions. An OBJ geometry roundtrip does
not claim to preserve those native editing semantics.

## Programs, validation and evidence

Programs expose parameterized loop-cut/slide factors, bevel width, slide direction,
plus literal shading/diagonal choices and dissolve. `edge_bounds` can resolve a
count-checked seed without persistent IDs. Numeric-ID loop/ring seed queries are
available in direct commands but are forbidden as regeneration dependencies.

The `quad_modeling_v1` capability is required when these tools or metadata occur in
current content, stored programs/bases, history or request receipts, including
abandoned branches. Genuine old checkpoints migrate; legacy defaults serialize
without new fields. Failed operations/regeneration do not publish partial changes.

The enclosure acceptance program combines a support-loop cut and slide, top inset,
cavity extrusion and connected bottom chamfer. Further tests cover a nonorthogonal
rounded edge, explicit warped quad, normal splits and dissolve. All use the existing
CPU planning/validation plus actual GPU recipe construction; no performance or
scaling claim is made.

See verification (`artifacts/quad-enclosure/verification.md`, archived), the
[program](../artifacts/quad-enclosure/enclosure-program.json), and
recorded report (`artifacts/quad-enclosure/report.json`, archived).

## Curved control-cage editing (explicit reprofile)

`curved_loop_cut_reprofile { edge, factor }` and `curved_edge_slide { edges,
rails, factor }` add an explicit curved editing contract. The legacy planar tools
keep their existing behavior. Their semantic selection counterparts take one seed
edge plus `factor`, or selected edges plus `direction`, `min_dot`, and `factor`.
Programs accept parameterized factors and directions with the same count-checked
queries and named output roles as the planar operations.

The cut traverses up to 128 simple quads. Undeclared faces must be strictly convex
and planar; explicit-diagonal faces must satisfy the represented-triangle fold
contract. Each new boundary point is an affine sample of an actual source edge.
Each parent is replaced by two logical quads with `zero_two` diagonals in their
new local corner order. Shared source edges receive shared points; old split
edges' seam and crease values propagate to both descendants. Material, shading,
UV0, optional UV1 and colors use the parent face's actual edge stencil, separately
on each chart. New interior cut edges have default seam/crease values.

**This operation changes the represented interior surface.** A straight cut edge
joins the two boundary samples; it need not follow the old diagonal's crease.
It is neither exact subdivision of the old triangles nor a bilinear surface
sampler. On the example warped quad `(0,0,0), (1,0,0), (1,1,0.6), (0,1,0)` with
`zero_two`, the old surface at `(0.5,0.5)` has height `0.3`; a halfway cut along
the first edge produces a cut-edge midpoint at height `0.15`. The difference is
intentional and tested. The same replacement of interior triangulation also
changes interior attribute interpolation; the boundary corner values are the
preservation guarantee. Repeated cuts can construct support loops on an already
curved control cage before a further finite subdivision pass.

The slide moves the endpoints of 1–128 selected edges along explicit adjacent
unselected rails, covering every moving vertex once. All incident faces (at most
256) must be eligible simple quads. Declared diagonals remain; formerly planar
quads receive `zero_two` so that rail movement can warp them. UV0/UV1/colors remain
attached to their original corners, and topology, IDs and seam/crease metadata
remain. Slide is an explicit deformation, not projection onto an old surface.

Both tools validate the resulting explicit diagonals with the exact represented-f32
fold predicate (normal cosine strictly greater than `1e-6`) and projected-boundary
checks. Child triangles must have positive orientation against both actual source
triangles; slides additionally compare every affected triangle's original and moved
normal. Final complete mesh validation checks neighboring geometry and rejects
intersections. Nonfinite/out-of-range factors, ambiguous traversal/rails, collapse,
inversion, folds outside the bound and full-validation failures reject atomically.

Native content requires `curved_quad_editing_v1`, including uses in stored programs,
history, and deduplication receipts. Genuine previous checkpoints migrate; removing
the capability from a document containing these operations rejects. The operation
schema and CLI capabilities publish both new names.

The executable test fixture is
[`support-program.json`](../artifacts/curved-quad-editing/support-program.json).
It expects the four-corner example base above (the document test supplies optional
UV1/colors and a protected boundary), performs a cut, semantic slide and transverse
support cut, then tests parameter regeneration, rollback and native reopen. See
`mesh-model/tests/quad_edit.rs` and `mesh-document/tests/quad_modeling.rs` for the
independent stencil, interior height, attributes, topology and migration checks.

Basic `inset` and `extrude` now accept planar explicit-diagonal caps while retaining
the stored diagonal. Warped quads still reject on those paths; other legacy
topology-tool restrictions are unchanged. See [core primitive composition](core-primitive-composition.md).
