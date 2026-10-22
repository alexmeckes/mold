# Mesh editing primitive verification

This milestone adds five bounded polygon editing operations: `split_edges`,
`merge_vertices`, `bevel_vertices`, `extrude_edges` and
`extrude_region_transform`. Each is exposed through Rust operations, document
selection edits, parameterized programs, JSONL discovery and generated schemas.
`vertex_bounds` provides inclusive semantic corner selection. Native capability
`mesh_edit_primitives_v1` guards current programs, history and retained requests.
Optimization remains paused.

The model planners perform CPU topology and precision checks; the actual GPU
executor materializes recipes and publication validation runs on the CPU. There
is no new performance claim and no implicit reference fallback.

## Recorded checks

**745 workspace tests passed, zero failed and one existing manual diagnostic was
ignored**, across 203 test groups ([counts](test-counts.json)). The seven Python
check-runner self-tests also passed. All checks below completed successfully.

- [Workspace check](full-check-01/summary.json): pinned Rust toolchain with
  `CARGO_PROFILE_RELEASE_LTO=off`, formatting, runner self-tests, strict workspace
  Clippy, release build, workspace tests and explicit reference/actual GPU smoke.
- [Final strict Clippy log](final-clippy.log) covers the final vertex-query
  discovery registration. [Final formatting](final-format.log) also passes.
- [Workflow/API report](verified/report.json): Apple M5 Pro / Metal and explicit
  reference. Default and resized complete meshes match exactly. Eight example
  sessions run all documented requests with clean process exits.
- All 20 generated schemas have valid references; all 78 direct operation
  contract examples validate against the current operation schema. Focused Rust
  CLI tests additionally execute the five new direct examples and verify direct,
  selection and program discovery with unknown-field rejection.
- [Khronos glTF validation](verified/mesh.glb.validation.json): zero errors and
  zero warnings. This milestone does not repeat a game-engine importer check.

Repeated protocol traces are stored as `.json.gz` with an
[exact round-trip manifest](verified/protocol-archives.json). Raw copies remain in
ignored local evidence; [archive-protocols.py](archive-protocols.py) records SHA-256
hashes of both representations. Editable checkpoints and reports remain plain JSON.

## Combined editable workflow

The [program](program.json) uses only semantic, count-checked queries and named
outputs. It subdivides an edge, welds the inserted vertex to a semantic corner,
truncates that corner with three planar cap rings, extrudes the top with scale and
rotation, removes the cap and extends the resulting boundary in two segments.
The [viewer](verified/viewer.html), [captured preview](verified/viewer.png) and [GLB](verified/mesh.glb) show the default
32-face, 36-vertex, 66-triangle open mesh.

The standalone [driver](verify.py) checks oriented edge incidence, exactly four
open rim edges, Euler characteristic one and the prescribed top height. It also
checks complete GPU/reference equality, no reported intersections, height/width/
twist regeneration, invalid-parameter atomicity, undo/redo and native reopening
followed by further regeneration. The combined Rust reference test independently
checks the solid intermediate volume against box volume minus the analytic corner
tetrahedron plus the tapered-extrusion frustum volume.

Model tests separately cover shared split vertices across opposite face winding,
UV seams, UV1, RGBA, hole rings, protected edge policies, interior and boundary
welds, analytic box/pyramid corner cuts, unchanged cut area/volume across cap
segment counts, positive/negative tapered extrusion, twisted ring positions,
partitioned caps and holes, boundary chains/loops, resource limits and precision
rejection. Document tests cover previews, replay, late-transaction rollback and
semantic regeneration; GPU tests compare complete fields and continuation.

Review fixes enforce source budgets before expensive full validation, preserve
unrelated valid components and restrict vertex retirement to the edited region.
Loose vertices are invalid inputs under the existing global mesh contract and
are rejected without mutation.

## Deliberate limits

Vertex-bevel `segments` refines a **planar** cut cap; it does not round the corner.
Equal-edge-distance cap rings must be planar and convex. Selected bevel vertices
must have disjoint source-face neighborhoods. Vertex welds preserve every face and
hole; collapsing a ring below three corners or deleting protected seam/crease
edges is rejected. Split/weld operations require ordinary planar incident faces.
Transformed extrusion preserves connected coplanar cap partitions and holes;
boundary extrusion requires one oriented chain or loop. Exact bounds and field
policies are in [split/weld](../../docs/edge-split-merge.md),
[vertex bevel](../../docs/vertex-bevel.md) and
[extrusion](../../docs/extrusion-primitives.md) guides.

## Reproduce

Use new output directories; recorded evidence is never overwritten:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/check.py gpu --out artifacts/local/mesh-edit-full-check
# Python environment with jsonschema installed:
python3 artifacts/mesh-edit-primitives/verify.py --out artifacts/local/mesh-edit-workflow
```

The primitive workflow tests live in
[`mesh-cli/tests/mesh_edit_workflow.rs`](../../crates/mesh-cli/tests/mesh_edit_workflow.rs).
