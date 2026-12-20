# Flexible quad connections

These two modeling primitives extend the existing authored fill and fixed 2:1
bridge. They generate bounded quad layouts while retaining existing boundary
vertices. They do not infer anatomy, choose an optimal edge flow or perform general
automatic quad retopology. Optimization remains paused.

## Adaptive bridges

`adaptive_quad_bridge` joins two disjoint, oriented open boundary loops. Each has
4..64 edges; counts must have the same parity and the larger must be at most twice
the smaller. This includes 8↔12 and 10↔14. Counts alone do not guarantee geometric
compatibility: folds, collapsed corners, bad correspondence and intersections reject.

Direct operations take `first`, `second` and `params`. The parameters are
`first_anchor`, `second_anchor`, positive finite `anchor_tolerance`, and optional
`transition_starts`. Each anchor selects the uniquely nearest boundary vertex
within tolerance. Correspondence follows the first loop's source winding and
reverses the second loop while retaining its anchor.

For coarse count `n` and fine count `m`, `k=(m-n)/2` sectors consume two coarse
edges and four fine edges. Remaining sectors use one edge from each side. Unequal
counts add an intermediate ring of `m` vertices and `n+k+m` quads. Equal counts
produce `n` quads without new vertices. For 8↔12 this is 22 quads and 12 vertices. The maximum is 127 new quads
for 62↔64.

`transition_starts` controls pole locations. Omit it or use `[]` for deterministic
starts `floor(i*n/k)`. Otherwise provide exactly `k` distinct starts between zero
and `n-2`, with no overlapping two-edge sectors. Sectors cannot cross the anchor.
Indices address the anchored, aligned coarse traversal; when the second loop is
coarse its traversal has been reversed. Input array order does not affect sectors.
For 8↔12, `[0,4]` and `[1,5]` produce different pole placements.

Intermediate vertices interpolate coarse edge samples toward corresponding fine
vertices at fraction 1/2, except each transition's middle fine vertex at 5/8.
This is sampled geometry without tangent matching. The `coarse_poles` role names
coarse vertices gaining extra connections; their final valence also depends on
source topology. Generated `fine_poles` have valence three.

Source faces, endpoint positions and existing edge policies remain exact. All
incident owners must share material/shading, each optional UV1/color channel must
be present on all or none, and shared owner vertices must have coherent colors.
Generated quads get separate unit UV0 charts, matching UV1 when enabled, and colors
interpolated with the geometric weights. New edges are seams with zero crease.
Every new face records all incident owner faces as ancestry.

Face roles: `faces`, `bridge`. Vertex roles: `first`, `second`, `inserted`,
`transition`, `coarse_poles`, `fine_poles`. Edge roles: `first`, `second`.

## Guided generated fills

`guided_irregular_quad_fill` fills one open boundary using three through five
quad-grid sectors meeting at a central vertex. Direct operations take `edges`
and `params`; no authored quad-index array is needed.

Required parameters are `boundary_anchor`, positive finite `anchor_tolerance`,
unit `projection_normal` (length error at most 1e-4), `spoke_lengths`, `iterations`,
`tolerance` and `material`. Optional `center` is a hard position for the central
vertex; optional `reference` supplies an embedded surface and selected faces.
Exactly one boundary vertex must lie within anchor tolerance. Fill traversal is
opposite the adjacent source-face winding and must face the projection normal.

Each spoke length `r_i` is an integer 1..8; there are 3..5 spokes. The boundary
must contain exactly `2*sum(r_i)` edges, at most 64. Sector `i` has
`r_i*r_(i+1)` quads, with at most 64 quads and 64 interior vertices overall.
Starting at the anchored first spoke endpoint, the boundary traverses `r_(i+1)`
edges to the sector's outer corner and then `r_i` edges to the next spoke endpoint.
This ordering matters for unequal spoke lengths. The central vertex has valence
three, four or five; all other generated interior vertices have valence four.

Positions use fixed-boundary Jacobi neighbor averaging. The optional center stays
exact; without it the center is also solved. An optional reference projects only
free interior vertices after each update, within positive finite `max_distance` (at most 1e6). Boundary and
hard-center vertices may lie off that reference. `iterations` is 1..4096;
`tolerance` is in (0,1] and bounds the fresh fixed-point residual on the final
represented geometry, divided by the shortest boundary edge. Nonconvergence rejects.
This graph solve is not a curvature or subdivision-surface optimizer.

Output quads must be strictly convex in the requested projection with valid
orientation, disk connectivity and no intersections. Existing vertices, edges,
faces and corner fields remain exact. Generated faces use the explicit material,
flat shading and normalized planar UV0. Matching UV1 and opaque white colors are
added only when the corresponding source-owner optional channel is enabled.
Adjacent owners must have consistent optional channel presence. New faces record
all boundary owners as ancestry.

Face roles: `fill`, `patch`. Vertex roles: `boundary`, `interior`, `center`,
`poles_3`, `poles_4`, `poles_5`. `poles_4` contains regular valence-four interior
vertices as well as a four-spoke center. Edge roles: `boundary`, `interior`.

## API, limits and execution

Both operations have direct Rust/JSON operations, named-selection wrappers and
editable program operations. Selection bridges name a separate `second` edge
selection. Programs use independently count-checked first/second edge targets;
both resolve again after regeneration. Geometric controls accept `Scalar`
parameters; spoke counts, sector starts, iteration counts and embedded reference
surfaces are static. Document outputs prefix vertex and edge roles with
`vertices.` and `edges.`. Use named outputs and semantic targets, not generated IDs.

Discover the exact input shape with `describe_operation` and `schema`. Native
persistence requires `flexible_quad_connections_v1`, including operations retained
only in history or abandoned request receipts. Preview, commit, replay, undo/redo
and failed-edit rollback follow the normal document transaction contract. Failed
edits publish no geometry or history; the ID allocator can still advance to
reserve planned IDs, so compare published state rather than checkpoint bytes.

Both source meshes are bounded by 4,096 faces, 16,384 vertices, 32,768 edges and
16,384 triangulation triangles. Bridge output limits are 16,384 faces and 65,536
vertices; guided-fill output limits are 4,096 faces and 16,384 vertices. Optional
references use the source budgets and 1..1,024 selected faces producing at most
2,048 triangles. Original computed
f64 targets and final f32 geometry undergo feature-relative precision checks:
coordinate magnitude at most 1e8 times feature scale, rounding error at most 2e-6
times scale. Tiny features or distant coordinates can reject otherwise valid counts.

Topology generation and harmonic placement run on the CPU. The configured recipe
executor constructs the result, with CPU publication validation; actual GPU mode
does not silently fall back to reference execution. No scaling claim is made.

## Editable combined example

The [runnable JSONL example](examples/flexible-quad-connections.jsonl) builds two
open tubes, bridges their 8- and 12-edge rims, then caps them with four-spoke and
three-spoke generated fills. It regenerates the complete closed quad form after
changing both radii. This is a topology acceptance fixture for limb/armor modeling,
not a finished character asset.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release -p mesh-cli
./target/release/mesh-cli run --reference < docs/examples/flexible-quad-connections.jsonl
# Use actual GPU execution by omitting --reference.
```

Read every response: all seven should have `ok:true`. The transition has 22 faces;
the complete closed mesh has 78 quad faces. Existing
[authored irregular fills](irregular-quad-fill.md) remain appropriate for custom
connectivity, and the [fixed 2:1 bridge](quad-transition-bridge.md) remains supported.

See the retained verification report (`artifacts/flexible-quad-connections/verification.md`, archived)
for the CPU/Metal workflow, independent geometry checks and full regression result.
