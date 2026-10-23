# Character foundations verification

This milestone adds connected soft selection, masks/pins, volume-constrained
relaxation, replayable symmetry, authored sculpt brushes, local quad-edge rotation,
explicit-surface retopology, nondestructive subdivision, multiresolution residuals,
skin weights/transfer, morph targets, pose diagnostics and skinned GLB export.
Optimization remains paused. There is no new Blender parity or performance claim.

The [combined workflow audit](workflow-report.json) passes nine complete mesh
snapshot pairs, three derived preview pairs and five byte-identical GLB pairs on
explicit CPU reference and actual **Apple M5 Pro / Metal** construction. All ten
static exports and the separately exported skinned GLB have zero Khronos errors
or warnings. Derived surfaces and skinning are CPU utilities, even when their
input cage was constructed through Metal.

The initial [whole-workflow comparison](verified/report.json) recorded a one-ULP
placement difference in ten retopology vertices (maximum `2.9802322387695312e-8`),
while all other snapshots and derived previews matched exactly. Its
[original driver](driver-initial.py) is retained with its original hash.
The final fixture separates signed-axis orientation from anisotropic placement,
using the new audited masked transform for placement before projection. The
[focused corrected run](retopo-revised/report.json) matches the complete mesh and
GLB exactly. No geometry tolerance or engine implementation was changed to obtain
that result; the other successful scenarios were retained without redundant reruns.
The [record verifier](verify-records.py) checks those exact scenario boundaries,
the shared frozen binary, source hashes, backend evidence and export validation.

Sol 6.1 agents implemented the shaping, topology and skin modules. Root integrated
the document/program/JSONL APIs and reviewed the combined workflow; agents also
cross-reviewed numerical behavior, exported transforms and persistence guards.
The [API guide](../../docs/character-api.md) and linked feature guides specify the
supported topology, resource bounds, precision rules and state ownership.

The [schema audit](schema-audit/report.json) passes 26 schemas, 124 operation
contracts and 306 example requests. Both new [runnable examples](example-audit/report.json)
also pass all 13 requests using explicit reference execution and file redirection.

Review corrected four numerical issues before acceptance: distant small geometry
no longer sets an unrelated shaping vertex's precision budget; tiny bounded
falloff changes are disclosed in `vertices.quantized`; subdivision evaluates
anchored f64 stencils and rounds once under its existing error limit; and skin
CPU/GLB transforms share quaternion canonicalization, actual inverse matrices and
an encoded inverse-bind precision audit. Whole-mesh validation remains mandatory.
The subdivision change is CPU planning with explicit position recipes through the
configured executor, without an executor fallback or relaxed tolerance.

The [main driver](driver.py) checks independent section-integral volume, symmetry,
fixed landmarks, volume preservation, parameter regeneration, failed-edit
atomicity, stale references, native reopening, coarse-cage retention, multires
save/load, surface membership, aperture boundaries, local density and quad flow.
The [skin driver](verify-skin.py) independently evaluates LBS and decoded GLB joint,
inverse-bind and morph data, checks binding recovery and runs Khronos validation.
It operates on the actual-Metal construction checkpoint but explicitly derives
and exports skin data on the CPU.

The [skin acceptance](skin-verified/report.json) passes on the frozen release:
192 source vertices, 380 triangles, three joints, one ten-vertex smile morph and
seven STEP animation channels. Rest deformation and identical-surface weight
transfer have zero error. Independent canonical-quaternion LBS and decoded GLB
pose reconstruction each differ by at most `1.183e-7`; the source cage is unchanged.
The evaluated pose has no collapsed/reversed triangles or illegal intersections.
The [Khronos report](skin-verified/gltf-validation.json) has zero errors, zero warnings
and two informational messages. The [definition](skin-verified/character.skin.json),
[skinned GLB](skin-verified/character.glb) and [posed viewer](skin-verified/posed.html)
are retained with the protocol and input hashes. Eleven focused skin tests also
cover near-orthonormal transform canonicalization and unrepresentable inverse binds.

The actual-Metal cage was reviewed in [wireframe](verified/gpu/bust/bust-wire.png)
and [shaded](verified/gpu/bust/bust-solid.png) views; the CPU-derived posed triangle
snapshot was reviewed in [wireframe](skin-verified/posed-wire.png). The separate
eye/mouth sheets retain their open holes in the [retopology capture](retopo-revised/gpu/retopo-wire.png).
A supplemental [retopology replay](retopo-revised-gpu-source/report.json) uses the
byte-identical GPU-produced source cage and passes the same exact comparisons.

The fixture is a coarse 192-vertex bust with 178 logical faces and 380 render
triangles, separate eye/mouth retopology sheets and separate local editing patches.
It demonstrates editable modeling contracts, not a finished anatomical character.
Retopology constrains sampled construction vertices, not every patch interior.
Symmetry is retained per authored operation; unrelated edits do not inherit a
global symmetry mode. Detail residuals are world-space and require fixed cage
correspondence. Skinning is linear blend with up to four influences and STEP clips;
pose checks do not certify continuous motion or replace artistic review.

Native checkpoints retain the cage and program. Versioned skin definitions and
multiresolution hierarchies are explicit separate JSON values with correspondence
guards. Regenerated vertex IDs invalidate old detail/binding state rather than
silently attaching it to new vertices.

Verification uses the pinned Rust 1.98.1 toolchain and `CARGO_PROFILE_RELEASE_LTO=off`.
The lockfile and Cargo profiles are unchanged. The frozen release CLI SHA-256 is
`ad7e3be6a1e4d443338b2fe3ed180a1d6bf7a3032fd83d6f3fb865b950db6b35`.
The schema audit uses the existing Python `jsonschema` environment, and GLB checks
use the installed Khronos glTF Validator module. Reproduction commands are in the
[artifact guide](README.md); use fresh ignored directories for routine reruns.

The initial [Clippy attempt](checks-clippy/summary.json) caught an iterator-style
lint in the new export audit while the agent was finishing its correction. Its
original recorded output path was `checks-final`; it is archived as `checks-clippy`.
The subsequent [full check run](checks-final/summary.json) records current results.
An intermediate [workspace attempt](checks-pipe/summary.json) compiled successfully
but was stopped at an older CLI test whose synchronous batch writer deadlocked
against a large schema response. Its original output path was also `checks-final`.
The corrected test harness drains output concurrently; no engine or transport
limit was changed. The completed modeling/export evidence uses the same frozen
binary and is unaffected by this test-only correction.
Development-only debug/preflight outputs are under ignored `artifacts/local/` and
are not final acceptance evidence.

The completed local [workspace checks](checks-final/summary.json) pass **1,117 Rust tests,
zero failures and one existing ignored manual diagnostic**, plus formatting, strict
workspace Clippy and 24 Python runner tests. Explicit reference and actual Apple M5
Pro/Metal smoke sessions pass with exact final mesh equality. [Counted totals](check-totals.json),
[final documentation links](documentation-links-final.json) and the [source/evidence hashes](source-manifest.json)
identify this verification boundary. Optimization remains paused.
