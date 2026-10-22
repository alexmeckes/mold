# Mesh shaping verification

This milestone adds `shrink_fatten`, `circularize_loop`, `space_loop` and
`spin_extrude` through model operations, document selections, scalar programs and
JSONL discovery. Native capability `mesh_shaping_v1` guards current content,
history and retained requests, including abandoned branches. Optimization is paused.

## Review and correctness

Sol 6.1 workers implemented the geometry, focused tests, CLI coverage, workflow
and Blender comparison extension. The orchestrator integrated and reviewed the
shared model/document/program/native APIs and reviewed the geometry and evidence.
An independent worker review reproduced precision failures before acceptance:

- Remote equivalent spin-axis centers could amplify f64 cancellation into accepted
  geometric drift. Source-relative Rodrigues displacement and explicit frame
  conditioning bounds now protect sampling; the remote case rejects atomically.
- Huge circularization centers/radii could produce inaccurate nearby targets.
  Projection operand bounds now account for frame magnitude, radial normalization
  and ellipse aspect ratio, including computed no-ops and undefined directions.
- Nearly cancelling area-weighted source normals could magnify arithmetic residuals
  into a spurious displacement. Direct area-vector accumulation and an adaptive
  per-vertex conditioning threshold reject unreliable resultants.

Regressions include the exact reproduced inputs. Final focused geometry checks
passed 12 shrink/fatten tests, 14 loop-shaping tests and 9 spin tests on explicit
reference execution. The final workspace run repeats them with the integrated API
and GPU suites. The interrupted pre-fix run and its bounded Blender/schema results
are retained under [attempts](attempts/before-axis-conditioning-fix/README.md);
those records do not certify the final source.

## Integrated checks

The orchestrator ran `python3 scripts/check.py gpu --out artifacts/mesh-shaping/fullcheck`
using pinned Rust 1.98.1 and `CARGO_PROFILE_RELEASE_LTO=off`. The
[recorded run](fullcheck/summary.json) passes formatting, strict workspace Clippy,
24 Python checks, release build, **873 Rust workspace tests with zero failures and
one existing ignored manual diagnostic**, explicit-reference smoke and actual
Apple M5 Pro / Metal smoke. The final smoke meshes match exactly. The binary hash
matches the workflow, schema and Blender comparison records below. Optimization
settings in the repository were not changed.

## Workflow scope

The [program](program.json) and [driver](verify.py) build an editable grip with an
attached curved guard and a separate hollow socket. The guard has an open end;
the socket retains an intentional assembly gap. See the
[workflow guide](../../docs/mesh-shaping-workflow.md) for construction and parameters.
This is a modeling fixture, not a finished game asset.

Independent checks cover heel arc samples, sampled spin coordinates and shell
volume, normal displacement targets, socket radii/annulus volume, winding and
component topology. The final model has 136 vertices, 338 edges, 204 logical faces
and 268 triangles, with two closed components and zero boundary edges. Its grip
has Euler characteristic 2 and its socket has Euler characteristic 0.

The driver also checks complete UV1/colors, GLB channel presence, private previews,
exact replay, parameter failure atomicity, undo/redo, native reopening and continued
regeneration. CPU/Metal comparisons include full raw meshes for both default and
regenerated source/finished snapshots. Native continuation compares the complete
attributed graph while allowing newly allocated IDs.

The final [workflow report](verified/report.json) passes all of these checks on
explicit reference and Apple M5 Pro / Metal execution. CPU and GPU GLBs are
byte-identical (60,796 bytes, SHA-256
`d8d13530887c62a10ec68af8462c4508b4a3f10038c392e517d2770bbfad93a9`).
Khronos validation reports zero errors, zero warnings and six informational notices
for both [reference](verified/reference/mesh.glb.validation.json) and
[GPU](verified/gpu/mesh.glb.validation.json) exports. The informational notices concern
unused UV sets and tangents on untextured materials. The orchestrator inspected the
final [isometric](verified/grip-isometric.png) and [top](verified/grip-top.png) views.
The [viewer](verified/gpu/viewer.html) can be served from its containing directory.

Complete JSONL protocols are retained as lossless gzip archives, with hashes and
round-trip checks recorded in the [workflow manifest](verified/protocol-archives.json)
and [comparison manifest](blender-comparison/protocol-archives.json). Uncompressed
originals were moved to fresh ignored scratch directories after verification.

## Independent comparison and API audit

The final [Blender comparison](blender-comparison/summary.json) passes 23 classified
cases on Blender 5.1.1 (`b70da489d7f4`): 13 direct matches, five declared UV/seam
policy differences, one explicit-versus-derived diagonal representation difference,
and four controlled support differences. All 23 source/result meshes match exactly
between the kernel's explicit reference and actual Apple M5 Pro / Metal executors.
Maximum native/kernel position error is `4.76837158203125e-7`, below `2e-6`.
Circularize and spacing are explicitly not compared to a native Blender operator;
they are excluded from those counts. The original eighteen fixtures remain unchanged.
See the [method and coverage limits](../../docs/blender-comparison.md).

The [schema audit](schema-audit/report.json) passes 20 schemas, all 94 operation
contract examples, 143 documented request shapes and local Markdown links. Four
new runnable examples are exercised on reference and actual GPU by the CLI tests.
Binary SHA-256 for the final comparison/audit is
`5ca6cfee7c76fd7c88342ca8726d99a30b6988feff3677a08efbf167081dbc4f`.

## Limits

Ordinary polygons must remain planar. Position-only shaping preserves corner and
edge fields as attached samples; it does not reproject them. Spin generates
independent side charts and retains source edge policies. Unsafe conditioning,
precision loss, unsupported topology and spatial contacts reject without publication.

The logical modeling path still plans topology and validates on CPU, constructs
recipes on the configured GPU, and reads back for publication. Reference execution
is explicit. Apple M5 Pro / Metal is the tested GPU; these checks establish neither
a general GPU scaling advantage nor portability to untested backends.
