# All-quad bevel routes

`bevel_quad_route` replaces a bounded interior quad collar with a connected
all-quad strip, corner patches and optional progressive endings. It supports
nonbranching open paths and closed loops, including multiple topological turns.
Optimization remains paused. CPU planning precedes configured recipe execution;
CPU validation audits publication. GPU mode never silently chooses reference execution.

Discover the exact current interface with `describe_operation` or `schema`.
The existing connected, controlled and terminated bevel operations retain their
separate contracts.

## Controls and selection

Select one connected path of 2..64 distinct interior edges. A closed loop needs
at least three edges. Interior stations require complete oriented valence-four
quad collars. Opposite-edge traversal continues an arm; adjacent-edge traversal
creates a corner patch. At most 16 corners are supported; their neighborhoods
need at least three selected edges between corners and cannot share source faces.
Open corners need two selected edges before each endpoint and a full profile;
progressive pole pairs must stay clear. Branches, unsupported collar overlaps, marked selected
edges and incompatible source fields reject atomically.

`params.profile` is an odd 3..17-sample convex progressing sequence from `[1,0]`
to `[0,1]`; intermediate weights must be nonnegative and sum strictly below one.
`width` uses the controlled-bevel shape: either
`{"kind":"constant","width":0.15}` or a `stations` control with `linear` or
`smooth_step` interpolation. Widths measure physical travel along transverse rails,
not geodesic distance or analytic fillet radius. Numeric width-station distances
must match existing chain stations; vertex anchors are preferable after insertion.

`corner_support` contains at most eight strictly increasing radial support
fractions inside `(0,1)`. Empty support uses the compact patch. `pole_offset`
chooses one of two alternating boundary-vertex sets for the center spokes
(zero or one; three-sample patches require zero). `corner_bias` is finite in
`[-0.5,0.5]`: zero uses the mean of the lens boundary, negative values move toward
the incoming section midpoint and positive values toward the outgoing midpoint.
Its magnitude is the convex interpolation weight; colors use the same weights.
Support rings interpolate between that center and the fixed patch boundary.
Three-sample corner bias requires support rings. Routes without corners require
empty support and zero offset/bias. These controls change cage flow; they do not guarantee an unpinched subdivision
limit surface. Intersections, folds and insufficient clearance can still reject.

Open paths require both `start` and `end`, each shaped as
`{"length":4,"poles":[2]}`. Closed loops require both to be null or absent.
Lengths measure inward source arclength from deterministic endpoints. Each ending
uses `(profile_samples-3)/2` pole anchors, with the existing progressive-ending
station-separation and transition-clearance requirements. The route must leave
room for complete corner sections and opposed pole pairs. Insert source stations
before beveling when the initial sampling cannot express the desired anchors.
A pole is an inward numeric distance or `{"vertex": ...}`; direct operations
use a VertexId, named-selection edits use a selection name, and programs use an
exactly-one-vertex `Target`. Numeric distances deliberately do not snap to nearby
represented stations.

Face roles include `faces`, `bevel`, `shoulders`, `tips`, `transitions`,
`junction`, `corner_N`, `corner_support`, per-ring `support_N` and `profile_N`.
Corner numbering follows deterministic route traversal; support numbering follows
the authored fractions from inside to outside. Inspect
`vertices.poles_five`/`vertices.poles_three` for endings,
`vertices.corner_centers`/`vertices.corners` for patches,
`vertices.corner_poles_three`/`vertices.corner_poles_five` for measured local
corner valences, and
`vertices.width_stations` for generated profile-section vertices at width anchors
(the role can contain several vertices per anchor). Vertex/edge `profile_N`,
`rail_left`, `rail_right`, `corner_support` and per-ring `support_N` roles
expose flow. Open endpoints
are `vertices.start`/`vertices.end`; these are empty for loops. Named outputs
track entities and do not automatically become the entire connected body.

## Editable programs and recovery

