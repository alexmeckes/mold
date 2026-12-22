# Joined planar offsets and trim bands

`profile_offset_joined` replaces an isolated XY profile with its signed offset.
`profile_offset_band` replaces it with the material between two signed offsets.
Both accept a concave outer boundary and holes. Discover their exact direct,
selection and program shapes with `describe_operation`. The older convex
`profile_offset` and topology-preserving concave `profile_offset_miter` contracts
remain unchanged. Optimization remains paused.

## Controls and join semantics

A joined offset takes `params.distance` and `params.join`. Positive distance
expands material: the outer boundary grows and holes shrink. Negative distance
shrinks material. A band takes `inner_distance < outer_distance` and the same join
policy; it is the larger offset region minus the smaller one.

Distances and miter limits are authored f64 values, including Scalar expressions
in programs. Source positions remain the ordinary mesh's represented f32 values.
Distances must be finite with magnitude at most 1e6; band width must also be at
most 1e6. Source coordinate magnitudes may not exceed 1e8 times each nonzero
distance or the band width. Join choices are:

| Join | Parameters | Behavior |
| --- | --- | --- |
| `miter` | `limit` in 1..1000 | Intersect offset edge lines; reject excessive corner reach relative to distance. No fallback join. |
| `bevel` | None | Join exposed offset endpoints by a straight segment. |
| `round` | `segments` in 1..15 | Sample the exposed circular corner arc at equal angular intervals. |

Corners on the contracting side use intersecting offset lines. Round output is
polygonal; segments specify sampling per corner, not an analytic curved boundary.
Collinear/near-parallel corners in the general contour path, reversed offset edges,
invalid resulting loops and unsupported contacts reject.

Example program edit targeting exactly one named face:

```json
{"kind":"profile_offset_band","params":{"inner_distance":-0.25,"outer_distance":0,"join":{"kind":"miter","limit":4}}}
```

## Topology changes and precision

Orthogonal miter profiles use an owned rational cell arrangement. Grid coordinates,
cell midpoints, membership and boundary extraction use exact rational arithmetic
on the source f32 coordinates and authored f64 distances. This implements the
square-kernel offset of orthogonal regions and supports component splitting,
merging and disappearance, including hole changes. Point-contact junctions reject.
Bevel, round and nonorthogonal miter offsets use the bounded contour path; they do
not implement general topology repair and may reject such events.

Only actual empty offset regions publish disappearance. A surviving feature that
cannot be represented safely in the output rejects; it is never rounded away to
make the operation succeed. Conversion is checked at 2e-6 times the minimum of
source edge size, nonzero offset distances, band width, generated edge lengths and
nonadjacent boundary clearance. Nonfinite/zero-area contours reject before
classification. Whole-mesh topology and intersection validation still applies.

Inputs must be one isolated ordinary CCW face at z=0, with CW holes and at most
64 total corners. The orthogonal arrangement allows at most 16384 coordinate-grid
entries. Outputs allow at most 64 components, 64 corners per ring and 16 holes per
component, subject to the existing profile and mesh budgets. Protected source
creases reject. Other disconnected components are retained.

## Attributes and named results

These operations create new charts: UV0 is output XY, and UV1 is also output XY
when the source has UV1. They do not preserve an arbitrary authored UV layout.
Uniform source RGBA is copied exactly; nonuniform source colors reject. Material
and shading are retained, and every generated perimeter edge is marked as a seam.
Unrelated components and their attributes remain unchanged.

Outputs include `faces`, `components`, and `component_0`, `component_1`, …; bands
also publish `bands`. Components follow deterministic boundary traversal order.
A topology-changing parameter edit can change component counts and their ordering;
resolve named outputs again and count-check targets on every regeneration. Empty
results have empty aggregate roles; resolving these as a nonempty selection rejects. New holes receive local `offset_hole_I` names;
these do not claim identity with retired source holes. Each output face records
source-face ancestry.

The new native capability is `planar_profile_offsets_v1`. It covers current state,
history and request receipts, including abandoned branches. Older checkpoints with
no new-operation use upgrade; a checkpoint containing new operations cannot omit
the capability. Direct Rust operations, named selections, programs, JSONL,
preview/commit, replay and native continuation use the same planners.

## Extruding attributed bands

`extrude_profile` now supports optional UV1 and colors, including nonconstant
fields. The top cap copies channels exactly; the bottom reverses each ring's
samples alongside its corners. Walls copy their source edge endpoints in
`[k,j,j,k]` order, retaining their existing unit UV0 chart. Source seam/crease flags
remain on the bottom and map to the top. Attributed extrusion marks UV0 chart
boundaries as seams. Existing isolation, planarity, height and validation checks
remain unchanged; no new extrusion request shape or native capability was added.
Existing mesh fields retain their native guards. Older engines may reject
regeneration of newly accepted attributed extrusion inputs.

The [frozen armor workflow](examples/planar-offset-modeling/README.md) creates an
L-shaped plate outline with a slot, authors fields, constructs two trim bands and
extrudes both named components. It regenerates width while checking exact analytic
boundaries, area, volume, holes, fields and recovery. Separate controls exercise all
three joins, a narrow-neck split and complete disappearance.

```sh
python3 scripts/verify_planar_offset_modeling.py \
  --mode both --out artifacts/local/my-planar-offsets
```

Topology and exact arrangement work run on the CPU. The configured GPU executor
constructs the planned mesh, followed by CPU validation. This is modeling coverage,
not a performance or GPU-scaling claim.

## Retained verification

The root verification report (`artifacts/planar-offset-modeling/verification.md`, archived)
records the frozen armor workflow and join/event controls passing on CPU and
Apple M5 Pro/Metal, exact stage meshes/GLB, 135 distinct focused Rust tests and
174 Python tests. The original reference-only baseline rejects the new operation.
See the report for failed intermediate attempts, checks and remaining limits.
