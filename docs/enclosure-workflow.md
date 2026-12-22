# Enclosure workflow: bounded modeling through engine queries

This milestone exercises an adaptive JSONL editing session, not another timing
experiment. Optimization remains on hold. The enclosure is a reviewable case for
GPU construction, spatial rejection, semantic queries, attributes, document
recovery and an imported continuation.

## Geometry and architecture boundary

The case starts from a `4 × 3 × 2` box. It insets the upward-facing polygon by
`0.25`, then extrudes the inset cap downward by `1.25` to form a cavity floor.
A supported outer bottom edge receives a true `0.1` edge bevel. The resulting
closed surface has the analytical volume:

```text
24 - (3.5 × 2.5 × 1.25) - (0.5 × 0.1² × 4) = 13.0425
```

The bevel replaces both endpoints with four weighted source-position recipes,
clips the four incident faces and adds a chamfer strip. It is not an inset with
a different name. Width is distance along the **orthogonal neighboring edges**.
The supported case has one convex interior edge, exactly three incident edges and
faces at each endpoint, pairwise orthogonal incident edge directions within a
normalized dot tolerance of `1e-5`, and orthogonal adjacent face planes. Width must
be positive, finite and less than half every neighboring edge length. Protected
seam/crease neighborhoods, concave edges, sheared endpoint frames and unsupported
valence reject. The enclosure's bottom outer edge satisfies this contract; an
upper edge affected by the inset may not.

CPU code owns logical selections, persistent IDs, topology planning, triangulation
and independent candidate checks. GPU shaders evaluate position recipes and
construct polygon corners/attributes. Actual output is read back, then checked
before document publication. New bevel positions use two source terms; they are
not uploaded as a CPU-baked output mesh. Edge metadata remains logical host data.
This is a hybrid correctness path with useful device construction, not a claim
that queries, import, validation or complete history run on the GPU.

Materials can be assigned to face sets, seam/crease flags to edge sets, and UVs to
one ordered polygon boundary through `set_material`, `set_edge_attributes` and
`set_corner_uvs`. Corner count, finite values, persistent IDs and crease range
`[0,1]` are checked. Bevel output roles are `bevel_faces`, `modified_faces` and the
usual `created` vertex role. Face ancestry points from each output face to its
source face(s). Modified faces retain identity; removed edge/endpoints retire.

## Engine queries

Selections can be resolved from current logical geometry rather than hard-coded
IDs. All results identify their document and revision. A document `select_query`
command persists the query as command intent for replay; its resolved selection
still binds to the published revision's persistent entities.

| Query | Meaning |
| --- | --- |
| `normal` | Logical face normals within a direction/dot threshold |
| `material` | Faces carrying one material ID |
| `connected_faces` | Shared-boundary connectivity from seed faces, optionally stopping at material changes |
| `boundary_loops` | Ordered open boundary loops |
| `sharp_edges` | Dihedral threshold with explicit boundary inclusion |
| `face_bounds` | Polygon AABB intersects/is contained by a box; not exact polygon clipping |
| `ray_cast` | Closest surface hit, persistent face and derived triangle |
| `nearest` | Nearest surface point, persistent face and derived triangle |
| `intersections` | Bounded exact surface-contact diagnostics |

The spatial index is an owned deterministic BVH over derived triangles. Rebuild it
when geometry changes; an old index cannot follow a mutable document implicitly.
Ray and nearest queries use approximate `f64` arithmetic and report coordinates and
distances accordingly. Their hit data marks `approximate` and `boundary_fallback`;
a nearest query may use a boundary-point fallback for an ill-conditioned triangle
rather than return a NaN or claim a certified exact distance. Ties resolve deterministically by face/triangle identity.
Query points are finite and within the model's `f32` coordinate domain; rays require
a finite nonzero direction.

Intersection rejection is a different contract. Candidate AABBs include touching
bounds, then exact integer dyadics and rational intersection points test the
represented finite `f32` triangles. Only contact on the triangles' actual shared
persistent-ID point/edge is allowed. Crossing, coplanar overlap and coincident
unwelded contact reject, including adjacent triangles that overlap beyond their
shared simplex. This is geometric surface-contact rejection, not a solid boolean
or inside/outside volume classifier.

`validate_topology` retains the structural/orientation/fan checks. The modeling
path's `validate` additionally rejects spatial intersections. This strengthens
logical modeling publication; it does not change the historical triangular
benchmark's `mesh_core` validation policy. Limits are one million derived triangles,
two million overlapping broadphase pairs, and up to 64 deterministic intersection
diagnostics. Exhausting a work budget returns `Unsupported`; it never certifies an
unchecked remainder. One diagnostic already proves rejection.

## JSONL commands and errors

Build the session executable and drive it through standard input:

```sh
cargo build -p mesh-cli
cargo run -p mesh-cli -- run < commands.jsonl
```

`run --reference` selects the oracle explicitly. The default requires a real GPU;
there is no fallback on initialization or execution failure. Existing `demo --out`
remains the smaller box/extrude/inset example. The enclosure session is an agent
workflow through `run`, not a separate Rust subcommand.

Read-only requests include:

```jsonl
{"command":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}}
{"command":"query","query":{"kind":"sharp_edges","minimum_angle_degrees":45,"include_boundary":false}}
{"command":"ray_cast","origin":[0,0,5],"direction":[0,0,-1]}
{"command":"nearest","point":[0,0,0]}
{"command":"intersections"}
```

