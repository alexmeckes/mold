# Terrain site modeling

Three Rust operations extend [heightfields and terrain strips](terrain-modeling.md):
`terrain_grade`, `terrain_footprint` and `terrain_network`. Each has direct model,
named-selection and Scalar-program wrappers. Discover `describe_operation` for the
exact request shape, bounds and output roles. Native programs, history and replay
use `site_modeling_v1`.

Select a count-checked upward, single-valued terrain region with at most 2,048
represented triangles. Grading and footprint solids require triangle faces. Do not
include a closed heightfield's side or bottom faces in the target. Authored controls
stay f64 through program compilation; ordinary mesh positions remain f32. Exact
clipping preserves the authored coverage domain. Collapsed or grazing represented
fragments reject rather than moving the input to a nearby grid line.

CPU code plans topology and clipping. The configured CPU reference or GPU executor
constructs position/UV recipes, followed by CPU publication validation. These
operations do not establish a GPU scaling advantage; optimization remains paused.

## Grade an explicit pad

`terrain_grade.params` contains:

- `footprint`: inner convex CCW polygon, 3–16 corners.
- `transition`: outer convex CCW polygon with the same corner count; corresponding
  corners define a nonfolding transition annulus.
- `plane`: `[z0, dx, dy]`, meaning `z = z0 + dx*x + dy*y` inside the pad.
- `max_displacement`: explicit maximum allowed vertical motion, in `(0, 1e6]`.

The operation cuts the represented terrain at the pad and transition boundaries.
It retains the original terrain at the outer boundary and outside it. Between the
boundaries it blends the source height toward the plane using a piecewise linear
mask, then represents the result with triangles. This is a sampled transition,
not an analytic smooth surface or an erosion simulation. Consume the new named
face outputs after grading; replaced interior IDs are retired. `faces` includes
the selected top surface; `pad`, `transition` and `outside` are its subsets.
Source material, shading and corner channels are preserved or interpolated; split
source seam/crease segments inherit their fields. Neighboring faces preserve their
original triangle interpolation when a shared boundary needs subdivision. An
affected neighboring face with holes rejects rather than losing its logical hole
metadata; unrelated holed faces remain unchanged.
Grading can retire adjacent face IDs when conforming their shared edges. For a
whole terrain body, define a live connected-component selection from `grade.faces`
and re-resolve it after edits; do not assume the original heightfield side-face
selection still enumerates every replacement.

## Build a footprint solid

`terrain_footprint.params` contains a simple CCW `footprint` of 3–32 corners,
`top_plane: [z0, dx, dy]`, a `vertical_offset`, and a `material`. Concave outlines
are supported; holes and self-touching outlines are not. The bottom follows the
clipped represented terrain. The top follows the authored plane, which must lie
strictly above the terrain everywhere in the footprint. Boundary walls join the
two skins into one closed solid.

`vertical_offset` translates both skins. This allows construction clear of the
source terrain and later assembly placement back onto it. It is not extra solid
thickness. The operation appends a separate body and preserves its source terrain.
Source corner UVs, UV1, colors and shading interpolate onto the skins; side walls
receive their documented generated fields. Roles include `faces`, `top`, `bottom`
and `sides`.

## Build a profiled chain or T/Y network

`terrain_network.params` contains `nodes`, authored-index `edges`, a transverse
`profile`, `vertical_offset`, optional positive `thickness`, and optional `junction`.
A node has an XY `point`, positive full `width` and optional `turn` controls.
The graph is one connected tree with 2–16 nodes and at most one degree-three node.
It supports an open chain or one T/Y junction, not a general road network.

A turn's `radius` is the horizontal centerline radius; it must exceed half the
node width. `segments` samples the circular arc (1–16). The node width applies at
each sampled transverse station; rails connect these stations with straight
segments. Width between stations is therefore the width of that polygonal
approximation, not an exact continuous circular band. Straight connecting sections
interpolate endpoint widths. Nonstraight degree-two nodes require explicit turn
controls. Turn angles must exceed 1e-6 radians and are bounded to 150 degrees;
adjacent edges must have sufficient lengths for their trims.

The profile has 3–9 strictly increasing `fraction` knots spanning `[-1,1]`, with an
explicit zero knot. A knot's `height` is added vertically to represented terrain.
A chain traverses from its lowest-index end node. Positive fractions lie to the
left of that traversal, and negative fractions lie to its right.
Widths use horizontal distance; heights and optional shell thickness use vertical
distance. They are not distances along a terrain normal. Profiles can express
crowns, shoulders or raised drainage channels. Omitting thickness creates a sheet;
a positive thickness creates a closed body with the bottom vertically below it.

A degree-three node requires `junction: {"radius": ...}`. This radius trims the
incoming branches to shared ports; it must exceed half the junction node width.
Branched profiles must be exactly symmetric. A shared triangulated fan joins the
ports at the zero-knot center height. The bed continues into the center; triangles
between ports interpolate toward the outer rim. This is a bounded profiled
junction, not a promise of constant cross sections throughout its core.

The network is clipped to terrain triangles and audited as one connected oriented
top disk before optional bottom and walls are created. Overlap, folds, missing
terrain coverage and unsupported branching reject atomically. A channel above
terrain does not excavate the terrain underneath it. Excavation would require a
separate valid terrain edit.

New network faces start with material 0 and generated UV0; optional UV1/colors
are not copied onto the new body. Existing terrain fields remain unchanged.
Assign materials or additional fields explicitly downstream.

Use named `faces`, `top`, `arms`, `junction`, `bottom` and `sides` roles for downstream edits
and count-check every target. Keep authored graph indices distinct from generated
mesh IDs, and resolve named outputs again after regeneration. `junction` is empty
for a chain; `bottom` and `sides` are empty for a sheet. Check role cardinality
before using a positive-count downstream target.

## Persistence

Use [current-state checkpoints](current-state-checkpoints.md) to retain exact current
content without historical snapshots in the saved copy. This explicit policy
keeps the live session's undo, redo and replay intact. Reopened snapshots reject
retired request IDs and start new history at their saved revision.

## Verification

The [courtyard workflow](environment-courtyard.md) combines the operations and
current-state recovery on two frozen terrain/footprint cases. The retained report (`artifacts/terrain-site-modeling/verification.md`, archived)
records independent geometry checks and exact CPU/Metal meshes, IDs, assemblies
and GLB exports, with the supported scope kept explicit.
