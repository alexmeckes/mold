# Curved triangle/quad-region extrusion

`extrude_curved_region` extends one connected triangle/quad disk without flattening or
merging its cap. Use it for a nose or ear grown from several noncoplanar head
faces. It preserves cap face IDs, internal vertices and edges, per-face materials,
shading and corner UV0/UV1/colors. Segmented quad walls join the old boundary to
the new cap. This is a bounded cage edit, not a smooth limit-surface operation.

Discover the full contract with `describe_operation`; see the
[runnable nose program](examples/curved-region-extrude.jsonl). Run it from the
workspace root with `cargo run --release --locked -p mesh-cli -- run --reference`.
Check every response before consuming dependent outputs.

The direct operation takes `faces` and `params`; selection edits take only
`params` and resolve a named face selection. Program edits use a count-checked
face `Target`; all float controls in `params` accept program scalars. Parameters
are `direction`, `tangent`, `pivot`, `offset`, `scale` (two positive components),
`twist_degrees`, and `segments`.

`direction` is the normalized authored frame axis. `tangent` must be perpendicular
to it within relative tolerance 1e-7; their cross product gives the second axis.
Every selected triangle must face `direction` with cosine greater than 1e-7.
At segment fraction t, transverse scales interpolate from one to `scale`, then
rotate through t times the twist, and translate by t times `offset`. The original
coordinate along `direction` relative to `pivot` is retained. `offset` needs a
nonzero axial component. Thus a curved cap retains its relief rather than being
projected onto a plane. Quad caps use explicit validated diagonals; triangular caps keep three corners and no diagonal.

The selection must be an edge-connected oriented manifold disk of 1..1024 triangle/quad faces,
with one 3..64-vertex boundary, no holes and Euler characteristic one. Explicit
warped quads are supported within the existing triangulation fold bounds. The
source is limited to 4096 faces, 16384 vertices and 16384 triangles. Segments are
1..64, with absolute twist at most 360 degrees and 45 degrees per segment;
generated walls are limited to 16384 faces and generated vertices to 65536.

The placement dimension is the smallest selected cap edge, axial displacement per
segment and scaled boundary dimension. Coordinates must be within dimension
multiplied by 1e8; f32 rounding must be within dimension multiplied by 2e-6, and
axial displacement error within dimension multiplied by 4e-6. Source and result
receive full validation; candidate intersections or contacts reject atomically.
Authored pivot and offset coordinates are bounded by dimension multiplied by
1e8 before local-frame arithmetic, preventing remote-pivot cancellation.
Closed shells also receive orientation/nesting certification. No neighboring
faces are trimmed to make a protrusion fit.

Face roles are `cap`, `top`, `sides`, `side_faces` and `outer_walls`. Edge roles
are `root` and `top`; vertex roles are `top` and `ring_1` through `ring_N` (boundary
vertices). Document outputs prefix edge and vertex roles with `edges.` and
`vertices.`. Use those outputs or count-checked semantic targets on regeneration.
Walls inherit incident owner material, shading and endpoint colors, with unit
UV0 charts and unit UV1 charts when their owner has UV1. Cap seam/crease policy
maps to the new cap; wall perimeters are seams and ring creases inherit source
values. Unselected faces and their corner fields remain exact.

Native checkpoints require append-only capability `curved_region_extrusion_v1`,
including when the operation only survives in history or replay receipts.

Triangle/quad mixtures and all-triangle disks are supported, including triangulated
`variable_shell` skins. The same topology, precision and contact guards apply.
For normal extrusion, changing the authored face partition can change vertex
normals: full incident face area is counted once per vertex. Splitting a warped
quad into triangles is therefore not promised to produce the same normal field.
