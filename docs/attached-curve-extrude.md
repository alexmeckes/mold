# Attached extrusion along a curve

`extrude_along_curve` extends one existing planar boundary through one or more cubic
Bezier spans. It reuses every root vertex and edge and publishes an open frontier
for subsequent modeling. It operates on the existing connected surface; the
independent [`multi_sweep` constructor](curved-surface-detailing.md) constructs a new
profile instead. Optimization remains paused.

Discover the typed direct and selection contracts with
`{"command":"describe_operation","operation":"extrude_along_curve"}`. Programs use
a count-checked edge target and scalar controls; regenerate from semantic queries
or named roles instead of retaining generated IDs. References are revision scoped;
clients must preserve lossless u64 IDs. See the [agent guide](agent-guide.md) and
[program guide](parameterized-modeling.md).

The direct operation has this shape (`edges` are illustrative current-revision IDs):

```json
{"kind":"extrude_along_curve","parameters":{"edges":[6,7,8,9],"params":{"up":[1,0,0],"spans":[{"control_points":[[0,0,0],[0,0,1],[0,0,2],[0,0,3]],"segments":4,"scale":[[1,1],[1,1],[1,1],[1,1]],"twist":[0,0,0,0]}]}}}
```

Selection operations omit `edges`; program edits use `params` with parameterized
scalar controls. `segments` remains an integer sampling count.

## Boundary, frame and sampling

Select 3–64 distinct edges forming one simple connected closed boundary. Each edge
must have exactly one incident face; branches, disconnected loops, open chains,
mixed winding and manifold interior edges are rejected. The boundary must be
planar to `1e-6 * smallest_final_feature` (defined below). Source winding orders each ring and determines
side orientation independently of selection order. Existing source faces, positions
and edge metadata remain intact.

The path begins at the arithmetic mean of the boundary vertices, within
`1e-6 * smallest_final_feature`. Its initial tangent must be normal to the boundary
plane, with absolute unit-vector dot at least `1-1e-6`; every root point's
axial residual along that tangent must also be at most
`1e-6 * smallest_final_feature`. `up` is explicit: its
projection into the initial section plane defines the section X axis. Its
perpendicular projection must exceed `1e-8` of its length. The section Y axis is
`cross(path_tangent, section_x)`. This frame measures the existing boundary's
coordinates, including arbitrary polygon shapes and nonuniform vertex spacing.
Initial scale must be exactly `[1,1]`, and initial twist exactly zero, so the source
boundary is the unmodified root.

Choose 1–16 spans, each with 2–128 intervals, at most 256 intervals overall and at
most 8192 generated vertices/side faces. Adjacent spans share one position, scale
and twist endpoint and require aligned endpoint unit tangents (dot at least
`1-1e-6`). Each span has four cubic position controls, four positive anisotropic
scale controls and four twist controls in radians. All controls must be finite;
twist controls are bounded to ±32π. Scale and twist are cubic Bezier values at each
sample. Sampled tangent lengths must exceed `1e-8 * longest_span_control_edge` to bound
normalization conditioning. Repeated sampled centers, zero sampled tangents, sampled turns of 90° or
more, and twist changes greater than π/2 per interval are rejected.

The section frame uses minimal parallel transport between successive sampled
tangents. Scale applies along the transported X/Y axes, followed by twist about
the tangent. New points use source-relative displacement, preserving the exact
represented root. Spans share their junction ring. Each interval produces quads
with an explicit stored diagonal. Guarantees concern the sampled polygon mesh;
there is no claim about intersections between unsampled cubic locations. The
frontier remains open and is never implicitly capped or welded to the root.

## Attributes and outputs

Each generated side inherits its incident root face's material and shading, with
that face in provenance. UV0 is an independent unit quad chart; UV1 receives the
same chart only when that root owner has UV1. Corner colors copy the two source
edge endpoint samples along the entire side strip. Optional channels follow each
owner individually. All generated side edges are UV seams. Corresponding edges
on every new ring inherit the root edge's crease; existing source seam/crease
metadata, corner fields and optional channels are preserved exactly.

Face roles `sides` and `side_faces` contain all generated sides; `span_1` through
`span_N` group them by the owning path interval's span. Edge roles `root`, `top`
and `frontier` identify the existing root and new terminal boundary. Vertex roles
`top` and `frontier` identify the terminal ring; `ring_1` through `ring_N` identify
new sampled rings. Document names include entity prefixes, for example
`curve.edges.frontier` and `curve.vertices.ring_3`.

## Precision and failure behavior

Before expensive validation or cloning, bounds check the source and sampling.
The source is limited to 4096 faces, 16384 vertices, 32768 edges and an exact
estimate of 16384 derived triangles. Candidate spatial work limits also apply.

The boundary centroid sums offsets relative to its first vertex. Root checks
first use the shortest root edge to stabilize frame construction, then recheck
plane residual, initial tangent axial residual and center/start mismatch against
the final smallest feature before publication. All positions and frames are
evaluated in f64 before conversion to f32. The
representation audit uses the smallest final local feature: root edges, every
new ring edge, every vertex's sampled displacement, and triangle altitudes
of both possible generated quad diagonals. This includes the last interval and thin
scaled terminal sections. Original path controls and root coordinates must be
within `feature * 1e8`; each original f64 target must fit that coordinate bound
and round to f32 with error at most `feature * 2e-6`. Controls and positions can
therefore be rejected despite being finite when the requested sampling is too
small or too remote. Use nearby coordinates and deliberate sampling.

Complete candidate validation rejects degeneracy, invalid folds, nonmanifold
links, and spatial contacts with the source, the generated strip or unrelated
geometry. Planning leaves the source unchanged; document transactions publish all
or none. `--reference` explicitly selects CPU diagnostic recipe execution. GPU
execution uses its configured adapter with no silent CPU fallback.

## Runnable editable example

Run [attached-curve-extrude.jsonl](examples/attached-curve-extrude.jsonl) in a fresh
session. It creates a two-span attached tube, consumes its named frontier for a
further extrusion, and regenerates the construction after changing terminal scale.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/attached-curve-extrude.jsonl
```
