# Connected curved surface wireframe struts

`surface_wireframe` replaces one complete connected **faceted developable surface**
with a single closed protective grille. One aperture remains per original polygon.
Shared source edges and four-way grid vertices become genuinely shared manifold
junctions. Cylindrical quad grids with unequal facet sizes and row spacings are
supported; the operation uses the existing polygonal sampling of the surface.

The supported first scope is intentionally bounded. Each source face must be an
ordinary planar strictly convex polygon with 3–64 corners, without holes or a
stored quad diagonal. At any vertex, incident face normals must form at most two
distinct directions, separated by at most 90 degrees. This admits connected bent
quad strips and multirow cylindrical grids. Doubly curved vertex fans, trihedral
corners, warped source quads, concave faces and arbitrary curved cages reject.
The existing [planar wireframe](wireframe.md) retains its established contract.

## Width, shape and thickness

`width` is measured **in each original source facet plane at the mid-surface**.
A shared source edge contributes `width/2` from each incident facet; a boundary
edge contributes the full width inward. This is a surface distance across a bent
bar, rather than its chord projection onto an external world plane. The mid-surface
outer boundary remains the original boundary. Each polygon's aperture is the
intersection of its inward edge half-planes, using conditioned miter corners.

`thickness` is the exact separation of the two planes parallel to each source
facet: front is `+thickness/2` along its normal and back is `-thickness/2`.
Aperture corners move along their owning facet normal. Source grid roots are
shared between all incident strips and move to the intersection of the incident
layer planes. For two unit normals `a,b`, their displacement is
`±(thickness/2) * (a+b)/(1+dot(a,b))`. A coplanar root simply uses its normal.
Both layers are symmetric about each original root; the offset layers' projected
silhouettes may extend tangentially because of the miter intersection.

A root moves at most `sqrt(2)*thickness/2`. Its tangential motion within every
incident facet must be strictly less than `width/4`, leaving a conservative
junction clearance before an aperture. Excessive thickness, collapsed strips,
self-contact or intersections with retained components reject atomically. Walls
carry explicit quad diagonals to represent ruled walls when their four corners
are nonplanar; the standard bounded-fold and geometric validation still applies.
There is no implicit Boolean union of overlapping beams.

## Inputs and bounds

The direct model operation is:

```json
{"kind":"surface_wireframe","parameters":{"faces":[5],"width":0.2,"thickness":0.1}}
```

The illustrative face ID requires a compatible current mesh. Prefer a named face
selection or a count-checked [program target](parameterized-modeling.md). A document
selection operation is `{"kind":"surface_wireframe","width":0.2,"thickness":0.1}`;
a program edit accepts scalar parameter references for both dimensions.
The [runnable curved grille example](examples/surface-wireframe.jsonl) creates a
quad grid, rotates it into the bend frame, bends it, creates the grille and
regenerates its width and curvature. Targets count source faces and vertices.

Both dimensions must be finite and positive. Selection must contain one complete
edge-connected consistently oriented manifold surface component. Vertex fans must
be connected, and boundaries cannot branch. An unselected face cannot share any
selected vertex. Unrelated disconnected components remain unchanged; the full
candidate is checked for collisions with them.

Bounds precede source geometry validation and generated allocation: 1–512 distinct
selected faces, 2048 selected corners, 4096 source faces, 16384 source vertices,
32768 source edges, and source-derived triangles plus eight times selected corners
at most 16384. At most 8192 generated faces are produced.

Planning uses f64 and publication uses represented f32. The feature scale is the
minimum source edge length, width/2, thickness/2 and every generated layer edge
length. Original f64 aperture targets produce both layers with one final f32
conversion; all targets are re-audited after the smallest generated edge is known.
Coordinates must be at most `1e8 * feature`, and rounding error at most
`2e-6 * feature`. Every original incident facet and every represented front/back
root and aperture corner is checked against its prescribed layer plane at the
final feature scale. Incident normal groups differ by at most `1e-7` in Euclidean
norm; all original normals independently satisfy the root direction residual
within `1e-8`. Offset residuals, corner-sample reconstruction, miter displacement
(maximum 10000 times width) and source triangle conditioning are also checked.
Thin features far from the origin can therefore reject despite a valid source.

## Attributes, roles and execution

Each generated face has one deterministic source-face owner. Material and shading
are copied. Front/back UV0, optional UV1 and colors sample original mid-surface
root corners and aperture corners through that owner's deterministic piecewise
affine triangulation. In particular, a mitered root retains its original source
corner sample even though its front/back tangential displacement differs from a
normal-only offset. Adjacent charts are never averaged. Optional-channel presence
follows each owner, and back corner order reverses with winding. Sampling does not
promise an identical field throughout the retriangulated interior.

Walls have independent unit-square UV0 charts, matching UV1 when present on the
owner, and repeat mid-surface boundary endpoint colors through thickness. Wall
edges are seams. Original edge seam/crease values transfer to front/back edge
descendants. Unrelated fields and metadata are retained.

Face roles are `front`, `back`, `outer_walls`, `aperture_walls`, `walls`, and
`surface_wireframe` (all generated faces). Per-source roles are `source_N.front`,
`source_N.back`, and `source_N.aperture_walls`, ordered by current source FaceId.
Edge roles `outer_perimeter` and `apertures` contain both layers' boundary edges.
Vertex roles `front` and `back` include shared roots and aperture corners.
Document edge and vertex names have `edges.` and `vertices.` prefixes. Source
indices and generated IDs are revision scoped; use named count-checked targets.

Topology planning and attribute sampling run on the CPU. Standard geometry recipes
run through the configured executor, followed by CPU publication validation. The
explicit `--reference` executor is CPU diagnostic execution; GPU validation requires
an actual adapter. Every rejection leaves the original source unchanged.
