# Precise boundary connections

Optimization is paused. These opt-in f64 operations open and cap mesh boundaries,
refine existing boundary edges, connect matched loops, and explicitly stitch
paired seams. They operate inside precise documents and feature stacks, separate
from ordinary Scalar programs. Discover `precise_open_boundary`,
`precise_cap_boundary`, `precise_resample_boundary`, `precise_bridge_loops` and
`precise_stitch_loops` with `describe_operation`; discover `precise_apply` or
`precise_prepare` with `describe_command`, or inspect the complete `schema`.

The [annular-cap example](examples/precise-connections.jsonl) constructs a square
hollow tube, opens its lower annular cap, restores that cap, and edits the source
height through the live precise stack:

```sh
target/release/mesh-cli run --reference < docs/examples/precise-connections.jsonl
```

The retained connection acceptance (`artifacts/precise-connections/README.md`, archived)
passes all four frozen cases and 24 baseline/changed/returned stages on explicit
CPU reference and actual Apple M5 Pro / Metal, with exact paired meshes, fields,
roles, immutable sources, GLBs and normalized requests. The
complete report (`artifacts/precise-connections/summary.json`, archived) records the bounded
scope. The earlier constructor intake (`artifacts/precise-constructors/README.md`, archived)
intentionally retained five separated components; that historical result is not
a current joined-duct limitation. The new workflow joins its original three duct
parts while preserving the exact accepted sources and parameter cycle.

## Targets, ordering and correspondence

`open_boundary` takes a count-checked face target. The other operations take a
count-checked edge target containing complete free boundary loops. Each loop has
3–128 corners; anchored operations accept 1–256 selected edges and 1–16 exact
finite coordinate anchors. Edges must have exactly one incident face. Partial,
branching, touching or ambiguous loops reject. Anchor coordinates identify an
existing vertex exactly, without nearest-point matching or tolerance snapping.
Each anchor chooses one loop and its starting vertex; the anchor-array order
chooses the loop order. The remaining faces determine directed boundary traversal.
References and IDs remain revision-scoped; preserve u64 values losslessly.

A bridge or stitch has a separate immutable `second` edge target. Its first and
second anchor arrays declare paired loops with equal corner counts. The second
loop reverses direction before pairing. `seam_offsets` is empty for zero offsets,
or contains one explicit in-range offset per pair. Pairing is therefore
`second[(offset - i) mod count]`, relative to its declared anchor. No cyclic
alignment, nearest loop, hidden resampling or best-fit seam is inferred.

In a feature, use `operation: "open_boundary"`, `"cap_boundary"`,
`"resample_boundary"`, `"bridge_loops"` or `"stitch_loops"`, its `params`, and
the primary `target`. Bridge/stitch also contain `second` in the operation.
The individual actions are `edit_open_boundary`, `edit_cap_boundary`,
`edit_resample_boundary`, `edit_bridge_loops` and `edit_stitch_loops`, each with
feature `name` and complete `params`. They also work inside `edit_batch`.
Target expressions, operation kind and anchor-array lengths stay fixed. Complete
parameter edits can change anchor values/order and explicit seam offsets. Feature
order and stitch placement policy remain immutable; coupled source-path and exact-anchor changes require one batch.

## Operations and attributes

| Operation | Complete parameters | Behavior |
| --- | --- | --- |
| `open_boundary` | `{}` | Remove 1–256 unique live faces and their corner fields. Keep every original vertex, ID and coordinate bit, including vertices that become isolated. Rebuild live edges and expose the new boundary loops. There is no implicit orphan cleanup. |
| `cap_boundary` | `anchors`, `material`, `shading` | The first anchored loop is the outer boundary; subsequent loops are holes in that same planar cap. Boundaries must share a plane within the source-loop feature scale times `1e-10`. Triangles oppose the remaining boundary winding. |
| `resample_boundary` | `anchors`, `count` | Each selected loop receives the same total count, an integral 1–8 refinement of its original corner count, at most 128. Keep original corner IDs/coordinate bits and subdivide their existing edges. Refine every incident represented triangle conformingly, retaining a warped quad's physical diagonal internally. A multiplier of one still retessellates affected quads into their represented triangles. |
| `bridge_loops` | `first_anchors`, `second_anchors`, `seam_offsets`, `material`, `shading` | Add one quad strip per declared loop pair, without moving its endpoints. A quad is `[first[j],first[i],second[i],second[j]]` with physical diagonal `ZeroTwo`. Multiple outer/inner pairs can connect hollow parts atomically. |
| `stitch_loops` | `first_anchors`, `second_anchors`, `seam_offsets`, `placement`, `max_displacement` | Rewire paired second-loop vertices to first-loop IDs atomically. Placement is `exact`, `first`, `second` or `midpoint`; displacement from both original vertex sets must stay within the finite declared bound in `[0,1e6]`. Conflicting seam crease weights, collapsed edges or changed topology guards reject. |

