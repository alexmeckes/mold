# Enclosure milestone verification

Verified on 2026-10-20 on Apple M5 Pro / Metal. This is a bounded correctness and
workflow acceptance exercise, not a performance benchmark or statistical agent
success-rate evaluation. Optimization remains paused.

## Checks

- Workspace suite: **137 passed, 0 failed, 1 ignored**. The ignored test is the
  existing manual Metal timestamp diagnostic. See [workspace-tests.log](workspace-tests.log).
- Final CLI suite: **6 passed**, after extending the import test to edit an imported
  panel and export/reimport its changed positions, UVs and materials. See [cli-tests.log](cli-tests.log).
- `cargo clippy --workspace --all-targets -- -D warnings`: passed; see [clippy.log](clippy.log).
- `cargo fmt --all -- --check`: passed.
- Actual Metal enclosure regression compares each operation against the CPU recipe
  oracle and rejects forged post-plan intersecting GPU output with typed diagnostics.

## End-to-end JSON API exercise

The retained [driver](driver.py) operates the GPU-default CLI through JSONL only.
The latest [report](report.json) records **26 requests, one intentional rejection,
zero unexpected failures, and 12 completed steps**. Full input/output are retained
in [commands.jsonl](commands.jsonl) and [responses.jsonl](responses.jsonl).

The controller creates a 4 x 3 x 2 box, queries its top, insets by 0.25, attempts
an over-deep cavity and verifies atomic rejection, recovers with a 1.25-deep cavity,
bevels one supported bottom edge by 0.1, assigns materials, verifies the floor with
ray and nearest queries, saves/reopens the native document, and exports OBJ and HTML.

The final revision is 7: **18 vertices, 31 edges, 15 logical faces, 32 triangles**.
It is a closed single component with Euler characteristic 2 and no detected surface
intersections. Signed volume is **13.042499990463257**, matching the analytical
**13.0425** within floating-point tolerance. Ray and nearest queries identify floor
face 10 at z = -0.25.

The [first attempt](attempt-1/report.json) retains an initial controller assertion
that expected the wrong diagnostic code; the kernel correctly rejected the edit.
The [second attempt](attempt-2/report.json) succeeded before final review fixes.
Across all three retained attempts there were **60 requests and 3 intentional
rejections**. Earlier reports describe earlier builds, not additional final-build runs.

The final [viewer](document.html) was reloaded and visually inspected. Clicking the
cavity floor returned face 10, material 2 and revision 7. The cleared selection is
captured in [viewer.jpg](viewer.jpg). Native and interchange outputs are
[document.json](document.json) and [document.obj](document.obj).

## Execution scope and limits

GPU recipe construction runs on wgpu/Metal. Logical topology planning, triangulation,
BVH construction/traversal and intersection validation currently run on the CPU.
No new GPU scaling advantage is claimed.

Intersection predicates are exact for the represented f32 triangle coordinates;
ray/nearest results use approximate f64 arithmetic and expose approximation/fallback
flags. Triangle, candidate-pair and diagnostic budgets are explicit. This is surface
intersection validation, not a solid Boolean or inside/outside classifier.

The bevel is a single-edge chamfer for convex orthogonal geometry with three incident
edges at each endpoint. Unsupported corner configurations, protected attributes and
overlapping results are rejected. It is not a general rounded fillet.

OBJ preserves logical polygons, per-corner UVs and material IDs/names in its import
report. Repair requires explicit exact-coordinate welding; invalid results are
rejected. Normals are validated but not stored, and MTL files/textures are not loaded.
Metadata, records, materials, diagnostics and triangulation have bounded resource use.

See the [workflow and API contract](../../docs/enclosure-workflow.md) for details.
