# Modular game assets

The `modular_game_assets_v1` capability extends the [game asset tools](game-assets.md)
with six bounded groups: quad construction, curved cables, UV/shading/material
finishing, attribute transfer, reusable assemblies, and compound collision.
Optimization remains paused. Modeling still uses CPU topology planning and GPU
position/UV0 recipes, followed by readback and full validation. Assemblies,
collision and GLB export are explicit CPU asset utilities.

## Quad bridges and grid fill

`GameOperation::QuadBridge` accepts `first` and `second` boundary selectors,
`segments`, `twist` and `material`. A selector is
`{"near":[x,y,z],"max_distance":distance}`: it chooses the closest boundary-loop
centroid within a positive finite distance. Equal-distance ambiguity rejects;
concentric boundaries therefore need another workflow. It does not choose the
nearest surface point. Loops must be disjoint and have equal vertex counts.
Boundary discovery is bounded to 512 corners per loop; longitudinal segments are
1–64, with at most 8,192 generated faces. The second boundary is reversed to match
surface winding and rotated by the literal `twist` index, which must be less than
the loop length. Intermediate rings linearly interpolate matched vertices.

`GameOperation::GridFill` takes `boundary`, `columns`, `rows` and `material`.
Each dimension is 1–64 and the boundary must have exactly
`2*(columns+rows)` vertices. Corner correspondence maximizes boundary turns at the
four requested side offsets. A Coons patch interpolates the existing boundary;
it is useful for rectangular holes, not arbitrary hole remeshing. Invalid,
folded or intersecting represented results reject. Both operations create quads
with explicit diagonals and UV0. Existing source UV1/colors remain intact; new
faces do not invent values for those optional channels. Roles are `bridge` and
`fill`, with the standard created-vertex and boundary roles.

Construction programs expose `game_connect` with a `connect` object whose `kind`
is `quad_bridge` or `grid_fill`. Selector positions and maximum distance accept
bounded `Scalar` references. Counts, correspondence indices and material IDs are
literal. The older `bridge_loops` operation remains a separate raw-ID triangular
zipper supporting unequal loops; it has not changed into the quad bridge.

## Cubic curves and variable sweeps

The `bezier_sweep` game surface takes four `control_points`, literal `segments`
and `sides`, endpoint pairs `radius`, `width` and `roll`, an initial `up`, and
`capped`. The radius and width are the two ellipse semiaxes, not diameters;
endpoint values linearly interpolate in cubic parameter space. Roll is radians.
Sampling uses a single cubic Bezier span at uniform parameter intervals, with
analytic sampled tangents and minimal-rotation parallel-transport frames.

Segments are 1–256, sides 3–64, and sampled ring vertices at most 8,192. Endpoint
semiaxes must be positive; all continuous inputs must be finite. Zero sampled
tangents, sampled near-reversals and an initial up vector parallel to the initial
tangent reject. Caps are planar polygon faces. Side panels are quads with stored
diagonals and longitudinal UV0. This is an explicitly sampled polygonal cable;
validation certifies its represented mesh, not the unsampled mathematical curve,
its distance from obstacles, or a continuous tube between sections. Increase
sampling deliberately when needed. There is no adaptive tessellation or multispan
curve editor. All continuous controls accept program Scalars via `game_surface`.

## UV, tangent and material finishing

`unwrap_charts` groups selected coplanar connected faces across unmarked seams,
projects each chart and packs it into deterministic atlas cells. It splits at
noncoplanar boundaries and marked seams. Each logical face must itself be planar;
explicit warped quads reject. Use `project_uv` for those faces (the cable fixture
uses box-projected UV1 and keeps its parametric sweep UV0). Padding is normalized, finite, in
`[0,.25)`, and must leave room in each cell. It is planar charting, not conformal
or organic unwrapping. Existing `unwrap_pack` keeps its legacy one-chart-per-face
behavior. `pack_uv` preserves existing chart shapes and relative scale; it does
not repair overlaps within a chart. Pack all atlas participants together.

`texel_density` takes `channel` (0 or 1), positive `pixels_per_unit`, and
`texture_size` (each axis 1–65,536). It uniformly scales selected coordinates about
the UV origin using total represented world area and total pixel-space UV area.
This sets aggregate area density, not a per-triangle distortion guarantee, and
may move coordinates outside the atlas. Degenerate total UV area rejects.
Program padding and density controls accept Scalars.

GLB uses the `mikktspace` Rust implementation with split normals and UV0 for
MikkTSpace tangents. Frames are audited for finite unit length, normal
orthogonality and handedness; very narrow corners can yield a zero Mikk vector
even when triangle UV/world areas are nonzero. `shading_frames` and GLB materials
without a normal texture use deterministic orthogonal fallback frames when the
Mikk audit fails. Fallbacks do not promise normal-map compatibility. Each exported
primitive identifies its policy in `extras.geometryTangentSpace` as `MIKKTSPACE`
or `ORTHOGONAL_FALLBACK`. Normal-textured primitives require valid MikkTSpace
frames and reject unsupported corners/UVs rather than exporting fallback frames.

Material options retain PBR factors and add optional `base_color_texture`,
`metallic_roughness_texture` and `normal_texture`, each with `uri` and `tex_coord`.
Texture images are external URI references: export does not copy, fetch, embed or
bake them. The caller distributes referenced resources. Channels 0 and 1 are
supported for color/metallic-roughness; a UV1 texture requires authored UV1 on every
face using that material. Normal maps require UV0. `alpha_mode` explicitly selects
`OPAQUE`, `MASK` or `BLEND`; mask uses `alpha_cutoff` (default .5). Without an
explicit mode the existing alpha-based blend inference remains. Export preserves
material assignments and split corner channels, with one Z-up to Y-up root
conversion and one coordinate unit per meter.

