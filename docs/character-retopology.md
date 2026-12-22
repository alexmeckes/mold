# Surface-constrained quad construction

`retopo_strip`, `retopo_bridge` and `retopo_patch` extend the
[character topology](character-topology.md) tools with authored strips, equal-count
loop connections and four-sided structured fills. They use an explicit immutable
`ReferenceSurface`. Only newly created vertices are projected; all existing source
positions, vertex IDs, faces, corner fields, materials, shading and edge seam/crease
values remain exact. Optimization remains paused.

Discover each operation with `describe_operation` and inspect its typed inputs with
`schema`. Resolve source boundaries and any secondary loop again at each document
revision or program regeneration. Consume named outputs or count-checked program
targets; do not persist generated IDs as construction dependencies. Reference face
IDs belong to the embedded reference snapshot, and every u64 ID requires lossless
serialization. See the [agent guide](agent-guide.md) for transaction and replay
contracts and the [character API guide](character-api.md) for related state.

## Reference and pin contract

Every selected boundary vertex is a fixed pin. Its nearest point on the explicitly
selected reference faces must be within `2e-6` times its smallest selected incident
edge length. A nearby surface layer does not move a pin. A reference projection
miss, off-surface boundary, absent/duplicate reference face or unsupported reference
rejects the complete operation. Reference selection, maximum distance and sampled
triangle limits are those of `ReferenceSurface`, documented in
[character topology](character-topology.md#construction-on-an-explicit-reference-surface).

Projection is nearest-point projection onto selected sampled triangles, with the
existing hit-triangle altitude and f32 representation audits. Projection batches
contain at most 1024 points. Final generated triangle edge lengths and altitudes
also bound coordinate conditioning (`1e8` times the smallest feature) and placement
error (`2e-6` times that feature). All generated quads have explicit stored diagonals
and receive ordinary geometry, topology, corner-field and whole-mesh intersection
validation. Final projection cannot invert a triangle relative to the unprojected
bridge/fill; fills must additionally remain positive along their authored projection
normal. Invalid candidates publish nothing.

These tools constrain vertices. An edge or quad interior can leave a curved sampled
reference between its projected vertices. They do not infer anatomy, choose loop
placement, resample mismatched boundaries, solve arbitrary poles or perform global
remeshing. Use sufficiently sampled, explicitly authored local patches.

## Connected strip

`character_retopology::extrude_strip(source, edges, params, reference)` accepts one
connected open chain or closed loop of `1..256` distinct boundary edges, each with
exactly one incident face. Branching, mixed owner winding and disconnected selections
reject. `StripParameters` contains:

- `anchor`: an existing selected vertex position, resolved uniquely within positive
  finite `anchor_tolerance`;
- `frontier`: one finite world-space position per ordered source boundary vertex.

The order follows incident source-face winding. An open chain's anchor must identify
its unique directed start; a closed loop's anchor chooses phase. An open chain of N
edges requires N+1 frontier points, and a closed loop requires N points without
repeating its start. Every point projects independently. Adjacent strip faces share
the same new frontier vertices, and one quad attaches to every source edge.

Material and shading inherit from each edge's owner. Each new quad receives a unit
UV0 chart; UV1 is generated with the same unit chart when its owner has UV1. Corner
colors duplicate the owner's corresponding boundary samples onto its new edge.
Existing discontinuities remain intact; new edges are seams with zero crease.
Existing source edge flags remain exact, including flags at the attachment.
Generated face ancestry identifies its one source owner.

Face roles `faces` and `strip` contain all new quads. `vertices.source` contains the
ordered pinned source vertices, `vertices.projected` the matching frontier, and
`edges.boundary` the reused selected edges. `edges.frontier` contains the new open
chain or closed loop and can drive another strip operation. At most 256 quads and
257 vertices are created per strip.

## Equal-count loop bridge

`character_retopology::bridge_loops(source, first, second, params, reference)` takes
two disjoint closed loops of equal count, each with `3..64` boundary edges.
`BridgeParameters` contains geometric `first_anchor` and `second_anchor`, a positive
finite `anchor_tolerance`, two cubic centerline `controls`, and `segments` in `2..16`.
Both anchors must uniquely identify one selected vertex within tolerance.

The first loop follows owner winding from its anchor. The second follows the reverse
of its owner winding while keeping its own anchor at index zero. Corresponding
indices connect; there is no nearest-phase guessing. Cubic centerline endpoints are
the source loop centroids, and the two controls are absolute world-space positions.
The existing [curved bridge](loop-connections.md) planner supplies the interpolation,
with unit bulge scale and zero twist; only its inserted ring vertices then project.
This reuses its source topology, precision, field and intersection checks, so a guide
bridge that is invalid before projection also rejects. There are at most 1024 new
quads and 960 new vertices.

New faces inherit material/shading from the corresponding first-loop edge owner.
Each has a unit UV0 chart. Corresponding owner pairs must agree on UV1 presence and
color presence. UV1 uses that unit chart, while colors interpolate the corresponding
endpoint edge samples by longitudinal parameter. Existing source edge policies
survive. New edges are seams; internal circumferential edges inherit the larger
crease of their corresponding source edges, and rails have zero crease. Each
quad's ancestry identifies both corresponding source owners.

Face roles `faces` and `bridge` contain the new quads. `vertices.first` and
`vertices.second` identify the pinned loops in correspondence order;
`vertices.inserted` and `vertices.projected` contain the new samples.
`vertices.ring_1`, `vertices.ring_2`, etc. identify individual inserted rings.
`edges.first` and `edges.second` identify the reused loop edges.

## Bounded four-sided fill

`character_retopology::fill_patch(source, edges, params, reference)` uses the existing
`NonplanarQuadFillParameters`: four geometric corner anchors, positive
`anchor_tolerance`, unit `projection_normal`, finite `bulge` and four `tangents`,
and explicit `material`. The [nonplanar quad fill](nonplanar-quad-fill.md) planner
retains its complete contract: one closed boundary of `8..256` edges, four ordered
corners, matched opposite side counts in `2..64`, Coons construction, additive guide
controls and positive projected triangle orientation. Matched opposite counts imply
an even boundary count; arbitrary even holes without this four-sided correspondence
are unsupported.

Only the `(nx-1)*(ny-1)` new interior samples project; every boundary vertex remains
exact. At most 4096 quads and 3969 vertices are created. The unprojected Coons patch
must already pass the underlying planner's geometry and intersection checks.
Source owners must uniformly have UV1 or uniformly omit it, and likewise for colors.
New faces are flat shaded, use the explicit material and a continuous unit grid UV0
chart, matching UV1 when present and opaque white generated colors when present.
Existing source edge policies and corner fields remain exact; new edges have default
unmarked seam/crease values. Every fill quad records all boundary owners as ancestry.

Face role `fill` contains the quads, `edges.boundary` the reused loop, and
`vertices.interior` plus `vertices.projected` the same new interior samples.

## Bounds and verification

Source meshes are limited to 4096 faces, 16384 vertices, 32768 edges and 16384 derived
triangles. Reference limits remain explicit and independent of source limits. None
of these planners modifies the reference snapshot or silently repairs topology.

The [focused model tests](../crates/mesh-model/tests/character_retopology.rs) check
independent area/position expectations, connected frontier continuation, closed-loop
strips, bridge incidence and correspondence, projected interiors, source retention,
corner fields, seam/crease transfer, off-surface pins and invalid input rejection.
Run from the workspace root with the pinned toolchain and lockfile:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo test --release --locked -p mesh-model --test character_retopology
```

These tests use the CPU reference recipe executor. Actual GPU validation is a
separate check; see [contributing](../CONTRIBUTING.md).

The retained topology acceptance report (`artifacts/organic-character-tools/topology-final/report.json`, archived)
records separate CPU reference and actual Apple M5 Pro/Metal construction runs
against a frozen CLI. Five complete mesh snapshots agree exactly and three GLBs
are byte-identical. The facial example retains three authored eight-quad rings
and adds two connected four-edge strips per feature: upper eyelid bands extend
toward the forehead and a lower lip band extends toward the chin. The result has
48 quads, 78 vertices and six boundary loops, with all original samples retained.
The separate reference and retopology shells appear together in a derived
context OBJ (`artifacts/organic-character-tools/topology-final/gpu/face/facial-context.obj`, archived);
this visualization does not weld the sheets to the bust. Independent bridge and
curved-reference fill fixtures check area, correspondence and projected positions.
All three workflows check request replay, native reopening and exports. The
six exported GLB validations (`artifacts/organic-character-tools/topology-final/glb-validation-summary.json`, archived)
report zero errors and warnings; informational unused tangent/UV notices remain.