The editing agent inspects those results, binds named selections and supplies the
current `expected_revision` for a mutation. It observes a rejected edit's unchanged
revision, then chooses another operation. Prepared transactions expose a private
preview/token; commit checks document identity and base revision. Undo/redo restore
full content snapshots and advance revision, while the allocator high-water mark
never moves backward. Checkpoints include selections, outputs, provenance, history
and replay receipts. Save/reopen and explicit OBJ import are separate operations.

Errors remain JSON results. A rejected geometric operation carries machine code
`geometric_intersection`, face/triangle IDs and contact kind; an operation failure
also identifies its operation index and targets. Other codes distinguish invalid
geometry, unsupported operations, stale revision, request conflict and execution
failure. The published document remains unchanged on rejection. These diagnostics
help the agent choose a smaller displacement or another region instead of treating
an invalid edit as successful.

Geometric failure IDs are scoped to the unpublished candidate. Their allocation
range is reserved even when preflight rejects, so a successful retry cannot reuse
an ID exposed by a rejected candidate. Actual GPU readback validation preserves
the same structured error type through the document adapter. Import diagnostics
instead identify an unpublished import namespace, not the current document.

## Explicit OBJ import

`import_obj` replaces the current document only after successful parsing and full
validation; it also clears old pending previews. Import is host-side ingestion,
not GPU geometry execution. Subsequent edits again use the selected execution
backend. The default options are:

```json
{"units_scale":1.0,"coordinate_bound":1000000.0,"max_rounding_error":0.00001,"triangulate":false,"repair":"reject"}
```

Positions are scaled in `f64`, then checked against the coordinate and absolute
rounding-error bounds before conversion to `f32`. Polygon boundaries, per-corner
texture coordinates and material names/IDs are retained. Missing UVs explicitly
receive `[0,0]` with a diagnostic. Authored normals, groups, smoothing groups and
external MTL references have explicit dropped/not-loaded diagnostics; no external
files are fetched. Positive and relative OBJ indices are checked. Unsupported
records, malformed corners, invalid topology and surface intersections reject.

Repair is never implicit. The default `reject` policy does not weld. Explicit
`repair:"weld_exact"` merges positions with exactly equal represented `f32`
coordinates **after** units scaling and checked conversion, treating signed zeros
as the same weld key. It is not tolerance welding. The first source vertex ID
survives; merged IDs remain reserved and are reported in `welded_vertices` and
per-merge diagnostics with source/destination identity and source line. Face-corner
UVs and material assignments remain intact. No faces are silently deleted: full
validation rejects collapsed polygons, nonmanifold fans and intersections caused
by a proposed weld.

The input text bound is 16 MiB, each line is at most 1 MiB, and positions/texture
coordinates/normals/faces have 100,000-item bounds. The resulting model still obeys
its 3–64-corner polygon bound. `triangulate` explicitly converts accepted logical
polygons to triangles; it does not relax the model's input validity requirements.
Import reports preserve source line/entity mappings where available. Errors carry
line, condition, message and optional source/persistent entity identity.

Additional ingestion bounds are 200,000 nonempty records and 4,096 material names.
Metadata warnings are capped at 1,024 with a truncation notice and suppressed count;
required weld mappings remain explicit and are bounded by source vertex count.
Explicit triangulation checks the 100,000 output-face budget before expansion.

## Review and tests

The completed milestone's verification record (`artifacts/enclosure-agent/verification.md`, archived)
includes test logs, replay accounting, geometry checks and a viewer capture.

The actual adaptive controller is retained and can be rerun:

```sh
cargo build -p mesh-cli
python3 artifacts/enclosure-agent/driver.py
```

It uses the GPU-default JSONL session and records
`commands.jsonl` (`artifacts/enclosure-agent/commands.jsonl`, archived),
`responses.jsonl` (`artifacts/enclosure-agent/responses.jsonl`, archived),
`report.json` (`artifacts/enclosure-agent/report.json`, archived),
`document.json` (`artifacts/enclosure-agent/document.json`, archived),
`document.obj` (`artifacts/enclosure-agent/document.obj`, archived) and
`document.html` (`artifacts/enclosure-agent/document.html`, archived). The report retains
attempt accounting rather than hiding a controller assertion/retry.
Review both the actual backend string and the returned artifacts;
the viewer is an inspection surface, not an editing runtime. Do not interpret an
explicit reference run as GPU execution.

```sh
cargo test -p mesh-model
cargo test -p mesh-document
cargo test -p mesh-gpu --test enclosure -- --test-threads=1
```

The independent actual-GPU enclosure test compares every operation with the CPU
recipe oracle, including persistent IDs, face/corner attributes and edge metadata.
It checks bounds, the analytical volume, valid publication, and rejection of a
forged post-plan cavity floor crossing the box bottom. CPU regressions cover the
sheared bevel rejection, width/protection/valence limits and strict attribute edits.
Spatial tests compare BVH candidates to brute-force boxes and exercise exact
crossings, legal shared simplices, coplanar/unwelded contacts, translations, tiny
coordinates, queries and explicit budgets. This evidence establishes bounded
correctness coverage; it makes no performance claim.
