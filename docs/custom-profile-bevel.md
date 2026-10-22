# Custom profile bevel

`custom_profile_bevel` sweeps an explicitly authored cross section around a
connected chain on one convex planar reference-face rim. Use it for stepped
shoulders, retaining ledges and multiple straight profile bands. The samples are
used directly; each consecutive pair produces one band per selected edge.
Optimization remains paused.

The explicit `reference_face` fixes the orientation of asymmetric profiles. Each
normalized sample is `[x,y]`: `x` measures inward perpendicular setback from the
original edge on the reference face, and `y` measures depth against that face's
outward normal. Both distances are multiplied by the uniform `width`. Samples
start at `[0,1]` on the original side plane and end at `[1,0]` on the inset
reference face. The sample count is 2–17. Coordinates stay in `[0,1]`, `x` never
decreases and `y` never increases. Horizontal and vertical steps are supported;
duplicate, reversing, crossing and collapsed profiles reject. For example:

```json
[[0,1],[0,0.75],[0.25,0.75],[0.25,0.25],[0.75,0.25],[1,0]]
```

The smallest positive normalized coordinate change must be at least `1e-6`.
Every original f64 target must round to f32 within `1e-5` times that change times
`width`, further tightened by the smallest affected triangle altitude after
trimming. Final triangle altitudes must exceed `width * 1e-8`, retain at least
99.9% of their ideal altitude and preserve winding. Absolute touched source
coordinates, inset/depth operands before cancellation and generated target
coordinates must be at most `1e8` times that final smallest feature. An exactly
representable large translation can therefore reject on conditioning alone.
This measures thin step
cells even when their adjacent segments are long. Large world coordinates or narrow bands can therefore reject while a
coarser profile succeeds. Width is never clamped. Full topology, planarity and
represented-triangle contact/intersection validation runs before publication.

The selection has 1–64 unique connected edges on the reference-face boundary.
Open chains terminate in the retained end-face planes. At an interior corner,
both strips share the same sampled profile ring with a sharp miter. A complete
closed loop is supported. Side and termination planes must be perpendicular to
the reference face; touched faces must be simple planar polygons. Selected
vertices have exactly three incident faces and edges, all edges locally closed
and without creases. Every touched face plane must support the entire source
envelope, and the reference face must be convex. Nonorthogonal side planes,
concave rims, branching networks and variable widths require another operation.

Width must be less than one quarter of every incident source edge, and each
corner's affine fraction must stay below 0.4. The source budgets, checked before
projection or validation, are 8,192 vertices, 8,192 faces, 16,384 edges and 32,768
polygon corners. The reference face has at most 128 corners. These bounds permit
at most 1,105 added vertices and 1,024 generated quads. Invalid miters and remote
intersections reject atomically.

Discover the current schema before constructing a request:

```json
{"command":"describe_operation","operation":"custom_profile_bevel"}
```

The direct operation takes typed `edges`, `reference_face`, `width`, and `profile`.
The document selection wrapper consumes an edge selection plus a separate named
face selection. The program edit consumes an edge `Target` and a separate
exactly-one-face `reference_face` target; both resolve again during regeneration.
Width and profile sample coordinates accept program scalars. Use count-checked
semantic targets and named outputs instead of generated numeric IDs. The
[runnable JSONL example](examples/custom-profile-bevel.jsonl) constructs a stepped
closed box rim and regenerates its width:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/custom-profile-bevel.jsonl
```

Face roles are `faces`, `modified_faces`, `bevel_faces`, `termination_faces`, and
`profile_band_0` through `profile_band_15` as present. Band order follows the
authored samples, from the side setback toward the reference face. A closed
rim has no termination faces. Modified faces retain identity and self-provenance;
each generated band face names its two original incident faces as provenance.

Retained material, shading and independently affine-interpolated UV0, UV1 and
colors remain on their own source charts. Generated bands use the explicit
reference face's material and shading. UV0 is a local metric planar band chart;
UV1 equals UV0 when present. Generated colors are constant and equal the
reference face's arithmetic corner mean. UV1 and colors must each be present on
both incident parents or absent on both for every selected edge. Generated band
boundaries are seams; split retained seam rails inherit seams. Untouched edges
keep their metadata. Native persistence advertises `boundary_shape_primitives_v1`,
including history and retained request receipts.

The focused model tests independently integrate the horizontal rectangular
sections for single-edge, two- and three-edge adjacent-chain and closed-rim volumes. They
also check authored ledge positions, closed topology, ordering, retained fields,
generated policy, provenance and rejection. See [rounded connected bevels](rounded-connected-bevels.md)
for circular strips and sampled rounded junctions, or [connected bevels](connected-bevel.md)
for planar chamfer networks.
