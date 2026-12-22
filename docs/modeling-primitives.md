# Profiles, hollow bodies, closed sweeps and deformations

This milestone extends the owned Rust mesh stack with three profile constructors,
convex profile offsets, hollow extrusion, non-orthogonal connected chamfers, closed
sweeps, and bend/taper/twist. Optimization remains paused. Host code computes sampled
profiles, offsets, frames and nonlinear deformation positions; the configured executor
constructs the geometry through literal or affine GPU recipes. Full readback validation
still precedes publication. These are polygonal modeling contracts, not exact curved CAD
surfaces or a performance/scaling claim.

## Profile constructors

The same shapes work as outer boundaries or named holes, in low-level `ProfileShape`,
program `profile` actions and loft sections. Coordinates are in XY.

| Kind | Parameters and limits |
| --- | --- |
| `rounded_rectangle` | `center`, `size`, `radius`, `segments`. Both size components must exceed `2*radius > 0`; 1–15 segments per quarter arc. Each corner includes both tangent endpoints, for `4*(segments+1)` vertices. |
| `slot` | `center`, total `length`, `width`, `segments`. Length is along X and must exceed width > 0; 2–31 segments per semicircle, for `2*(segments+1)` vertices. |
| `regular_polygon` | `center`, circumradius `radius`, `sides` (3–64), `rotation_degrees` within ±3600. |
| `superellipse` | `center`, full `width` and `height`, `exponent` from 2 through 8, and 4–64 `segments` divisible by four. See [sensor bezels](#superellipse-sensor-bezels). |

All dimensions and center/rotation entries accept program scalars; segment/side counts
are literal. Exact cardinal angles in slots and regular polygons use exact 0/±1 sine
and cosine values. Other angles use f64 sampling before conversion to f32. The new
constructors reject rounding error greater than `2e-6 * radius` or coordinates beyond
`1e8 * radius` (slot radius is width/2). They also undergo normal profile validity checks.
Sampling remains explicit; the constructor does not silently increase resolution.

### Superellipse sensor bezels

Use a superellipse when a footprint needs a fixed width and height while its
corners change shape. At exponent 2 the outline is an ellipse. Increasing the
exponent fills out the corners. An ordinary program can use this shape as its
outer boundary or as a named hole. This example assumes a declared `exponent`
parameter.

```json
{"kind":"profile","outer":{"kind":"superellipse","center":[0,0],"width":1.625,"height":1.15625,"exponent":{"parameter":"exponent"},"segments":32},"holes":[{"name":"aperture","shape":{"kind":"circle","center":[0,0],"radius":0.55,"segments":32}}]}
```

With local coordinates relative to the center, the authored points satisfy
`abs(2*x/width)^exponent + abs(2*y/height)^exponent = 1`. Sampling starts at
the rightmost point and proceeds counterclockwise through all four axis extrema.
Four segments sample only those extrema, so changing the exponent has no effect
on that mesh. Use at least eight to capture the corner change. Centers,
dimensions and exponent are evaluated in f64. Ordinary mesh storage is f32,
with conversion error bounded by `2e-6` times the smaller half-dimension.

Extrude the profile and use `solid.hole_walls.aperture` to select the inner
wall independently. The [battery bezel workflow](../scripts/review_superellipse_bezel.py)
mounts the extruded part on the sensor socket and edits only its outer exponent.
Run `python3 scripts/review_superellipse_bezel.py` with a release CLI built.

Compare the ellipse (`artifacts/superellipse-bezel/exponent-2.html`, archived) and
exponent-4 bezel (`artifacts/superellipse-bezel/exponent-4.html`, archived). The
1.625 × 1.15625 footprint and all 64 opening vertices stayed fixed across the
edit, save, and replay. The minimum measured clearance between the sampled
lens rim and the aperture edges was 0.049759 model units in both shapes.
The comparison report (`artifacts/superellipse-bezel/comparison.json`, archived)
records the reference and wgpu results. Apply the
assembly commands (`artifacts/superellipse-bezel/assembly-commands.json`, archived) to
a fresh asset session to edit it, or import the GLB (`artifacts/superellipse-bezel/bezel.glb`, archived).

## Offset and hollow extrusion

`ProfileOffset { face, distance }` moves an isolated, strictly convex, counterclockwise
ordinary face in XY at z=0. Positive distance offsets outward; negative offsets inward.
Each line moves by the requested perpendicular distance and adjacent lines intersect
at mitered corners. Vertex, edge and face identities and existing corner UVs remain.
The operation publishes `faces`. A zero offset is an identity operation.

Holes, concave boundaries, collinear corners, near-parallel line intersections and
changes of polygon topology are unsupported. An inward offset that crosses a medial
axis, collapses an edge or reverses its direction rejects. This is not a general
polygon offset/Boolean cleanup routine. At nonzero distance, coordinate magnitude is
limited to `1e8 * abs(distance)`; position conversion is audited against `2e-6` times
the smaller of offset distance and minimum source-edge length.

`HollowExtrude { face, height, wall, floor }` uses the same profile eligibility and
an inward offset of `wall`. It requires `height > floor >= 0` and `wall > 0`.
For positive floor thickness it creates a closed cup; floor=0 creates a through sleeve
with annular end rims. All input dimensions must be finite. The wall distance applies
to the represented polygon's side planes, including mitered sampled corners; it is
not an exact circular-arc wall-thickness promise.

Output face roles are `faces`, `bottom`, `rim`, `outer_walls`, `inner_walls`, and
`floor` when floor>0. New faces have source-profile ancestry and inherit its material
and shading. Caps/rims use XY UVs, walls use unit charts, and discontinuous UV boundaries
are marked as seams. Surviving original edges retain their metadata; new edges start
without creases. Source bottom vertices survive; additional rings and faces get fresh IDs.
This is profile-based hollow construction, not shelling an arbitrary existing mesh.

Example program edit, targeting a prior profile's `faces` role:

```json
{"kind":"hollow_extrude","height":3,"wall":0.5,"floor":0.5}
```

## Connected chamfers

`ChamferNetwork { edges, width }` extends connected edge finishing beyond the existing
orthogonal `bevel_edges` contract. It accepts 1–256 unique connected convex interior
edges with trivalent endpoint neighborhoods and ordinary, unholed incident faces.
Incident direction pairs must have absolute cosine ≤0.98. The
[bounded crease policy](rounded-edge-modeling.md#crease-policy) consumes selected
creases and preserves unselected descendants; creased two-edge junctions reject. Source seams use the [seam-aware bevel policy](seam-bevel-mixed-inset.md). Width must be positive and less than half the relevant incident
edge lengths. It is **travel along incident edges**, not a constant perpendicular
face offset or a circular fillet radius.

All selected corners are solved simultaneously. Shared points are reused at two-edge
junctions; three-edge junctions receive oriented triangular patches. Oblique strips
receive explicit `zero_two` diagonals, so their sampled physical surface is defined
even when four corners are not coplanar. Modified faces retain IDs and interpolated
corner UVs; new strip and corner faces carry source ancestry. Materials/shading follow
the source policies and UV discontinuities become seams. Roles are `bevel_faces`,
`corner_faces`, and `modified_faces`.

Position arithmetic is checked against an independent local f64 setback target with
error bound `2e-6 * width`; coordinates beyond `1e8 * width` reject. Global geometry
validation rejects overlapping or inverted patches. This is a chamfer network;
complete orthogonal rounded junctions are now supported by
[fillet_network](mechanical-modeling.md). General rounded junctions remain future work.
Existing `bevel_profile`
continues to supply its separate single-edge circular fillet contract. Boolean
operations reject explicit-diagonal surfaces; planar strips can be explicitly cleared
before a later Boolean, while warped strips remain outside that Boolean contract.

## Closed sweeps

`ClosedSweep { face, path, initial_up, twist_degrees }` uses 3–64 distinct cyclic path
points. Do not repeat the first point: the final interval closes implicitly. The source
is an isolated ordinary XY profile at z=0, including supported named holes. Sharp
reversals, ambiguous frames, invalid contacts and self-intersections reject.

Frames use cyclic tangent bisectors and parallel transport. Transport around a spatial
loop generally returns a rotated frame; the residual rotation is distributed by path
arc length so the final interval joins the first ring consistently. User twist must be
an integral multiple of 360 degrees within ±3600. Both requested and corrected twist
must stay within 90 degrees per interval; supply more path samples when needed.

There is one shared vertex ring at the seam, no duplicate closing ring and no end caps.
UVs wrap from 1 to 0 at the seam, which is marked. Roles are `faces`, `outer_walls`,
`hole_walls`, `hole_walls.NAME`, and `surfaces.edge_i`. Face ancestry, material and
shading follow the profile. Panels use the same canonical triangulation policy as open
sweeps; reversed profile winding preserves their physical diagonal. Cross-section
thickness is specified at the path samples, not guaranteed between bends. Existing
open `Sweep` behavior remains available unchanged.

## Bend, taper and twist

These deformations preserve face/edge identities, corner UV0/UV1 and colors,
material/shading and edge policies. They move positions without resampling the
mesh; existing explicit quad diagonals remain the surface definition.

`Deform { vertices, deformation }` selects complete components, up to 100,000 unique
vertices. Its tagged deformation is one of:

```json
{"kind":"bend","origin":[0,0,0],"length":2,"angle_degrees":60}
{"kind":"twist","origin":[0,0,0],"length":2,"angle_degrees":90}
{"kind":"taper","origin":[0,0,0],"length":2,"factor":0.6}
```

The domain is local Z in `[-length/2, length/2]` about `origin`. Use ordinary transforms
before/after to choose another frame. Bend maps the centerline to an XZ circular arc
about Y; twist rotates XY by `angle*z/length`; taper linearly interpolates XY scale
from 1 at the lower endpoint to `factor` at the upper endpoint. Bend angles are bounded
to ±180 degrees, twist to ±3600, and taper factors to 0.01–100. Bend rejects geometry
that crosses the curvature center. Bend/twist reject more than 90 degrees of angular
change across any source edge. No resampling occurs.

Existing vertex/edge/face identities, UVs, materials and surface definitions remain.
Ordinary n-gons must remain planar. Use triangles or explicitly declared quad diagonals
for surfaces that will warp; there is no automatic triangulation or diagonal switch.
Final fold/manifold/spatial checks still apply. Coordinates are bounded by `1e8 * length`
and conversion error by `2e-6 * length`. Nonlinear position setup currently runs on the
host, with GPU literal construction and no silent reference fallback.

## Programs and persistence

All operations have named-selection and parameterized program edit forms. The profile
and sweep edits require exactly one selected face, chamfer requires edges, and deform
requires vertices. Existing count checks, atomic publication, stale references,
undo/redo, full replay and native save/reopen apply.

`modeling_primitives_v1` gates new variants in current programs, history and request
records, including nested bodies and abandoned requests. Genuine older checkpoints
migrate when they contain none of these variants. OBJ and HTML are derived exports;
use the native document to preserve program intent, metadata and named outputs.

Fixtures live in [the modeling-primitives artifact directory](../artifacts/modeling-primitives/).
The enclosure, hollow cup, closed gasket, oblique chamfer network and deformed column provide
separate end-to-end exercises of the contracts above. Boolean assembly still has the
[bounded f32 conversion limits](composable-solids.md); arbitrary combinations of sampled
curves can reject despite valid individual inputs.


## API access and acceptance assembly

All new variants are public typed Rust operations and are exposed in the GPU-default
JSONL API. `capabilities` advertises operations and contract limits. `inspect` returns
vertex positions, edge connectivity/seams/creases, face boundaries/UVs/materials/shading/
diagonals, mesh measurements, selections, named outputs and the construction program.
`history` returns receipts and provenance; `resolve` returns revision-scoped references.
`prepare` exposes a private preview before `commit`; failures return structured diagnostics.
These commands require no UI. HTTP and MCP transports are not implemented yet.

```jsonl
{"command":"capabilities"}
{"command":"inspect"}
{"command":"history"}
{"command":"resolve","name":"cavity.operand.rise.bottom"}
```

The enclosure fixture deliberately constructs both slots as named profile holes before
extruding the base. It unions a convex outer body, subtracts an inward-offset convex
cavity, then unions two square bosses. Tabs share the floor-thickness parameter.
Its one-segment-per-quarter outer corners and two-segment-per-semicircle slots are
coarse faceted approximations. The separate cup fixture uses `hollow_extrude` directly
with denser rounded corners. This is an explicit sampling choice in the fixtures;
the kernel never silently coarsens rejected geometry.

Earlier assemblies with denser rounded corners and sequential slot/boss Booleans
rejected as degenerate polygons or nonlocal f32 vertex collisions. The rejected
fixtures/logs are retained under `artifacts/modeling-primitives/validation/`.
Validation was not relaxed. The main assembly tests width 10→11, height 3→3.5→3.25,
wall/floor 0.5→0.6, independent volume and ray checks, stable semantic groups,
atomic rejection, stale references, undo/redo, native reopen/regeneration and OBJ
roundtrip. This does not establish success across every bounded parameter combination.