The direct model operation is `Operation::BevelQuadRoute { edges, params }`;
named-selection edits and construction programs use `kind:"bevel_quad_route"`.
Programs retain geometric controls as f64 Scalars, including each profile weight,
width, ending length, numeric pole, support fraction and corner bias. `pole_offset`
is an integer. Primary edge targets must be count-checked within 2..64; each
semantic pole or width anchor independently requires exactly one vertex and is
resolved again during regeneration. Numeric entity IDs remain revision scoped;
clients must preserve u64 IDs losslessly.

Native checkpoints require `quad_bevel_routes_v1`, including route definitions
retained only in nested bodies, history or abandoned replay receipts. Preview,
replay, undo/redo and failure rollback follow the existing transaction contract.

The [basic route example](examples/bevel-quad-route.jsonl) constructs a straight
progressively terminated route, consumes its semantic bevel role and regenerates
its width. Run from the workspace root:

```sh
./target/release/mesh-cli run --reference < docs/examples/bevel-quad-route.jsonl
```

Check every JSONL response for `ok:true`. Process exit status alone does not prove
that all requests succeeded. Omit `--reference` to require actual GPU execution.

The collar requires uniform material/shading, coherent shared colors and consistent
optional attribute presence. At corners, quadrant 0/2 shoulders take bilinear samples in their own source
UV0/UV1 charts. Adjacent quadrant 1/3 shoulders keep their original source
corner UV0/UV1 while that vertex moves to the outer corner sample. Generated
bands and patches use unit charts; shared generated colors follow the shared
corner sample independently of UV charts. Outside attachments stay fixed.
Source limits are 16,384 vertices, 32,768 edges, 4,096 faces and 16,384 represented
triangles, with conservative generated-output preflight limits. f64 targets and
represented f32 geometry must satisfy the existing local precision, winding, fold
and final contact checks. This is bounded authored quad construction, not general
bevel-network meshing or automatic quad retopology.

## Curved forearm armor workflow

The [editable forearm plate](examples/quad-route-forearm.jsonl) starts from an
8-by-8 sheet with a 16-by-16 quad grid. It raises a closed rectangular border,
recesses a turning internal channel, and replaces both collars with routes.
The border uses three profile samples and compact quad corners. The channel
uses five samples, semantic width/pole anchors and progressive endings on both
ends of the same turning path. It then bends through 100 degrees, shells inward
with `quad_shell`, subdivides once and assigns smooth shading.

| Stage | Vertices | Edges | Quad faces |
| --- | ---: | ---: | ---: |
| Detailed cage, before and after bending | 413 | 792 | 380 |
| Quad shell | 826 | 1,648 | 824 |
| Subdivision | 3,298 | 6,592 | 3,296 |

Every stage remains quad-based. The program regenerates the channel corner bias;
its width controls are editable but narrower settings can fail the subsequent
shell's precision checks. It uses compact corners without support rings: denser
five-sample border patches and support rings were too tight for this thickness.
Separate model/GPU tests cover supported curved routes with rings, both corner
connection patterns and varying widths. Those tests do not imply every parameter
combination can be shelled. Local channel-transition pinching remains visible.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 scripts/verify_quad_bevel_routes.py --out artifacts/local/my-quad-route-forearm
```

Use a fresh output directory. The driver runs explicit reference and actual GPU
execution by default; `--mode reference` or `--mode gpu` selects one. It verifies
all-quad topology, closed rim cycles, ending pole valences, fixed outside boundary,
normal-offset shell positions, subdivision counts, parameter regeneration,
preview/replay, late rejection rollback, undo/redo and native continuation.
It compares all saved stage meshes and paired GLBs. Raw protocol/native histories
remain under ignored `artifacts/local/`; retain only selected evidence for review.

See the retained verification report (`artifacts/quad-bevel-routes/verification.md`, archived)
for measured topology, executor parity, export validation and visual limitations.
