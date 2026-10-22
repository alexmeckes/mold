# Connected edge finishing: verification

Recorded 2026-10-22 on Apple M5 Pro / Metal, Rust 1.98.1. Sol 6.1 agents
implemented the operation paths and adversarial tests; the root agent reviewed,
integrated and ran the acceptance workflow. Optimization remains paused.

## Delivered contracts

- `connected_bevel`: connected convex/reentrant straight chamfer networks, explicit
  degree-two/three junction patches and partial-chain terminations on closed
  trivalent planar neighborhoods.
- `edited_opening_rim`: matching subdivided quad bore walls, complete-band removal,
  and independently finished mouths with different widths/profile samples.
- Both operations expose Rust, selection, parameterized program and JSONL forms,
  schemas, output roles, capability discovery and native persistence guards.

See the [connected bevel contract](../../docs/connected-bevel.md) and
[edited rim contract](../../docs/edited-opening-rims.md) for exact restrictions and
attribute policies. Connected bevels are straight chamfers, not circular edge
profiles or rolling-ball corner surfaces. Rim corner joins remain miters.

## Source and API checks

The [full workspace run](verified/workspace-tests.log) passed **574 tests,
zero failures, and 1 existing ignored manual diagnostic**. Release build,
[strict Clippy](verified/clippy.log) and formatting pass; see the
[source-check summary](verified/source-checks.json). The [API audit](verified/schema-final/report.json)
validates all 19 schemas, 64 operation contracts, 36 game contracts, 84 recorded
requests and three documented JSON examples. Local documentation links were checked.

## Armored hatch acceptance

The final [attempt03 report](verified/attempt03/report.json) records 293 vertices,
229 logical faces, four reusable parts and seven instances, totaling 614 rendered
triangles. The fixture combines a nonconvex frame with a 16-edge connected network,
a separate crossbar with a two-edge open chain, a removable vented cover, and four
instances of one fastener mesh. Source parts remain separate for assembly.

Actual GPU and CPU-reference runs match exactly in positions, UV0 and UV1 at both
default and changed parameters. All other compared mesh fields match exactly.
The runs check closed oriented topology, authoring-space intersections, open vent
rays, optional attributes, geometric rejection and parameter rejection without
published-state changes, undo/redo, native load, and continued parameter edits.
Continuation compares full canonical topology and corner/edge attributes while
ignoring fresh allocator IDs; native load itself preserves the exact mesh.

The [independent geometry audit](verified/attempt03/independent-geometry-audit.json)
checks paired source-line offset equations, 68 junction strip cutbacks per variant,
termination cap boundaries, all 14 vent profile rings, and cover volume from
signed boundary integrals. Maximum offset error is `3.052e-7`; maximum cover-volume
error is `6.836e-10`. Each variant consumes 20 complete near-mouth wall faces and
20 cut vertices while retaining all 20 middle-cut vertices exactly. Retained UV1
error is below `7.63e-7`. These checks run for both sizes on both backends.
Independent kernel regressions additionally compare convex, concave and mixed
junction volumes with analytic wedge/slice integrals.

The [GLB buffer audit](verified/attempt03/independent-export-audit.json) checks 578
unique mesh triangles (614 after instancing), exact f32 position/material/UV0/UV1/
color associations, source-face ownership, positive winding, per-face oriented
area including holes, normals/tangents and PBR options. All oriented area errors
are zero. Negative audit probes reject swapped-face, reversed and duplicated
triangles. Khronos [validation](verified/attempt03/hatch.glb.validation.json)
reports **zero errors and warnings**. Actual [Godot 4.7 import](verified/godot-hatch/report.json)
checks all seven frames/meshes and 614 triangles, with no failures. The imported
asset hash matches the canonical export.

The actual GLB was visually inspected assembled, exploded and from underneath.
[Exploded proof](verified/attempt03/exploded-proof.json) confirms unchanged mesh
buffers/materials; only instance translations separate the inspection view.
The viewer uses material-group inspection colors, not a textured beauty render.

![Assembled hatch](verified/attempt03/hatch-assembled.png)

![Exploded hatch](verified/attempt03/hatch-exploded.png)

## Review fixes and evidence history

Peer review found a mixed-sign degree-two junction defect. The corrected operation
keeps distinct offsets, splits the retained edge conformingly, and closes the
transition explicitly; analytic volume tests cover it. A separate review found
that coordinate-only seam propagation could mark a nearby disconnected edge.
Propagation now requires source-edge ancestry, with an adversarial regression.
No source findings remain open.

`attempt01` passed the initial fixture with one middle wall cut. `attempt02` added
a near-mouth cut at factor `.15`, which rejected under the legacy loop-cut relative
precision guard. `attempt03` uses the exactly representable `.125` cut instead;
it still exercises full-band consumption. No kernel tolerance was relaxed.
Legacy extrusion/loop cuts run before optional attribute authoring, consistent
with their existing contracts. The previous milestone's native document also
[reopens with exact mesh equality](verified/legacy-reopen.json).

## Reproduction and limits

Use the commands in [README](README.md), with fresh output directories. Release
build/tests use `CARGO_PROFILE_RELEASE_LTO=off` as an environment setting only;
Cargo configuration is unchanged. [Source and binary hashes](verified/source-hashes.json)
identify the reviewed code and acceptance scripts; each attempt records input
hashes and request logs.

This milestone does not add Boolean union, a physical seal, collision-free cover
removal, arbitrary triangulated-bore finishing, higher-valence bevel junctions,
or a GPU performance claim. UV chart preservation is checked; atlas nonoverlap
and uniform texel density are not claimed.
