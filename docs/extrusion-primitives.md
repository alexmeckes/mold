# Boundary and transformed-region extrusion

`extrude_edges` extends an open mesh boundary with attached strips.
`extrude_region_transform` replaces a connected planar region with a transformed
cap and segmented walls. These are polygon modeling operations; neither operation
runs a Boolean union or changes the separate triangle experiments.

Discover the direct and selection schemas before editing:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --locked --release -p mesh-cli -- run --reference <<'JSONL'
{"command":"describe_operation","operation":"extrude_edges"}
{"command":"describe_operation","operation":"extrude_region_transform"}
JSONL
```

The direct `Operation` uses `edges` or `faces` entity IDs. Document selections and
program targets resolve their entities again. Use output roles or semantic,
count-checked targets rather than retaining generated IDs. References are scoped to
a revision; clients must preserve the full u64 range. See the
[agent guide](agent-guide.md) and [program guide](parameterized-modeling.md).

## Boundary chains and loops

Select 1–1024 distinct edges forming one simple connected open chain or closed
loop. Every selected edge must have exactly one incident face. The operation orders
edges by that face's boundary winding, independently of selection order. Multiple
components, branches, inconsistent incident winding and two-face edges are rejected.
A closed solid therefore has no eligible edges.

The selection operation is:

```json
{"kind":"extrude_edges","offset":[0,0,1],"segments":3}
```

The finite nonzero world-space offset is divided into 1–64 equal segments. Each
source endpoint is copied at `source + offset * segment / segments`; each selected
edge creates one attached quad per segment. Source faces remain in place. The new
quad reverses the source edge's winding at the attachment. An in-plane outward
extension is supported when it creates valid area. Degenerate strips, overlapping
in-plane extensions and contact with other geometry fail candidate validation.

Face roles are `sides` and `side_faces`. Edge roles are `root` and `top`. Vertex
roles are `top` and `ring_1` through `ring_N` for the sampled new boundary rings.
For document outputs these become, for example, `raised.edges.top` and
`raised.vertices.ring_1`. The `top` edges are the next boundary available for a
subsequent extrusion.

## Transformed region

Select 1–1024 ordinary planar faces forming one edge-connected region with a
consistent oriented normal, common material and common shading policy. Existing
internal partitions are retained in the cap. The region must have exactly one outer
boundary and at most 16 holes, with 3–64 vertices per boundary. A cap's existing hole
names survive; holes assembled from multiple selected faces receive deterministic
`region_hole_N` names. Ambiguous duplicate hole names are rejected.

The selection operation is:

```json
{"kind":"extrude_region_transform","params":{"offset":[0,0,1],"scale":[0.75,1.25],"twist_degrees":30,"segments":3,"pivot":[0,0,1],"tangent":[1,0,0]}}
```

`pivot` and `tangent` explicitly define the frame. The tangent must be finite,
nonzero and in the selected plane within a relative angular tolerance of `1e-7`.
Its accepted normal residual is projected out and the direction is normalized.
The second axis is `normal × tangent`. The pivot can be outside the region or off
its plane. Vertex coordinates normal to the pivot are retained, so an off-plane
pivot does not displace the source plane by itself.

At fraction `t = segment / segments`, the local tangent and second-axis coordinates
are multiplied by `1 + t * (scale - 1)`, rotated by `t * twist_degrees` about the
oriented region normal, and translated by `t * offset`. This order is scale, then
rotation, then world-space translation. The final two scale values must be strictly
positive. Rotation is right-handed, bounded to 360 degrees in either direction,
and bounded to 45 degrees per segment. Increase `segments` explicitly for larger
twists. There are 1–64 segments. Sampling defines a piecewise planar surface; it
does not claim to be an exact smooth twisted surface.

The offset must have a nonzero component along the region normal. Positive and
negative extrusion are supported when the complete candidate remains valid. A
negative offset does not trim pre-existing neighboring faces: configurations whose
walls overlap those neighbors are rejected. A closed source must pass exact shell
orientation/nesting certification, and the closed result must pass it again.

Cap face IDs, individual face partitions, corner order, UV0, optional UV1, RGBA,
material, shading and hole metadata are preserved. Original internal edge crease
and seam policy transfers to the corresponding cap edge. No vertex merging or
partition removal occurs. Face roles are `cap`, `top`, `sides`, `side_faces`,
`outer_walls`, and `hole_walls.NAME`. Edge roles are `root` and `top`. Vertex roles
are `top` (all final cap vertices) and `ring_N` (boundary vertices at each sample).

## Attributes, validation and bounds

Both operations preserve remote faces and their attributes. Each generated wall
inherits its source boundary owner's material and shading, has an independent unit
UV0 chart, and receives a matching unit UV1 chart if its owner has UV1. Endpoint
RGBA samples are copied exactly along the strip when the owner has colors. Optional
channels can be present on only some selected faces; cap channels retain that
presence, and generated walls follow their individual owners. Each wall perimeter
is an explicit seam. Source edge crease values transfer to corresponding parallel
ring edges. Root crease values survive.

Every side quad stores a diagonal, including planar sides. Construction first tries
`zero_two`, then `one_three`; a degenerate, crossing or folded quad fails rather than
changing its topology silently. Caps remain ordinary planar polygons. Full candidate
validation checks topology, triangulation, attributes and geometric intersections,
including contacts with remote geometry. Planning never mutates the input mesh;
document transactions publish all edits or none.

Source bounds are 4096 faces, 16384 vertices and 16384 triangles. Each operation
creates at most 16384 side faces and 65536 vertices. Additional global mesh and
intersection-work limits still apply. Placement uses f64 calculations followed by an
explicit f32 audit. Its dimension is the smaller of the shortest boundary edge and
the normal displacement per segment (full offset length for boundary strips), also
bounded by the final positive scale for transformed regions. Coordinate magnitude
must be at most `dimension * 1e8`, conversion error at most `dimension * 2e-6`, and
transformed ring normal displacement is audited within `dimension * 4e-6`. Tiny
features at large coordinates may therefore be rejected even if all input numbers
are finite.

Run the two complete sessions from the workspace root:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --locked --release -p mesh-cli -- run --reference < docs/examples/extrude-edges.jsonl
CARGO_PROFILE_RELEASE_LTO=off cargo run --locked --release -p mesh-cli -- run --reference < docs/examples/extrude-region-transform.jsonl
```

[Boundary example](examples/extrude-edges.jsonl) extends all four edges of a plane,
then regenerates the height through a program parameter.
[Transformed-region example](examples/extrude-region-transform.jsonl) tapers and
twists the top of a box using a normal query with an exact face count.
Every response must have `ok:true`; each final revision is 2. Remove `--reference`
to request actual GPU recipe execution. CPU planning and publication validation
remain part of the GPU path, and GPU failure never chooses the reference executor.