## Attribute transfer

UV1 and RGBA remain optional per-face corner channels, independently of UV0.
The following policies are explicit:

| Operation | UV1/color contract |
| --- | --- |
| Extrude | Retains cap corner order; side corners duplicate their originating boundary endpoints. |
| Catmull–Clark subdivision | Each source face has its own corner, edge-midpoint and face-average chart stencils; geometric smoothing does not merge attribute charts. |
| Bevel/chamfer | Single-parent corners require finite convex affine stencils confined to that source chart. Multi-parent junctions require the same constant channel on every incident chart; ambiguity rejects. |
| Boolean/BooleanSolid | Surviving descendants retain the originating face's constant channel, for source and operand independently. A surviving nonconstant originating channel rejects until clipping has corner stencils. |
| Solidify | Front charts survive, backs reverse source charts, rim colors duplicate owner endpoints and rim UV1 uses boundary-edge length by thickness where present. See [shell finishing](shell-finishing.md). |
| Transform/material/shading/edge policy/UV0 assignment | Retains optional channels. Supported game shape edits preserve them. |

Topology operations without a defined policy reject attributed inputs; support
above is not a blanket guarantee for every legacy edit. Mirror-weld and
the older triangular bridge still require authoring UV1/colors afterward.
Removing geometry legitimately removes its channels. New quad bridge/grid faces
have UV0 and leave optional channels absent. Missing UV1/colors export as zero/white
when no texture contract requires authored UV1. OBJ still rejects optional channels.

## Named parts, pivots and sockets

The model API is `mesh_model::assembly::resolve(source, spec)`. The document/JSONL
manifest uses named face selections instead of unstable IDs:

```json
{"parts":[{"name":"panel","selection":"panel_part.faces","pivot":[0,0,0],"sockets":{}}],"instances":[{"name":"panel_a","part":"panel","placement":{"kind":"frame","frame":{"translation":[0,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]}}}]}
```

`assemble` accepts this object in its `assembly` field and returns resolved parts,
instances, document ID and current revision. `export_assembly_glb` accepts
`assembly`, `path` and optional GLB `options`. These requests resolve named
selections read-only at the current revision. The manifest is a separate portable
asset, not an edit stored in Document undo/redo history; retain the native document
or construction program alongside it so its selection names remain resolvable.

A part mesh is source geometry minus its explicit pivot. Socket translations and
rotations are relative to that same part-local coordinate system. Frame rotation
is a row-major 3×3 matrix multiplying column vectors; translation is applied after
rotation. Frames require finite proper orthonormal rotation (tolerance 1e-5),
without scale or reflection. To preserve the original source location, use an
identity instance rotation and translation equal to the part pivot.

A `snap` placement has `target_instance`, `target_socket` and `source_socket`.
It aligns frames using `targetFrame * targetSocket * inverse(sourceSocket)`;
there is no implicit normal reversal. Targets must be earlier instances. Missing
parts/sockets, duplicate names, forward references and cycles reject. Limits are
1–128 parts, 1–1,024 instances, and at most 128 sockets per part. Each extracted
part is validated independently. Separate instances may intentionally overlap;
assembly is placement and reuse, not mesh union or inter-instance contact validation.

Assembly GLB emits one mesh per named part, named instance nodes and socket child
nodes, retaining material/corner data. Its root performs Z-up to Y-up conversion
once. Global export pivot must be zero because part pivots are already applied.
Meshes are reused by instances; this does not add animation, skinning, automatic
LOD selection or physics metadata to glTF.

## Explicit compound collision

`build_collision` takes `spec`; `collision_ray_cast` takes the same `spec` plus
finite `origin` and a nonzero finite `direction`. Rust equivalents are
`collision::build` and `collision::ray_cast`. A spec has 1–64 uniquely named parts,
each with `shape` and a proper rigid `frame`. Shapes are `box`, `sphere`, `capsule`
and `convex_hull`. Sphere/capsule sampling is 3–64 segments; sphere rings are 2–32 and capsule hemisphere rings are 2–31. Curved
proxies are tessellated surfaces rather than analytic intersection shapes.

Convex hull accepts 4–64 finite points with coordinates bounded to 1e6. An owned
supporting-plane construction rejects degenerate or numerically ambiguous clouds;
features near 1e-6 of cloud extent are outside its contract. Dimensions and frame
translations are bounded to 1e6. The result reports each named part mesh/bounds and
aggregate bounds. Ray queries validate the output and return the closest named
part's represented surface hit, or null. Bounds alone are not the collider.

Parts may overlap and are kept separate. An explicit doorway compound can use two
posts and a lintel so a center ray passes through its aperture. This is not
automatic convex decomposition, fitting, rigid-body simulation or a guarantee
that a proxy encloses its visual source. Legacy `collision_proxies` still returns
coarse per-component AABBs; choose the explicit compound API when apertures matter.

## Fixture and evidence

The doorway program (`artifacts/modular-game-assets/doorway-program.json`, archived) defines
named doorway, control-panel and cable selections. Its separate
assembly manifest (`artifacts/modular-game-assets/assembly.json`, archived) contains three
parts and four instances: frame, mounted panel, cable and spare panel. The
collision manifest (`artifacts/modular-game-assets/collision.json`, archived) describes the
explicit compound proxy. Final execution and external export evidence are recorded
in verification (`artifacts/modular-game-assets/verification.md`, archived); source contracts
and successful individual tests do not substitute for that recorded acceptance.
