# Surface-normal triangle/quad-region extrusion

`extrude_normal_region` grows or recesses one curved triangle/quad disk along its source
vertex normals, retaining the cap graph and its corner fields. Use a positive
`distance` for a raised curved feature, or a negative distance for an inward
cavity. `taper` is a positive uniform final scale and `segments` is 1..64.

Discover the exact contract with `describe_operation`. The
[runnable scalar program](examples/extrude-normal-region.jsonl) makes a head recess
and regenerates it as an outward feature:

```sh
cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/extrude-normal-region.jsonl
```

Check each JSONL response. The direct operation takes `faces` and
`params:{distance,taper,segments}`; selection edits resolve a named face selection
and take the same `params`. Programs use a separate count-checked face `Target`;
`distance` and `taper` accept scalars while `segments` is an integer.

For each selected source face, sum the cross products of its oriented represented
triangles to obtain its vector area. Each selected incident face contributes its
whole vector area once to a vertex's sum. Normalize that sum to obtain the vertex
normal. Unselected faces and the choice of which triangle contains a particular
corner do not contribute. This is face-area weighting, including on warped quads;
it is not angle weighting or per-corner triangle weighting. Normals remain frozen
throughout the operation.

Let `c` be the arithmetic mean of the unique selected source vertices, `p` a
source position, `n` its normal and `t=segment/segments`. Each generated position is
`c + (1+t*(taper-1))*(p-c) + t*distance*n`. Taper scales all three coordinates about
`c`, including the cap's curved depth. With taper one, displacement is exactly
signed normal distance before f32 representation. Taper also moves points within
their source-normal direction when the source depth varies. The existing
[frame-based extrusion](curved-region-extrude.md) retains its independent semantics.

The selection must be one coherently oriented manifold triangle/quad disk of 1..1024 faces,
one 3..64-vertex boundary and no holes. Every source triangle must have cosine
strictly greater than 0.25 against the region's vector-area mean normal and every
vertex normal of its face. Each represented cap triangle must retain cosine
strictly greater than 0.25 against the corresponding source triangle. Explicit
warped source and output quads also obey the existing triangulation fold bounds.
These limits support bounded curved patches; they reject normal cancellation,
strong folds and cap inversion.

Source budgets are 4096 faces, 16384 vertices and 16384 represented triangles.
Generated walls are limited to 16384 faces and generated vertices to 65536.
The placement dimension is the minimum of the shortest selected edge, absolute
distance per segment and shortest edge times `min(1,taper)`. Source positions,
centroid, distance, tapered source radius and generated coordinates must fit within that dimension times
1e8, and f32 placement error must be at most dimension times 8e-6. Thus very small
steps at remote coordinates reject. Represented travel measured from each tapered
source position must retain its sign and differ from `t*distance` by at most
dimension times 16e-6.

Full source and candidate validation checks topology, attributes, triangulation
and geometric contacts/intersections. Closed sources and candidates also receive
shell orientation and nesting certification. Neighboring faces remain fixed;
self-intersections and collisions reject the whole edit atomically. Negative
distance supports a valid cavity without trimming or collision repair.

Face roles are `cap`, `top`, `sides`, `side_faces` and `outer_walls`; edge roles are
`root` and `top`; vertex role `top` contains every generated cap vertex, including
interior vertices. `ring_1` through `ring_N` contain boundary vertices only. Document edge and vertex outputs use `edges.` and `vertices.`
prefixes. Cap face IDs, connectivity, individual materials, shading, UV0, optional
UV1 and corner colors remain; source cap seams and creases map to cap edges.
Walls inherit the boundary owner's material, shading and endpoint colors, and
own unit UV charts, including UV1 when present on their owner. Wall perimeters
are seams; ring edges inherit source creases. Unselected corner fields remain exact.

Native checkpoints require `extrude_normal_region_v1` even when the operation
survives only in retained history or replay receipts. Planning and publication
validation run on the CPU; the configured executor constructs the recipe. The
example explicitly chooses reference execution.

Triangle/quad mixtures and all-triangle disks are supported, including triangulated
`variable_shell` skins. The same topology, precision and contact guards apply.
For normal extrusion, changing the authored face partition can change vertex
normals: full incident face area is counted once per vertex. Splitting a warped
quad into triangles is therefore not promised to produce the same normal field.
