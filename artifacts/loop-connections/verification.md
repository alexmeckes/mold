# Loop connection primitives verification

This milestone adds `offset_internal_edge_loop`, `resample_boundary`,
`curved_bridge` and `surface_wireframe` through Rust operations, document
selections, editable programs and JSONL discovery. Native capability
`loop_connections_v1` covers current content, undo/redo history and retained
requests, including abandoned branches. Optimization remains paused.

## Review

Sol 6.1 agents implemented the geometry, focused regressions, feature guides and
editable intake workflow. The orchestrator integrated and reviewed the shared
APIs, metadata, native guards and acceptance checks. A final read-only agent review
found no remaining integration or contract discrepancies.

Review strengthened final-feature precision checks before acceptance. Curved
bridges now retain original f64 targets and audit the smallest resulting ring edge,
longitudinal edge, center interval and triangle altitude, including the final
interval. A nearly cancelling pair of endpoint profiles exercises the tighter
representation bound. Resampling audits final edges/altitudes and uses checked
f64 field sampling; opposing extreme channel values have an independent midpoint
regression. Surface wireframes construct layer targets from original f64 aperture
positions and recheck every generated layer edge, offset and plane residual.
Internal offsets audit physical distances and collar-rail residuals against the
smallest resulting loop or collar remainder.

Focused reference checks run by the implementation agents passed nine internal
offset tests, seven resample/bridge tests and eight surface-wireframe tests.
Document/CLI coverage adds semantic secondary targets, changed resampling counts,
private previews, regeneration, replay, atomic rejection, undo/redo, native
continuation and strict discovery. Pre-acceptance Clippy stops are retained under
[attempts](attempts/README.md); they do not certify the final implementation.

## Integrated verification

The orchestrator ran `python3 scripts/check.py gpu --out artifacts/loop-connections/checks`
with pinned Rust 1.98.1, the committed lockfile and `CARGO_PROFILE_RELEASE_LTO=off`.
Formatting, strict workspace Clippy, 24 Python checks and **954 Rust workspace
tests pass, with zero failures and one existing ignored manual Metal diagnostic**.
Reference and actual Metal protocol smoke tests pass with exact mesh agreement.
The [check summary](checks/summary.json) and [workspace log](checks/tests.log)
record the commands and results. Their binary hash matches the workflow run.

The [final schema and documentation audit](schema-audit-final/report.json)
validates 20 schemas, 102 operation contract examples, 188 documented request
shapes and local Markdown links. All four new runnable examples also execute and
regenerate on reference and actual Metal in the CLI tests. Final documentation
links were checked again after recording these results.

## Workflow and independent expectations

The [program](program.json), [driver](verify.py) and [construction guide](README.md)
build an editable panel/intake duct plus a separate upstream cylindrical grille.
The panel/duct is one connected open annulus with an outer panel boundary and an
open outlet. It has 60 vertices, 120 edges and 60 faces, with Euler characteristic
zero. The grille is one closed component with eight radial apertures and a central
bore: 96 vertices, 224 edges, 112 faces and Euler characteristic -16. A 0.25 axial
gap separates it from the panel. Neither a Boolean union nor solid duct-wall
thickness is claimed.

Independent checks cover all 156 vertex positions, every one of the 172 UV0/UV1
face charts, material/color/shading policies, physical support offsets, fixed
resampling pins, output edge counts and spacing, cubic samples and bulge, planar
panel area, grille aperture width and thickness, analytic grille volume, oriented
edge incidence, boundary rings and component Euler characteristics. Default and
regenerated results are checked separately. Source attributes are authored before
the new operations, so transfer is exercised through construction.

The driver also checks private preview, exact request replay, stale revisions,
four invalid parameter changes, an invalid pin-target count, undo/redo and native
reopening followed by continued regeneration. Complete attributed snapshots must
match exactly between explicit reference and actual GPU execution. Native
continuation compares the full attributed graph while allowing allocator IDs to
change. The driver freezes binary, program and driver hashes throughout its run.

## Recorded workflow and export results

The orchestrator ran `python3 artifacts/loop-connections/verify.py --out artifacts/loop-connections/verified`.
The [final workflow report](verified/report.json) passes on explicit reference and
Apple M5 Pro / Metal. Four source-stage snapshots plus default and regenerated
finished meshes match exactly, including fields and topology. Native continuation
and every independent geometry/field audit pass. Checkpoints are 7,630,687 bytes
(reference) and 7,637,967 bytes (Metal), below the 64 MiB limit.

The verified release binary SHA-256 is
`15cbbd66e4266f698e5a672a070494080f28e89d1f3c275874a2b0f5c441f7e0`.
Binary, program and driver hashes remained unchanged throughout the run. Full
protocols are retained as lossless gzip archives; original/archive hashes and
successful roundtrip checks are in the [archive manifest](verified/protocol-archives.json).
Uncompressed originals were moved to a fresh ignored scratch directory afterward.

The model exports 332 triangles from 172 logical faces, with two materials, UV0,
UV1, colors and normals. Both GLBs are byte-identical at 74,516 bytes, SHA-256
`4f258bc4482e4f9d7d5789c565481fc59e182a4c122292a7eb88fa8db3f9ef57`.
Khronos validation reports zero errors, zero warnings and six informational
notices for [reference](verified/reference/mesh.glb.validation.json) and
[Metal](verified/gpu/mesh.glb.validation.json). The notices concern unused UV sets
and tangents on untextured materials. The orchestrator visually inspected and
retained [isometric](verified/intake-isometric.png), [front](verified/intake-front.png)
and [underside](verified/intake-underside.png) views. The
[viewer](verified/gpu/viewer.html) is an immutable inspection snapshot; parameters
are changed through the modeling API. This is a modeling fixture, not a finished
game asset or a new game-engine import test.

## Scope

Internal offsets require a planar conforming quad collar and physical miters that
land on existing rails. Resampling accepts a complete ordinary planar face or a
planar mouth with a complete one-quad-per-edge collar; the latter is rebuilt as
triangles. Pin all corners that must preserve the original polygonal outline.
Curved bridges attach equal-sized boundary loops using explicit anchors and
sampled cubic centers; endpoint profiles interpolate in world space, without a
parallel-transport frame. Surface wireframes accept complete developable faceted
components with at most two incident normal directions per vertex, including
cylindrical guards. Doubly curved or trihedral fans remain unsupported.

See the [internal offset](../../docs/internal-edge-offset.md),
[resample/bridge](../../docs/loop-connections.md) and
[surface wireframe](../../docs/surface-wireframe.md) guides for exact resource,
precision, topology and field contracts. Unsafe or unsupported input rejects
without publishing changes.

Planning and validation remain on CPU; the configured GPU executes modeling
recipes before readback and publication. No performance or scaling claim is made.
These four primitives are not included in the retained native Blender fixtures;
no new Blender comparison or overall parity is claimed. See the
[comparison scope](../../docs/blender-comparison.md).
