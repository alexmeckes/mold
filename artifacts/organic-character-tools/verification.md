# Organic character tools verification

Optimization remains paused. GPT-6.1 Sol agents implemented connected retopology,
local triangle remeshing, detail transport/reprojection and weight/corrective utilities.
The root agent integrated Rust operations, selections, scalar programs, JSONL request
schemas and native capability guards, reviewed the implementations and tested recovery.
The [API guide](../../docs/character-api.md) documents all request kinds and state ownership.

Model review tightened full-strength paint semantics under locks, the JSON decoding
of integer bone-map keys inside tagged requests, final remesh precision auditing,
shared unselected-vertex preservation, and corrective pose diagnostics. Existing v1
multiresolution world-space semantics and existing skin definitions remain compatible.
New mesh operations require `organic_character_tools_v1`; native guards cover current
content, history and abandoned request receipts.

The [remeshing acceptance](remesh-final/report.json) exercises curved split,
collapse and tangential redistribution fixtures. Twelve complete mesh/prediction
snapshots match between explicit reference and actual Apple M5 Pro/Metal execution;
three GLB pairs are byte-identical. Protected geometry/fields and projected area are
checked independently, and native continuation preserves named outputs. All three
constrained target lengths remain unconverged, as reported rather than hidden.
The [six GLB validations](remesh-final/glb-validation-summary.json) have zero errors
or warnings. The [captured multipass patch](remesh-multipass-final/gpu/review.png) shows
the actual GPU-produced topology, including remaining nonuniform edge lengths.

The [multipass remeshing proof](remesh-multipass-final/report.json) performs three
passes with 24 splits and 34 moved vertices, growing 40 faces to 88. Twenty fixed
vertices and 19 protected edges remain intact; projected area stays 20. All 40
source faces retain valid descendant ancestry. CPU and Metal meshes, predictions,
ancestry and GLBs agree exactly. The edit cap is reported as exhausted, with 58
remaining long edges and 29 short edges; this is intentionally not convergence.

The [topology acceptance](topology-final/report.json) checks five complete CPU/Metal
mesh snapshots and three byte-identical GLB pairs. Eye/lip retopology contains
48 quads and 78 vertices after six connected open-chain strip extensions. The
bridge closes a box-shaped fixture with analytic area 24. The projected four-quad
patch has independently checked triangulated area 12.1222129846. Existing source
vertices and fields, native continuation, replay and named outputs are checked.
All six topology GLBs validate without errors or warnings. Surface conformance is
sampled at vertices; quad interiors are not a continuous fit to the reference.
The context OBJ contains separate reference and retopology shells, not a welded head.

The [deformation acceptance](deformation-final/report.json) checks weight painting,
smoothing, 84 explicit mirror pairs and a 15-target shoulder corrective morph.
Locked influences remain exact. The corrective reconstructs the authored targets
with zero measured error, and independent LBS/decoded-export evaluation differs
by at most about 1.031e-7. Three sampled poses pass geometry checks; this does not
certify intermediate motion. The skinned GLB contains three joints, one morph and
seven STEP channels and validates without errors or warnings.

Rigid detail transport matches the rotated bust preview exactly. A replacement
bust fitting attempt correctly rejects a displacement outside the existing local
f32 placement bound; its rejection is retained. Positive reprojection uses an
actual changed cage topology (one selected source quad to four replacement quads)
and fits 25 refined samples to the selected detailed layer despite a nearer
unselected layer. Maximum/RMS pre-fit distance is 0.05000000074505806 and analytic
height error is below 7.46e-10. The replacement cage and input hierarchy remain
unchanged. These checks exercise explicit fitting, not automatic detail recovery.

The [schema audit](schema-final/report.json) validates 29 schemas, 128 operation
contracts and 311 example JSONL requests. The new five-request strip example runs
in the CLI integration test; document tests additionally exercise parameter
regeneration, pin resolution, private preparation, replay, rejection atomicity,
native reopening and undo/redo.

Final acceptance drivers use the same release CLI, recorded by SHA-256 in each
report and the [combined evidence audit](workflow-report.json).
Verification uses the pinned Rust 1.98.1 toolchain and `CARGO_PROFILE_RELEASE_LTO=off`;
Cargo profiles, lockfile and dependencies remain unchanged. The topology/remesh path
uses CPU planning/validation plus the configured recipe executor. Skin, subdivision,
detail transport and reprojection are explicitly CPU-derived; no GPU speedup,
Blender parity, automatic quad remeshing or finished character-art claim is made.

Disposable preflight attempts remain under ignored `artifacts/local/`. Reproduction
commands require fresh output paths; see the [artifact guide](README.md). Historical
recorded evidence is retained unchanged.

Final review also reproduced silent loss of a tiny transported displacement after
cage translation. Transport now rejects a meaningful component that cannot survive
f32 placement; only bounded f64 basis arithmetic noise is exempt. Regression tests
cover complete and partial component loss, source atomicity and an oblique-frame
quarter turn. Reprojection retains its selected-hit rounding contract. Earlier
`*-verified` acceptance reports and `schema-audit` retain the pre-fix binary hash;
`*-final` reports and `schema-final` are the final source evidence. The initial
[workspace test attempt](checks-final/tests.log) stopped at a stale expected native
capability list; the final run includes the corrected append-only expectation.

The final [CLI precision regression](detail-precision-final/report.json) retains
the full rejected request and exact before/after cage and history snapshots.
Visual review captures include the [facial strips](topology-final/gpu/face/review.png)
and [corrected shoulder pose](deformation-final/skin/review.png).

The combined audit checks 16 complete CPU/Metal mesh pairs, four predictions,
one full ancestry map and seven byte-identical static GLB pairs. All 14 static
exports and the skinned export have zero glTF errors or warnings. The audit also
checks input, driver, export and report hashes and actual Metal adapter evidence.

The full workspace run passes **1,154 tests, zero failures and 1 existing ignored
manual diagnostic**, plus formatting, strict workspace Clippy, 24 Python checks
and explicit-reference/actual-Metal protocol smoke with exact mesh agreement.
See [test totals](check-totals.json), [runner evidence](checks-final-2/summary.json),
[final documentation links](documentation-links-final.json) and the
[source/evidence manifest](source-manifest.json).
