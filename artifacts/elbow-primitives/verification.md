# Spatial surface primitives and robot elbow verification

Optimization remained paused. Sol 6.1 agents implemented geometry modules and
focused tests; root integrated the public layers, reviewed the implementations
and verification driver, and executed the retained acceptance and visual review.
An additional Sol 6.1 read-only review found no actionable issue in the loft/patch
modules; it was not a runtime or fuzzing claim.

## Modeling and API coverage

- `attached_loft`: two existing endpoint loops, 2–8 authored intermediate guide
  rings, bounded Catmull–Rom samples, exact endpoint reuse and named continuation.
- `nonplanar_quad_fill`: spatial Coons boundaries, explicit positive projection,
  additive side controls and independent center displacement.
- `variable_shell`: positive vertex thickness weights, inward/outward/centered
  placement, deterministic triangle skins, logical holes and named hole rims.
- `angled_profile_bevel`: authored dual-plane profiles on unequal convex side
  angles, shared sharp miters, affine retained charts and explicit generated fields.

All four have typed model operations, named-selection wrappers, scalar program
edits, JSONL discovery and native capability guards. Secondary edge, face and
vertex targets are count checked and resolve again during regeneration. Invalid
weight overlaps, dependencies and cardinalities reject without publication.

The focused model tests use the explicit CPU reference evaluator: 3 loft, 5
spatial patch, 8 variable shell and 11 angled bevel tests. Independent expectations
include cubic samples, saddle/Coons geometry, thickness/volume/apertures, unequal
plane offsets, integrated bevel volume, fields, seams, ancestry and rejection.
Document tests cover targets, previews, regeneration, atomicity, replay and native
history/abandoned receipts. CLI tests execute all four documented examples on
reference and actual GPU backends.

## Retained workflow

[Report](verified/report.json), [source/input hashes](source-manifest.json),
[program](program.json) and [driver](verify.py).

The actual adapter is Apple M5 Pro / Metal. CPU planning and publication validation
are part of both paths; the configured executor constructs recipes. No reference
fallback is counted as GPU execution. This is correctness evidence, not a timing
comparison or a new scaling claim.

All **18 full attributed mesh snapshots per backend match exactly**. Independent
oracles cover each new feature before/after, both parameter cases, source reuse,
UV0/UV1/colors/material/shading, and weighted sampled thickness. In addition to
whole-mesh regeneration, guide samples directly verify the width parameter.

Both final cases have one closed connected component, 154 vertices, 456 edges,
304 triangle faces and Euler characteristic 2. Signed volumes are approximately
6.351571322 and 6.886741756 kernel units cubed. Sample thickness is approximately
0.12–0.18 in the default case and 0.13–0.195 after regeneration. This is paired
vertex separation, not a between-sample clearance guarantee.

Private preview, request replay, parameter changes, geometric rejection during
`replace_program`, rejected-parameter rollback, undo/redo, native reopening and
continued regeneration pass. Native continuation compares the complete attributed
oriented mesh graph independently of allocator history. No final intersections
are reported.

The driver freezes and rechecks binary/program/driver hashes. The executable used
for this run was copied to an ignored directory to prevent rebuild races. Protocol
logs are gzip-compressed only after exact roundtrip checks, with hashes retained
in the report. Source/result snapshots and the editable native file remain JSON.
Exploratory trials are under ignored `artifacts/local/`; they are not retained
acceptance results.

## Exports and visual review

CPU and GPU GLBs are byte-identical, contain 304 triangles, and include normals,
UV0, UV1 and colors. Khronos glTF Validator 2.0.0-dev.3.10 reports **zero errors and
zero warnings** for both files; six informational unused-object/channel messages
are recorded per file. See the [export/visual report](verified/export-visual-review.json),
[CPU validation](verified/reference/elbow.glb.validation.json) and
[GPU validation](verified/gpu/elbow.glb.validation.json).

Root inspected the actual GPU viewer using native browser controls: an
[isometric topology view](verified/gpu/isometric-wire.png),
[shaded view](verified/gpu/isometric-solid.png), and
[underside cavity view](verified/gpu/cavity.png). The stepped rim, curved cover,
narrowing transition, wrist opening and inner skin are visible. No visible gaps
or inverted patches were found in those views. The sampled flat shading is
intentional. The [viewer](verified/gpu/viewer.html) remains an immutable snapshot;
the [native checkpoint](verified/gpu/document.json) retains editable intent.

## Checks and limits

Root ran `python3 scripts/check.py gpu --out artifacts/elbow-primitives/checks-final`:
**1,018 workspace tests passed, zero failed, one existing manual diagnostic ignored**.
Formatting, strict workspace Clippy, release build, 24 Python checks, reference
smoke and actual GPU smoke passed. The check runner and retained acceptance used
the same executable SHA256, `29780887ea41f4cae1e0e82d2201f07db702cbb2e5a2733597087af30ca1a948`.
All 37 source/input manifest fingerprints match the reviewed checkout.
A final documentation pass checked 100 files and 730 local links.

[Workspace check summary](checks-final/summary.json) and
[schema/documentation report](schema-audit/report.json).
Schema validation covers 20 schemas, 110 operation contracts and 237 example
requests. The first check attempt stopped at three Clippy findings; their log is
retained in [checks-first](checks-first/summary.json). The findings were fixed.
Additional focused example checks corrected an invalid step name and a mistaken
constructor face count before final acceptance.

The engine retains operation-specific bounds. Shell skins explicitly triangulate;
nonplanar patches require a nonfolding projection; lofts use equal-count loops;
angled bevels require convex trivalent neighborhoods and affine touched charts.
Fully tilted open bevel chains can reject tiny rounded termination ears.
The fixture's profile spacing and reinforced thickness satisfy the unchanged
precision limits. None of these results extends the native Blender comparison
counts or establishes general bevel/remeshing support.
