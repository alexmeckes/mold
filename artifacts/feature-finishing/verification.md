# Feature finishing and reinforcement verification

This milestone adds `pocket_finish`, `raised_profile` and `path_feature` across typed
Rust operations, named selections, parameterized programs and generated JSONL
schemas. Native state uses the append-only `feature_finishing_v1` capability guard,
including current content, history and abandoned request receipts. Optimization is
paused; CPU topology planning/validation and GPU recipe construction remain explicit.

## Final fixture and independent checks

[Final attempt](verified/attempt04/report.json) uses 240 logical vertices, 192 faces
and three closed parts, exported as three instances and 476 triangles. Its housing
contains a finished blind slot mouth and floor, finished inner support-lip edge,
two integrated pads, an open routed groove and an underside rib. A fitted cover and
gasket retain their independent geometry. The final color pass exposes a complete
count-checked body selection; an earlier output such as `hatch.body` retains its
original surviving membership and does not automatically include later new faces.

Default and resized complete GPU/reference meshes match exactly. The fixture varies
hatch half-width, cover gap, finish width, pad height and groove width. Both executors
reject overlapping mouth/floor widths without changing mesh, revision or history.
Undo/redo and native reopening followed by parameter regeneration pass. The fixture
also verifies opposite oriented edge incidence, complete connected-component part
partition, full UV1/color coverage, no authoring intersections and an open aperture.

[Independent geometry audit](verified/attempt04/independent-geometry.json) integrates
sampled offset-ring areas separately from the planner. Maximum total body-volume
error is `6.08e-7`; terminal cap/floor areas and heights agree. Generated top UV1
field error is at most `4.98e-6` for this chain, under its explicit `1.5e-5` fixture
bound. This is not a universal bound for arbitrary chained transfers. The flat lip
extends beyond the gasket footprint by 0.105 initially and 0.08 after resizing.
Cover/gasket seating heights and volumes pass independent checks.

[GLB corner audit](verified/attempt04/independent-export-audit-current.json) checks all 1,428 exported
position/UV0/UV1/color tuples against their actual source corners, source-face
triangle ownership and winding, oriented areas, split normals and valid tangent
frames. It does not independently reproduce MikkTSpace, atlas packing or texel
density. Khronos validation reports zero errors and warnings for both
[assembled](verified/attempt04/housing.glb.validation.json) and
[exploded](verified/attempt04/housing-exploded.glb.validation.json) exports (13 infos
each). [Godot import](verified/attempt04/godot-import/report.json) verifies three
mesh instances, 476 triangles, UV0/UV1/colors, materials and placement using actual
Godot 4.7 import. Exploding changes only cover/gasket instance translations:
[buffer-equivalence proof](verified/attempt04/exploded-proof.json).

Visual review of the actual exported buffers confirmed the pads, routed groove,
open aperture and underside rib. The [viewer](verified/attempt04/housing-exploded-viewer.html)
is a static geometry view with material-group colors, not a PBR render.

## Integration review and focused tests

Three Sol 6.1 agents implemented the feature families; the root reviewed shared
wiring and geometry, authored the combined fixture and independent audit, and ran
final integration verification. Additional independent peer review covered the
other agents' planners and triangulation correction.

The combined workflow exposed a valid five-hole face that the existing triangulator
could not bridge. Bridge visibility now also tests the local interior sector of the
particular boundary occurrence, using exact orientation predicates. This prevents
connecting through the wrong occurrence of a duplicated bridge endpoint. Regression
coverage includes ten hole permutations, both windings, area, hole exclusion and
triangle non-overlap, without relaxing admissibility or intersection checks.

Review also tightened finishing alignment tolerances relative to width and added a
residual audit of actual normalized/clamped colors after publication conversion.
Unmoved one-hot samples remain exact. Focused reference checks pass: 8 finishing,
6 raised-profile and 6 path model tests; 2 finishing, 2 raised-profile and 3 path
document tests; a multi-hole bridge regression; and actual GPU tests for all three
feature families on Apple M5 Pro / Metal. Other GPU backends are unvalidated.

## API and visual verification

[Discovery/schema check](verified/schema01/report.json) validates 19 schema bundles,
70 operation contracts, 130 focused schemas, 90 recorded requests and 14 documented
examples. It executes both new runnable JSONL examples. Native capability guards
cover each new operation in isolated current/history/abandoned-request ledgers.

[Exploded view](verified/attempt04/exploded.png) and
[underside view](verified/attempt04/underside.png) record the visual inspection.
The final body color pass is intentional art finishing; varying-color transfer
correctness is exercised in the focused model tests rather than inferred from
uniform final paint.

## Evidence and limits

[Workspace check](verified/check01/summary.json) passed **664 Rust tests, zero failures
and one existing ignored manual diagnostic**, plus 7 Python runner tests.
[Final test summary](verified/final-test-summary.json) also confirms all 281 pinned
source/build inputs were unchanged. The check records formatting, runner tests,
strict Clippy, release build, workspace tests and reference/actual-GPU smoke. Final
source/build input hashes are in [the manifest](verified/final-source-inputs.json).
The final CLI SHA-256 is
`b8f2f4db6dcc01bfc1e78b3a2d246d0c747ec548375e845d58273e9e1d1e46a2`.

Attempt 01 records the multi-hole triangulation failure. Attempt 02 passed geometry
but used an unavailable output role for assembly selection. Attempt 03 passed the
workflow before the final published-color audit/build; attempt 04 is the final
source/build verification. Previous attempts are retained, not overwritten.

These are bounded planar modeling operations. Finishing requires complete rings and
perpendicular quad walls, affine touched fields and positive remaining clearance;
corners are miters rather than rolling-ball blends. Raised footprints stay strictly
inside their support. Paths are open polylines with constant width, butt ends and
bounded miter joins; curves, branches, closed paths, variable widths and edge-attached
tabs are unsupported. Lip finishing does not refit covers or gaskets. See the
[finishing](../../docs/pocket-finishing.md), [raised-profile](../../docs/raised-profiles.md)
and [path](../../docs/path-features.md) contracts for numerical/resource bounds.

Large JSON evidence is retained as deterministic gzip with a
[lossless archive manifest](verified/archive-manifest.json): 12 files, 65,978,073 raw
bytes and 2,497,935 compressed bytes. Local originals remain available but are
ignored at their exact paths; all archive hashes and round trips were checked.
For a fresh checkout, `gzip -dk PATH.json.gz` restores a missing checkpoint or
protocol file without overwriting one. Godot's `.godot` import cache is ignored;
the source GLB, settings, scripts and import reports remain versioned.
