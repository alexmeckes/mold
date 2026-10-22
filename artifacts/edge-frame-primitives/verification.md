# Edge and frame primitives verification

This milestone adds `offset_edge_loop`, `wireframe`, `rounded_bevel_vertices` and
`spherize` through Rust operations, document selections, parameterized programs
and JSONL discovery. Native capability `edge_frame_primitives_v1` guards current
content, history and retained requests, including abandoned branches.
Optimization remains paused.

## Review

Sol 6.1 agents implemented the geometry, focused regressions, feature guides and
editable workflow. The orchestrator integrated and reviewed the shared APIs,
metadata, native compatibility guards and acceptance evidence. Review reproduced
and fixed three scale-dependent failures before final verification:

- Wireframe targets were rounded before the smallest resulting aperture edge was
  known. Every target now receives a final-feature precision and offset-plane
  audit. A nearly collapsed diamond and unequal adjacent cells exercise the guard.
- Boundary offset accepted a slightly warped, extremely stretched source face
  under an extent-relative plane tolerance. Plane and physical-offset residuals
  now use the smallest relevant feature, with final operand conditioning checks.
- Rounded corners had the same plane-conditioning gap on stretched incident
  faces. Their local plane residual now scales with corner width; stored quad
  diagonals reject as documented. Interpolated attribute arithmetic also uses
  f64 differences with checked represented results.

Focused reference tests pass 12 offset, 10 wireframe, 11 rounded-corner and 12
spherize cases. Integrated tests exercise discovery, all operation layers,
parameter regeneration, rejection atomicity, replay and native recovery.
Earlier failed/interrupted checks are retained under [attempts](attempts/README.md)
and do not certify the final source.

## Integrated verification

The orchestrator ran `python3 scripts/check.py gpu --out artifacts/edge-frame-primitives/checks`
using pinned Rust 1.98.1 and `CARGO_PROFILE_RELEASE_LTO=off`. Formatting, strict workspace Clippy, 24 Python checks,
**924 Rust workspace tests with zero failures and one existing ignored manual diagnostic**,
reference smoke and actual Metal smoke all pass. The smoke meshes match exactly.
The complete results are retained in the [check summary](checks/summary.json) and [workspace log](checks/tests.log).
The [final API and documentation audit](schema-audit-final/report.json) checks all
20 schemas, 98 operation contract examples, 167 documented request shapes and local
Markdown links. The four new runnable examples also execute on reference and
actual Metal in the CLI integration tests.

## Workflow

The [program](program.json), [driver](verify.py) and [construction guide](README.md)
build an editable vent housing with eight rounded corners, a true rectangular
through opening, a separate solid trim, a connected 24-aperture grille and an
ellipsoid indicator. The four parts intentionally retain assembly clearances;
this fixture does not claim they are joined into one solid.

Independent audits verify oriented closed edge incidence, component Euler
characteristics, every quadratic corner sample, corner removal volume, aperture
wall areas and unobstructed through samples, all trim/grille positions, analytic
solid volumes and radial ellipsoid targets. UV0, UV1, colors and normals are
retained in the final GLB. OBJ export rejects attribute loss; an earlier source
without UV1/colors is separately exported as OBJ.

The workflow checks private previews, exact replay, all four invalid parameter
changes, undo/redo and native continuation. Full raw and finished meshes must
match exactly between explicit reference and actual Metal execution, for default
and regenerated parameters. Native continuation compares the full attributed
graph while allowing new allocator IDs.

The final [workflow report](verified/report.json) passes on explicit reference
and Apple M5 Pro / Metal. All four complete source/finished snapshots match exactly
between executors. The final binary hash is
`fdb161c18864bbf479672371df5e53430e7c01003bae0b578fe6a77738422ed1`.
Binary, program and driver hashes remain unchanged throughout the recorded run.

Full protocols are retained in lossless gzip archives. Their original/archive
hashes and successful decompression checks are in the
[archive manifest](verified/protocol-archives.json). Uncompressed originals were
moved to a fresh ignored scratch directory after the run completed.

## Export and visual inspection

The default model has 552 logical vertices, 1332 edges, 736 logical faces and
1192 exported triangles. Its four closed components have Euler characteristics
0, 0, -46 and 2. The regenerated program has 557 vertices and 741 logical faces;
the Boolean decomposition may change while the required shape and holes remain.

Both GLBs are byte-identical: 262716 bytes, SHA-256
`4b35c08a635f714f4926c3f423e541653ed24a7c4b3ac5f4746c02a917c5af1f`.
Khronos validation reports zero errors, zero warnings and twelve informational
notices for [reference](verified/reference/mesh.glb.validation.json) and
[Metal](verified/gpu/mesh.glb.validation.json). The notices concern unused UV sets
and tangents on untextured materials. The orchestrator inspected and retained
[isometric](verified/vent-isometric.png) and [top](verified/vent-top.png) views.
The [viewer](verified/gpu/viewer.html) can be served from its containing directory.
This is a modeling and API fixture, not a finished game asset.

## Bounds

Offset supports one planar closed boundary with bounded miters. Wireframe accepts
a complete connected coplanar component of convex ordinary faces. Rounded vertex
bevel starts with isolated convex trihedral corners and samples a quadratic patch;
its width is edge cutback, not spherical radius. Spherize uses explicit center,
world-axis radii and blend strength. Unsafe conditioning, unrepresentable geometry
and unsupported topology reject without publishing changes.

Planning and validation remain on CPU; the configured GPU executes modeling
recipes before readback and publication. These checks make no performance or
scaling claim. The four new primitives are not included in the retained native
Blender comparison fixtures; no new Blender parity is claimed. See the
[comparison scope](../../docs/blender-comparison.md).
