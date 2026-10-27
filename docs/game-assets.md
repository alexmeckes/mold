# Game asset modeling

This milestone adds owned Rust surface construction, assembly, shape editing,
UV/color authoring, GLB export and conservative derived game meshes. Performance
optimization remains paused. Open surfaces are valid meshes: a leaf card or wall
panel does not need to enclose a solid. Full topology and geometric contact
validation still runs before a modeling result is published.

The newer [modular game asset contracts](modular-game-assets.md) extend these tools
with quad bridges/grid fill, cubic variable sweeps, connected planar charts,
MikkTSpace/textures, explicit attribute transfer, reusable parts/sockets and
compound convex collision. The legacy contracts below remain identified explicitly.

## Public API

The model entry point is `Operation::Game(GameOperation)`. It has `create`, `edit`,
`stitch_mesh`, `bridge_loops`, `quad_bridge` and `grid_fill` variants. `SelectionOperation::Game` applies a typed edit to a
named face selection. Construction programs use `game_surface` actions and
`game` edits, plus `game_connect` for semantic boundary construction; every continuous surface/edit control accepts the existing bounded
`Scalar` parameter reference. Sampling counts remain literal integers.

`schema` returns the input schemas, `game_contracts` and `derived_asset_contracts`.
`get_mesh` returns the complete logical mesh and its attributes. `inspect` includes
attribute maps and geometry statistics. `shading_frames` returns triangle-aligned
area-weighted split normals, tangents and source face IDs. These are Rust and JSONL
APIs; this repository still has no HTTP or MCP server.

Example constructor inside an `apply` request:

```json
{"command":"operation","operation":{"kind":"game","parameters":{"kind":"create","surface":{"kind":"grid","size":[2,3],"divisions":[4,6]},"origin":[0,0,0],"material":0}},"output_prefix":"panel"}
```

The source mesh may already contain disjoint geometry. Game operations accept at
most 16,384 source vertices/faces and selections of 1–4,096 distinct faces; full
existing mesh and intersection budgets also apply. Face-based shape edits move
all vertices of selected faces, including their incident unselected faces. They
never detach those vertices silently.

## Surface constructors

