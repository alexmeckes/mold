# Local profiled quad junctions

`quad_profile_graph` constructs a shared floor, profile walls and shoulders for a
bounded planar T, X or angled Y junction. Select the local face patch to replace
and a separate three- or four-arm source-edge star. Positive depth creates a rib;
negative depth creates a channel. Width and floor width control explicit footprint
contours, rather than the support of a sampled relief field.

This operation complements [sampled graph relief](quad-detail-junctions.md) and
[nonbranching bevel routes](quad-bevel-routes.md). It is a local junction template,
not an arbitrary network solver or an analytic fillet. Runtime optimization remains
paused. Topology planning and publication validation run on the CPU; construction
uses the configured reference or GPU executor without a silent fallback.

Discover the authoritative operation and selection types with
`{"command":"describe_operation","operation":"quad_profile_graph"}`.
Construction programs use independently count-checked face and graph targets;
resolve both against the current revision instead of caching generated IDs.

## Controls and selection

The direct Rust operation is `Operation::QuadProfileGraph { faces, edges, params }`.
Named-selection edits consume a face selection and a separate `graph` edge
selection. Program edits likewise use a face `target` and an independently resolved
`graph` target. The graph contains exactly three or four distinct edges sharing one
center. This version constructs one junction per invocation, not a multi-junction
network or arbitrarily segmented arms.

Controls are f64 values, with lossless Scalar expressions in programs:

- `width`: positive outer half-width of each arm.
- `floor_width`: positive inner half-width, strictly smaller than `width`.
- `depth`: nonzero signed displacement along the patch normal.
- `support`: up to eight strictly increasing fractions in `(0,1)` adding profile
  rings between the floor and outer shoulder.
- `max_displacement`: positive bound on the absolute normal displacement.

The floor lies at `depth`; the outer shoulder lies on the original plane. A support
fraction `t` places a ring at half-width
`floor_width + t * (width - floor_width)` and height `depth * (1 - t)`.
Support rings divide the straight wall profile; they do not create a rounded fillet.
Widths describe physical planar offsets from the arm lines. Junction corners use
offset-line intersections, and closed caps extend beyond source tips.

Select a connected disk of 1–256 ordinary consistently oriented planar quads.
Its boundary must have an even number of vertices, at least three times the arm
count and at most 64. The graph center is interior to this patch. Adjacent arm
angles lie between 0.35 and pi radians; each arm is at least three outer half-widths
long. Available collar clearance is also bounded; unsuitable patches reject
instead of altering surrounding faces to make the template fit.

The patch must have uniform material and shading, coherent shared corner fields,
and consistent optional UV1/color presence. Retiring marked interior seams or
creases is unsupported. Generated fields are interpolated from the source patch;
outside face records, corner fields and attached vertices remain unchanged.

## Caps, mouths and locality

An interior arm ends in a square cap. At a contour half-width `w`, its cap extends
`w` beyond the source leaf along the arm. The graph leaf is therefore a centerline
control, not an exact cap endpoint. Offset contours define the linear wall between
the floor and shoulder; generated quads declare their triangulation explicitly.

At most one arm per invocation can open through the actual sheet boundary. A leaf
on that boundary requests the mouth automatically. Its two neighboring boundary
segments must form a straight line transverse to the arm, with both neighbors
farther from the leaf than `width`. No outside face may touch the leaf. Mouth
patches need at least `3 * arm_count + 1` boundary vertices, still with even parity.
The original leaf is retired, and those two boundary edges are replaced by the
explicit floor and wall cross-section. Other boundary vertices and outside faces
stay fixed. Marked seam/crease policies on the two retiring mouth edges reject;
they are never silently discarded. Selecting an interior patch edge does not create
a sheet opening.

The source budgets are 4,096 faces, 16,384 vertices, 32,768 edges and 16,384
triangles. Conservative generated-output preflight limits are 8,192 faces and
32,768 vertices/triangles. A bounded search tries at most 256 contour sampling
distributions; it may reject a geometrically plausible patch if no supported quad
correspondence passes. It prefers layouts with convex floor quads, allowing
collinear contour stations. If none fits within that search, it retains the first
valid layout; constrained mouths can therefore contain concave floor quads.
The central floor uses a shared fan and can have a higher
valence pole; this is not automatic retopology or a guarantee of unpinched finite
subdivision. Original f64 and represented f32 targets must pass precision and fold
audits, followed by full surface validation.

## Editable construction

Use named output roles for subsequent edits, and query the whole connected body
when bending or shelling it: `faces` denotes the replacement patch, not every face
in the component. Width changes regenerate the profile from its semantic targets.
Preview, replay, undo/redo and native continuation follow the document transaction
contract. Native persistence requires `quad_profile_graphs_v1`, including uses in
retained history and abandoned replay records.

Face roles are `faces`, `floor`, `walls`, `shoulders`, `junctions`, `caps` and
`mouths`. `junctions` is the shared floor fan; `caps` is the cap-facing wall subset,
and `mouths` contains faces incident to the opening. Consecutive wall bands have
`profile_N` face roles. Vertex/edge `profile_N` roles instead identify the contour:
zero is the floor, followed by support contours and the outer shoulder. Zero-based
`support_N` vertex/edge roles alias the authored intermediate contours.
`vertices.junctions` contains the shared floor center. Vertex/edge `boundary` roles
describe the actual replacement patch perimeter, including the new mouth chain;
vertex/edge `mouths` isolate that chain. Document selections prefix vertex and edge
roles with `vertices.` and `edges.`. Empty roles indicate absent features.

See the [forearm program](examples/profiled-forearm.jsonl). The acceptance driver
uses fresh output and checks explicit CPU and actual GPU execution separately:

```sh
python3 scripts/verify_quad_profile_graph.py --out artifacts/local/my-profiled-forearm
```

The example trims an exact unit grid to an 8-by-10 panel, shapes a raised perimeter
rim, and locally inserts a recessed X, a raised T and a T channel opening through
the right boundary. The junctions use outer half-width `0.3125`, floor half-width
`0.1875` and depth magnitude `0.0625`. It marks the floor and shoulder contour rails
with binary creases, bends the panel, shells inward by `0.125`, and applies one
finite Catmull–Clark pass. Floor spokes and the surrounding panel remain smooth;
the 90 authored sharp edges propagate to 180 front/back shell edges. Untouched
source faces receive explicit diagonals so shell-normal expectations are unambiguous.
The bend's authored angle is
100 degrees over length 16; the selected source-axis span is 8, producing a
50-degree wrap. The example has no intermediate wall support rings; focused model
and GPU tests separately cover support spacing and a genuine 120-degree Y.

Downstream bending, shelling and finite subdivision retain their own precision,
contact and resource limits. Profile construction does not guarantee that every
width/depth/thickness combination can be shelled or subdivided without rejection.

The recorded forearm verification (`artifacts/quad-profile-graphs/verification.md`, archived)
includes independent geometry checks, CPU/Metal comparisons, native continuation
and reviewed snapshots.