`exact` requires already identical coordinates; it does not relax source contact
validation. `first` keeps the first coordinates, `second` uses the second
coordinates with first IDs, and `midpoint` uses authored f64
`p + (q - p) * 0.5`. Moving retained vertices creates audited position recipes.
Neither a displacement allowance nor exact anchors authorizes fuzzy welding.
A retained motion certificate binds each kept/removed ID and both original
coordinate bit patterns to the immutable operation source and welded topology.
Planning and post-execution publication compare squared Euclidean displacement
from the actual decoded kept vertex to both original endpoints using exact dyadic
arithmetic. An in-bound recipe error cannot excuse crossing the declared motion
bound, and a rounded square root cannot hide an excess. Native recovery rechecks
the source binding and the decoded certificate.

Resampling transfers material, shading and original corner fields to its child
triangles, interpolating UV0, UV1 and colors through the existing represented
source triangles. It does not project samples to a circle or smooth the surface.
New f64 affine samples, including thirds, have a bounded represented-surface
residual; no analytic zero-distance assertion replaces the decoded audit.

Caps create independent unit-triangle UV0 charts. If UV1 is present consistently
on the boundary, each cap triangle receives the same unit UV1 chart. Colors must
be present consistently and agree exactly at each incoming/outgoing boundary
corner; ambiguous colors reject instead of being averaged. Bridges use unit-quad
UV0 charts, while colors and UV1 follow the corresponding endpoint boundary-face
corners. Both endpoint sets must have matching channel presence. These are
per-face charts, rather than continuous texture parameterizations.
Connection-cap triangulation preserves the existing f64 boundary and uses a
final-pair lookahead when four polygon vertices remain: candidate ears must leave
a positively oriented, noncollapsed last triangle, and ranking accounts for both
remaining triangle altitudes. This corrects the unchanged 24-sample trigonometric
annulus control without changing its coordinates or tolerances. Earlier
constructor triangulation keeps its existing policy.

Cap/bridge chart edges and stitched seams are marked as seams. Resampled boundary
subedges inherit their source seam/crease values. Continuous interior child edges
and the retained physical diagonal remain unmarked, with zero crease. Other
existing crease weights are retained where applicable; new chart/transverse edges
use zero crease. A stitch retains the common seam crease and rejects conflicts.
Unrelated geometry and attributes remain unchanged. Removed face references are pruned from older outputs; resampling
publishes replacement children under its own `faces` role. Union those children
with surviving source roles when selecting the entire refined component.

Open publishes `faces` for adjacent surviving faces, aggregate boundary vertex/
edge roles, and `vertices.boundary_N`/`edges.boundary_N`, ordered by each loop's
minimum persistent vertex ID. Cap and resample publish anchored `loop_I` boundary
roles; resample also distinguishes original/new vertices and child faces. Bridge
publishes face `loop_I` strips and vertex/edge `loop_I.first`/`loop_I.second`
endpoint roles. Inspect actual outputs and count-check each dependency.

## Precision, execution and recovery

The numerical scale is the minimum of the final global represented-triangle
feature and an exact conservative 3D source-loop edge/clearance bound. Anchors
and targets must remain finite with absolute coordinates at most `1e8` times that
scale. Connection position recipes permit error at most `1e-12` times that same
scale. Open, cap, resample and bridge retain source corner IDs and coordinate
bits. Stitch
can move retained paired vertices and retire their declared counterparts according
to its policy; existing physical face diagonal choices remain fixed. Topology,
contact, orientation, attribute and resource checks validate the actual result.

A connection is bounded to 2,048 position recipes and 4,096 published/generated
faces, with the existing 100,000 global vertex/face limits. Newly closed component
certificates allow at most 8,192 faces per component. The existing total
geometry-check budget remains 16; a stitch motion certificate occupies one slot,
leaving at most 15 newly closed component certificates for that stitch. Other
connections can use at most 16 closed component certificates. These bounds do not
establish arbitrary manifold support.

Logical topology planning and publication validation run on the CPU. Open, cap
and bridge can have zero position recipes and therefore no GPU dispatch, even in
a GPU-configured session. Resampling and moving-stitch recipes execute on the
configured position executor. Paired CPU/Metal results must distinguish those
execution scopes; they do not show GPU topology construction or a performance
advantage.

Prepare/discard/commit, request replay, undo/redo and precise native recovery
include all retained feature definitions and immutable sources. Retained commands,
history and branches require `precise_connections_v1`. The native limit remains
64 MiB. Saving first uses the existing pretty JSON format. Only a document requiring
this connection capability whose pretty representation exceeds that limit may
use compact JSON; the complete state, schema, canonical checksum, history and
request branches remain identical. Compact output must also fit 64 MiB. Earlier
capability documents retain their original pretty serialization and byte-exact
roundtrips. No history pruning or source-control changes establish a size pass.

## Frozen workflow and verification