| Surface | Contract |
| --- | --- |
| Grid | Centered XY quad patch, positive size, 1–64 divisions on each axis. |
| Heightfield | Centered XY triangular terrain, 1–32 divisions per axis, explicit row-major heights and cell diagonal, optional closed horizontal base; see [terrain modeling](terrain-modeling.md). |
| Segmented box | Centered closed box with shared boundary vertices; positive XYZ size, 1–16 divisions per axis. |
| Disc | XY triangle fan, positive radius, 3–128 segments. |
| Ring | XY quad annulus, `0 < inner_radius < outer_radius`, 3–128 segments. |
| Wedge | Closed triangular ramp rising toward +Y, positive XYZ size. |
| Icosphere | Owned icosahedron refinement, positive radius, 0–3 passes; smooth shading. Initial UVs are a continuous XY projection, not a spherical unwrap. |
| Bezier sweep | Single cubic span with sampled parallel-transport ellipse sections, variable endpoint radius/width/roll and optional caps; see [curve bounds](modular-game-assets.md#cubic-curves-and-variable-sweeps). |
| Ribbon | Quad strip along 2–128 explicit points, positive width, fixed up vector; endpoint/centered tangents must not be parallel to up. Stored diagonals define warped strips. No implicit path resampling or miter-width correction. |

All constructors expose `faces`, `vertices.created`, `vertices.border` and
`edges.boundary`. Sampling, positions and output ordering are deterministic.

## Joining and thickness

- `weld`: joins selected boundary vertices within an explicit nonnegative distance.
  A lower-ID representative is retained; comparisons are to that representative,
  so tolerance does not accumulate along a chain. At most 4,096 selected vertices.
  It preserves per-corner discontinuities, combines edge seam/crease protection,
  and rejects collapsed faces, nonmanifold fans and intersections.
- `stitch_mesh`: atomically appends a separately valid operand and welds its
  boundaries to the source. This supports exactly coincident joins without first
  publishing intersecting disconnected geometry. Operand limit: 4,096 vertices/faces;
  combined boundary limit: 4,096 vertices. Only source-to-operand pairs weld;
  existing source components remain separate. Corner attributes and edge policies transfer.
  `joined` identifies the appended faces. This is a low-level explicit mesh operation.
- `mirror_weld`: mirrors complete unholed components from one side of a plane.
  Boundary vertices within tolerance snap to and share the centerline. Interior
  centerline vertices and a source spanning both sides reject. Output roles include
  `mirrored` and `vertices.centerline`. Existing face UVs are reversed with winding;
  mirrored edge protection transfers. Author colors/UV1 after this topology edit.
- `fill_boundaries`: caps independent planar boundary loops of complete components,
  3–64 corners each. Nested caps that would overlap reject; this is not a general
  holed-cap arrangement solver. Use the existing plane-cut cap for that workflow.
- `bridge_loops`: connects two ordered, disjoint existing boundary loops of 3–128
  vertices each, including unequal counts. A deterministic normalized-index zipper
  produces triangles. The caller supplies correspondence and orientation; twisted
  or overlapping results reject. This low-level operation uses current IDs; unlike
  face edits, it has no semantic construction-program wrapper. `quad_bridge` is
  a separate equal-loop segmented quad operation with semantic selectors;
  `grid_fill` interpolates bounded rectangular boundaries.
- `solidify`: copies complete open surfaces inward along averaged vertex normals
  and stitches the boundary. Positive thickness, unholed logical faces, at most
  512 corners per boundary. Annuli made of quads are supported. Outputs are `front`,
  `back`, `rim` and combined `faces`; back edges inherit seam/crease metadata.
  This is a normal-offset shell, not a constant-distance corner-offset solver.
  Excess thickness and self-intersections reject. UV1/colors now transfer explicitly;
  see [shell finishing](shell-finishing.md) for front/back/rim policies.

Source seam flags are retained. UV authoring marks new discontinuities, including
UV1. Constructor UV seams can protect a later bevel: explicitly clear provisional
seams when the workflow will replace those UVs. The kit fixture does this for its
crate before chamfering, then authors final UVs.

## Shape editing

`transform_falloff` blends an affine transform about a center with smoothstep
radial influence. `flatten` projects toward a plane with strength 0–1. `relax`
uses Jacobi neighbor averaging for 1–32 iterations, with optional boundary pins;
seam and crease vertices are always pinned. `displace` samples deterministic seeded
trilinear value noise along an explicit direction; amplitude is finite, frequency
positive, and lattice coordinates are bounded by 1e8.

These operations preserve corner attributes. Moved quads acquire a declared
diagonal so their represented surface is explicit. General warped n-gons,
degenerate faces and geometric intersections reject. This is not sculpting,
remeshing or volume-preserving smoothing.

## UVs, colors and shading

UV0 remains `PolyFace::corner_uvs`. Optional UV1 and linear RGBA are stored in
`PolyMesh::game_attributes`, keyed by face with one value per corner. Missing UV1
exports as `[0,0]`; missing color exports as white. Unknown face IDs, wrong lengths,
nonfinite values and colors outside 0–1 reject.

- Planar projection uses supplied finite, independent U/V dot-product axes;
  their lengths set texture scale. Box projection uses the dominant face-normal
  axis and a positive scale. Cylindrical projection uses the Z axis: U is arc
  length at the supplied radius, V is relative Z divided by height. The angular
  seam unwraps per face; axis corners reject, so cap faces need a different map.
- `unwrap_pack` creates one intrinsic planar chart per logical face and marks its
  borders as seams. It uses deterministic square-grid atlas cells with a common
  isotropic scale. Padding is in normalized atlas units, must be below .25 and
  must leave room in each cell. This deliberately favors predictable results over
  few seams or atlas efficiency; no conformal or organic unwrap claim.
- `unwrap_charts` separately provides connected coplanar charts split by marked
  seams and noncoplanarity; each logical face must be planar. Warped quads need
  `project_uv` instead. It preserves the legacy `unwrap_pack` behavior above.
  `texel_density` scales selected UVs to aggregate pixel-area density; see the
  [finishing bounds](modular-game-assets.md#uv-tangent-and-material-finishing).
- `pack_uv` groups selected faces across unmarked edges with matching endpoint
  UVs, then translates/scales whole islands into cells. It preserves relative
  chart scale and existing intrachart shape; it does not repair overlaps already
  inside an island. Pack all intended atlas faces together to avoid collisions
  with unselected charts.
- `trim_uv` maps the selected UV bounding rectangle to an explicit trim-sheet
  rectangle. It can change aspect ratio. `set_colors` assigns RGBA to all selected
  corners; native meshes can also contain independently authored corner values.
- Existing flat/smooth shading and area-weighted split normals remain available.
  MikkTSpace tangents use the reference implementation with UV0 and split normals.
  Diagnostic and non-normal-textured GLB frames can fall back on degenerate UVs or
  unsupported narrow-corner Mikk frames; normal-textured export requires audited
  valid MikkTSpace frames. See [finishing](modular-game-assets.md#uv-tangent-and-material-finishing).

Legacy operations without an extended-attribute transfer policy still reject
UV1/colors. Extrude, subdivision, bounded bevel/chamfer and Boolean/BooleanSolid
now have explicit policies, including rejection of ambiguous bevel junctions and
nonconstant surviving Boolean charts. Both Boolean origins are covered. See the
[transfer table](modular-game-assets.md#attribute-transfer) for exact exceptions.
Transforms, shading, materials, UV0 assignment, edge flags and supported game shape
edits retain channels. Mirror-weld and the triangular bridge still require
optional channel authoring afterward.

## Export and derived meshes

```json
{"command":"export_glb","path":"asset.glb","options":{"pivot":[0,0,0],"materials":{}}}
{"command":"generate_lods","targets":[60,40],"max_error":0.5}
{"command":"collision_proxies","min_thickness":0.1}
```

`export_glb` writes owned glTF 2.0 binary data with material-separated triangle
primitives, split corner positions/normals/tangents, UV0/UV1 and colors. A root
rotation converts kernel Z-up to glTF Y-up. Coordinates are rebased around the
explicit pivot; one coordinate unit exports as one meter. PBR base color,
metallic, roughness and double-sided flags are configurable by material ID. Vertex
or material alpha below one selects blending unless an explicit alpha mode overrides
it. External URI textures, explicit OPAQUE/MASK/BLEND and UV0 normal maps are supported;
images are not embedded or copied. The separate assembly exporter reuses named part
meshes across instance nodes. Skinning and animation are not exported. Logical quads remain in the native document and are
triangulated in GLB. OBJ rejects UV1/colors rather than silently dropping them.

`generate_lods` is an explicitly CPU-derived, read-only operation. It triangulates
using declared diagonals, then greedily tries shortest midpoint edge collapses.
Boundary, crease, seam, material/shading and UV/color-discontinuity vertices are
pinned. Continuous UVs and colors interpolate. Every accepted collapse passes full
validation and the existing orientation guard. Limits: 2,048 source vertices,
4,096 source polygons, 4,096 candidate attempts per level, 1–8 decreasing targets.
`max_error` bounds each original cluster vertex's distance from its resulting
representative; it is not a Hausdorff surface-error guarantee. Each level reports
actual counts, `target_reached`, collapse count and termination reason; protected
meshes may not reduce. Each level is derived independently from the original mesh.
The input document is unchanged.

`collision_proxies` returns one enclosing axis-aligned box per connected component,
with explicit minimum thickness and a 256-component limit. It is conservative and
can fill doorways or concavities; it is not a tight collider or convex decomposition.
Returned meshes can be used through the Rust API or saved as derived assets.
The newer [explicit compound collision API](modular-game-assets.md#explicit-compound-collision)
supports boxes, tessellated spheres/capsules and bounded convex hulls, retaining
intentional door apertures without automatic decomposition.

## Execution and acceptance

Topology, shape sampling, UV processing, extended attributes, LODs, collision
construction and export run on the CPU. Game modeling uses the configured GPU to
materialize explicit position and UV0 recipes, followed by readback and full
validation. UV1/colors are checked host metadata retained in the result. This
milestone does not claim device-resident algorithms or a speed improvement.

The [kit program](../artifacts/game-assets/kit-program.json) creates a doorway,
thickened wall, ramp and chamfered crate with material IDs, UV0/UV1 and colors.
The [rock program](../artifacts/game-assets/rock-program.json) exercises a displaced
icosphere and measurable LOD reduction. See [verification](../artifacts/game-assets/verification.md)
for the actual tests, adapter and external export validation.
