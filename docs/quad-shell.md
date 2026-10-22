# Quad-preserving weighted shells

`quad_shell` replaces one complete connected open quad sheet with front/back
quad skins and one quad per boundary edge. Every generated face declares its
construction diagonal; invalid folded or crossing quads reject atomically. There
is no triangle-polygon fallback. See the runnable [example](examples/quad-shell.jsonl).

The direct operation takes `faces` and `params` (`thickness`, `placement`, `weights`).
Thickness is positive and finite. Placement is `inward`, `outward`, or `centered`.
Each optional weight is `{vertex, weight}`; positive finite weights multiply the
base thickness. Other vertices retain weight one. Directions are normalized sums
of incident deterministic triangle area normals, including stored source diagonals.
Thickness is Euclidean distance between corresponding front/back vertices, rather
than a constant offset from every incident face plane.

Selections contain 1..1024 distinct four-corner faces without polygon holes. The
sheet must be one complete edge-connected component with consistent orientation,
connected vertex fans and at least one closed boundary loop. Multiple boundary
loops are supported, including apertures formed by a quad sheet. Closed surfaces,
partial components, disconnected sheets, triangle faces, and holed polygon faces
reject. Unselected disconnected geometry remains unchanged.

The source budget is 4096 faces, 16384 vertices, 32768 edges and 16384 derived
triangles. The inherited construction audit allows at most 32768 internal triangle
faces/vertices and 98304 triangle edge incidences. These bounds are conservative
for the final quad result. Thickness, original operands and represented positions
must resolve relative to final triangle altitudes within dimension-relative f32
bounds. Reversed skins, sharp normal cancellation, collapsed offsets, invalid quad
folds and all geometric contacts reject before publication.

Skins retain exact source corner UV0, optional UV1 and colors, material and shading.
Back corners reverse orientation. Rims receive physical length/thickness UV0,
matching UV1 when present, endpoint colors, owner material and flat shading.
Both skins retain source seams and creases; rim edges are seams. Source diagonals
remain the exact skin construction diagonals even when the resulting quad is
nonplanar. Each published face records its source face ancestry.

Face roles are `front`, `back`, `rim`, `faces` and source-indexed
`source.I.front|back|rim|faces`, ordered by current source FaceIds. Vertex roles
are `vertices.front` and `vertices.back`, in corresponding source-vertex order.
Use current named outputs or count-checked targets; numeric IDs are revision scoped.

Selection edits use `thickness`, `placement`, and groups `{selection, weight}`.
Program edits use scalar `thickness`, `placement`, and groups `{target, weight}`;
each target must be a count-checked vertex target. Overlapping groups reject.
All targets resolve again during regeneration. Discovery through
`describe_operation` and `schema` provides the authoritative field shapes.

This is a sampled shell rather than an offset-surface intersection solver or
self-intersection repair. [Variable shell](variable-shell.md) remains the operation
for arbitrary polygon sheets and holed polygons that publish triangle skins.