The [fixture/oracle module](../scripts/precise_connection_intake.py) checks the
SHA-256 of the original accepted constructor controls and archive, and compares
the imported source definitions and complete baseline/changed parameter sets
exactly. The collar remains `16 → 24 → 16`, the elbow section stays eight corners,
and every original dimension, path control, placement and 0.125 gap stays fixed.
Four connection features open the four mating annular cap regions, refine both
elbow inlet loops to 16/24 corners, and bridge outer/inner loops across both gaps.
Original support construction follows those joins to reduce intermediate replay
size without changing its definitions.

The accepted result is one closed hollow collar/elbow/transition duct, plus the
unchanged rail shell and mounting plate: three components. Chord subdivisions
retain the original elbow polygon surfaces; they do not circularize the eight-
corner mouth. The source volume plus two independently integrated connector-strip
volumes determines the final target. Warped connector quads follow the declared
physical diagonal, rather than a smooth loft-volume approximation.

The oracle also compares every surviving original corner bit and verifies that
refined source facets cover the frozen original represented triangles, with
oriented areas and barycentrically inherited fields. Separate connector gates
prevent volume errors from cancelling. Support geometry and attributes compare
canonically to the original accepted meshes. Export checks decode the actual GLB
triangles and winding; exported f32 volume stays diagnostic under the unchanged
`2e-6` position/volume gates.

Three small frozen controls independently exercise annular capping, paired-loop
resampling/bridging, and moving midpoint stitching. The stitch policy stays fixed;
a lower source endpoint changes `1 → 1.03125 → 1`, with coupled exact-anchor edits,
while the outer bounds remain fixed. Geometry and attribute acceptance remain
separate from CPU/actual-GPU equality.

```sh
PYTHONPATH=scripts python3 -m unittest scripts/test_precise_connections.py
python3 scripts/verify_precise_connections.py --case intake --mode reference --checkpoint-preflight --out artifacts/local/my-connection-budget
python3 scripts/verify_precise_connections.py --mode both --out artifacts/local/my-precise-connections
```

The checkpoint preflight saves the three evolving states before the expensive
recovery cycle. It records actual encoding/bytes and the pretty/compact byte
counts reconstructed from native lexical tokens, preserving number spellings.
A preflight pass alone is not full workflow acceptance. The complete run checks
private previews/discard, prepare/commit, replay, rejected-edit atomicity, native
roundtrips, undo/redo and exact baseline restoration. Immediate unchanged checks
compare read-only published content; one coupled invalid apply batch additionally
compares complete native history/ledger, allowing allocator reservations.
Checkpoints are retained as gzip; full requests and response hashes remain in
compact protocol logs. There are no binary copies or redundant full native saves
for each read-only check. The 600-second client response allowance changes no
engine geometry, work, precision or native-byte bound. A later unexecuted reproduction attempt
establishes no additional acceptance or performance claim.

The paired acceptance (`artifacts/precise-connections/summary.json`, archived) passes
private previews/discard, successful prepare/commit, replay, 32 rejected-edit
atomicity checks, native continuation, undo/redo and exact canonical baseline
restoration. Baseline and returned native states reopen byte-identically; changed
states reopen with identical retained content. The original corner bits survive,
refined facets cover the original represented triangles, and support geometry and
fields remain canonically identical to the constructor fixture.

Worst assembly volume error is `3.907985046680551e-14`, joined-duct volume error
is `3.197442310920451e-14`, canonical position error is
`5.329070518200751e-15`, and decoded GLB position error is
`1.5534106845294104e-7`, within the unchanged `2e-6` gates. Source-triangle
coverage area error peaks at `2.220446049250313e-16`; interpolated corner-field
error peaks at `1.9868215073159945e-8`, reflecting bounded f32 chart interpolation.
The largest actual checkpoint is `50,609,618` bytes, below `67,108,864`.
The complete returned GPU state uses `14,482,892` compact bytes; its unchanged
pretty representation would require `74,235,234` bytes. All three history
transactions and retained requests remain present, without pruning or a larger
native limit.

Metadata and final review verification bind 1,376 source hashes, the executable,
the original control/archive hashes, actual GLBs and the unchanged renderer.
Static full views and collar/transition/lower-mouth closeups were reviewed;
external joins, both bores and separate supports are coherent. Browser interaction
and material/UV appearance acceptance remain unexecuted. This bounded result does
not establish analytic smooth surfaces, arbitrary topology, performance gains or
cross-backend portability. Source tests and the full-workspace outcome are
reported separately in the retained evidence (`artifacts/precise-connections/README.md`, archived).

The existing [geometry renderer](../scripts/render_precise_constructors.py) reads
actual GLB triangles and produces front/back views, fixed-center closeups and a
standalone viewer for the joined intake:

```sh
python3 scripts/render_precise_constructors.py PATH/model.glb --out artifacts/local/my-joined-intake-review
```

Rendering supports geometry review; browser interaction and material/UV appearance
acceptance require separate evidence.
