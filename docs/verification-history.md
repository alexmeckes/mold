# Recorded verification

The paired authoring follow-up (`benchmarks/agent-modeling/astra-verified-edits/results/README.md`, archived)
records 96 accepted revisions on the updated CPU reference build and Blender
5.1.1. All six scores reproduced from the saved files and clocks.

The batch editing trial (`benchmarks/agent-modeling/astra-first-edit/results/README.md`, archived)
records 144 accepted revisions across two SDKs and Blender. The subsequent
verification replay (`benchmarks/agent-modeling/edit-verification/README.md`, archived)
compares full and compact discovery with the same Rust binary and quality
checks. All 48 matched revisions retained the same meshes after switching
between the CPU reference executor and Apple M5 Pro Metal in both orders.

The UV policy report (`artifacts/uv-quality-policy/README.md`, archived) records 14 CPU
model tests, three reference CLI tests and five Python transport tests. A named
panel fails explicit anisotropy/atlas limits despite correct density, then passes
the unchanged policy after UV reprojection. Geometry and other attributes remain
unchanged; native roundtrip and the reopened report are exact. Assessments preserve
document state/history. GPU, visual and performance checks were not run.

The saved GLB fidelity report (`artifacts/saved-glb-fidelity/README.md`, archived) records
14 CPU model tests, five reference CLI tests and 15 Python transport tests.
Read-only verification accepts the retained textured panel with reports identical
to its pre-write checks. UV, roughness and PNG corruptions all pass the generic
geometry check but fail owned fidelity. Input files, source/history and retained
hashes stay unchanged. A CLI diagnostic-field test correction is recorded. GPU,
visual and performance checks were not run.

The embedded PNG export report (`artifacts/embedded-png-export/README.md`, archived)
records 14 CPU model tests, four reference CLI tests and ten Python transport
tests. Explicit texture inputs are validated in Rust, embedded unchanged and
checked through their material bindings before publication. The frozen panel
exports two triangles and one PNG with zero fidelity mismatches; geometry and
independent quality/attribute reports match the previous run exactly. Default
untextured export remains byte-identical. Invalid inputs and image substitutions
reject. A workflow-driver field-access correction is recorded in the evidence.
GPU, visual and performance checks were not run.

The tangent/PBR fidelity report (`artifacts/tangent-pbr-fidelity/README.md`, archived)
records 15 CPU model tests, three reference CLI tests and nine Python transport
tests. The owned export gate now checks exact tangent vec4s/compatibility markers,
PBR factors/alpha semantics and texture URI bindings. Focused tests reject altered
frames, material values and texture references while preserving mirrored UVs and
explicit degenerate-UV fallback. The frozen panel has zero mismatches and identical
GLB bytes and independent quality reports. Texture pixels/packaging, independent
MikkTSpace certification and visual quality remain outside scope. GPU, visual and
performance checks were not run.

The owned GLB fidelity report (`artifacts/glb-fidelity/README.md`, archived) records 13
CPU model tests, three reference CLI tests and nine Python transport tests.
The frozen panel passes exact encoded attribute/material/layout checks with six
checked corners and zero mismatches; GLB bytes and existing independent reports
remain identical to the prior run. Deliberate attribute corruption, signed-zero
changes, missing channels, material swaps and scene drift are rejected. Failed
fidelity withholds bytes. GPU, visual and performance checks were not run.

The optional triangle-stage pipeline report (`artifacts/flip-quality-pipeline/README.md`, archived)
records 28 model tests, three CPU reference CLI tests and seven Python transport
tests. With the frozen panel and identical quality limits, collapse-first repair
fails at the two-triangle floor while one opt-in flip permits accepted LOD and
GLB export. Vertex positions and source document remain unchanged. Independent
post-roundtrip Rust quality/attribute reports and the saved GLB check match the
returned reports. GPU, visual and performance checks were not run.

The count-preserving triangle repair report (`artifacts/triangle-quality-repair/README.md`, archived)
records 16 model tests, one CLI test and four Python transport tests. The frozen
skewed panel passes its authored policy after one planar flip at unchanged vertex
and triangle counts. Initial/final quality and protected-attribute reports equal
independent Rust inspections after native roundtrip. Tests cover exact affine
fields, protected edges, nonplanar rejection, no-op, deterministic work bounds
and global quality plateaus. GPU and visual checks were not run.

The quality-gated GLB export report (`artifacts/quality-lod-export/README.md`, archived)
records nine focused model tests, one CLI integration test and seven Python
transport tests. Both frozen assets export at their exact targets under unchanged
quality limits; saved-file checks exactly equal the in-memory pre-write checks.
The CLI test covers rejected exports, stale revisions, existing files and
symlinks, temporary cleanup, and unchanged source/history. GPU and visual checks
were not run.

The quality-gated LOD pipeline (`artifacts/quality-lod-pipeline/README.md`, archived)
records 23 focused model tests, one CLI test and three Python transport tests.
Its single Rust command accepts the frozen housing at 324 triangles after repair
and the pod at 180, with unchanged limits. Final original-reference quality and
protected-attribute reports equal independent post-roundtrip Rust inspections.
Controlled regression cases reject cumulative drift, protected-field damage and
non-exact targets. GPU, visual and full-workspace checks were not run.

The source quality repair report (`artifacts/quality-repair/README.md`, archived) records
49 focused model tests, one read-only/revision/discovery CLI test, and the frozen
pod/housing repair-to-LOD workflow. The housing reaches a full quality pass at
376 triangles using three atomic three-edge groups, then a guarded LOD reaches
324. Both final assets pass the original-reference screen and exact protected
attribute/native checks. Visual and GPU checks were not run.

The whole-surface LOD guard report (`artifacts/lod-surface-guards/README.md`, archived)
records 42 focused CPU tests and a three-policy comparison on the frozen pod
and housing. The guarded pod reaches 180 triangles and passes all unchanged
screen limits; the housing guard rejects pre-existing source shape violations.
Protected fields and native roundtrips are exact, and the guard report equals
an independent post-roundtrip inspection. GPU and visual checks were not run.

The LOD fidelity comparison (`artifacts/lod-fidelity/README.md`, archived) records 34
focused CPU tests and two equal-count pod/housing comparisons with exact
protected fields and native roundtrips. Local normal and UV metrics improve,
but the pod still fails the unchanged distance screen; legacy defaults remain.
Visual review was unavailable because browser access was disabled. No GPU or
performance claim is made.

The [incremental parameter report](incremental-parameters.md) records 79 focused
tests and a 22-request-per-executor CPU/Metal spacing/count workflow with exact
hierarchy agreement. Paired benchmarks change derived spacing and grow 61→71
modules, preserving source documents, unrelated placements and native histories.
One test's incorrect warm/full diagnostic-parity expectation was corrected after
an old/new executable oracle confirmed both legacy error orders; production code
stayed frozen. Scoped formatting passes. Full workspace tests and Clippy were not
run; cold costs are separate from warm medians.

The [incremental placement report](incremental-placement.md) records 98 focused
integration tests, the two repaired native capability unit tests, and a 17-request
CPU/Metal placement-and-snap recovery workflow with exact hierarchy agreement.
Paired 3/61-module benchmarks preserve complete results, native histories and
unrelated source/placement data across nine edits. Cold calls and live RSS are
reported separately from warm medians. Source hashes stayed frozen; scoped
formatting passed. No full workspace or Clippy run was performed.

The [runtime performance report](mesh-runtime-performance.md) records 157 focused
integration tests, 12 spatial unit tests and exact CPU/Metal smoke agreement.
Paired old/new executables preserve complete results across 21 asset-operation and
10 processing cases, including GLB/native bytes and materialized remesh outputs.
The unchanged document library-test target fails compilation on missing `json!`
imports; the newly built model tests ran directly. Scoped formatting passes with
pre-existing module ordering preserved. Full workspace tests and Clippy were not
run. The report retains initial probe/build issues separately from accepted timing.
Optimization was explicitly authorized for this pass; historical entries below
retain their original scope.

The subassembly report (`artifacts/subassemblies/README.md`, archived) records 79 focused
Rust tests and a first-attempt 69-request CPU reference three-hatch workflow.
Shared dimensions and clip counts update all three nested modules; one service
copy moves independently through a socket offset. Four source meshes support
31→43 leaves; unchanged clip/wall sources, structured preview paths, independent
geometry, selected clearances, GLB hierarchy and native recovery pass. An earlier
closed-pattern checkpoint resaves byte-exactly, and the six-request guide example
passes. Root reviewed exported geometry at shared camera/scale. Review corrections
preceded the build; subsequent changes were CLI-test formatting only. No actual
GPU, full-workspace or performance suite ran; optimization remains paused.

The closed-loop asset-pattern report (`artifacts/closed-asset-patterns/README.md`, archived)
records 65 focused Rust tests and one first-attempt 82-request CPU reference
oval-hatch workflow. A single width/height/count/physical-offset edit regenerates
the plate and seal, while eight→twelve clips preserve their source exactly.
Independent geometry, all cyclic station gaps, selected last/first and clip/seal
clearances, shared GLB meshes, preview isolation and native recovery pass.
An actual earlier surface-attachment checkpoint resaves byte-exactly, and the
three-request guide example passes. Review caught and guarded a wrapped-distance
round-to-endpoint case before the build; its regression passes. No source changed
during verification. Root inspected exported geometry at a shared camera/scale.
No actual GPU, full-workspace or performance suite ran; optimization stays paused.

The surface-driven asset report (`artifacts/surface-asset-attachments/README.md`, archived)
records 52 focused Rust tests and one first-attempt 90-request CPU reference
curved-cover workflow. Six reusable fasteners and a socket-mounted bracket follow
the target bow edit while their source meshes, IDs and revisions remain exact.
Independent contact/barycentric/frame/geometry checks, selected clearances,
preview isolation, shared GLB meshes and native recovery pass. A real earlier
curve-pattern checkpoint resaves byte-exactly, and the four-request guide example
passes. The initial CLI test incorrectly compared the enclosing asset revision
across publication; its test-only correction checks the advancing asset revision
and unchanged part revision separately. Initial and corrected logs are retained;
engine code, fixture and numeric gates were unchanged. Root reviewed exported
geometry at a shared camera/scale. No GPU, full-workspace or performance suite ran.

The curve-following asset-pattern report (`artifacts/curve-asset-patterns/README.md`, archived)
records 39 unique focused Rust tests and the corrected 75-request CPU reference
railing workflow. A shared bend/spacing edit regenerates the rail and changes
five→seven posts while preserving the post source exactly. Independent sampled
stations, geometry, selected gaps, shared export meshes, preview isolation and
native recovery pass. An actual older pattern checkpoint resaves byte-exactly.
The initial tamper-test checksum and redundant exact-axis workflow assertion
failed; both verification-only corrections and failed logs are retained. Engine
code, authored geometry and frozen tolerances were unchanged by those corrections.
Root reviewed exported geometry at a shared camera/scale, including the intended
post/rail gap. No actual GPU, full-workspace or performance suite ran.

The local asset-pattern report (`artifacts/asset-patterns/README.md`, archived) records
33 unique focused Rust tests and one explicit CPU reference vent workflow.
Width/count/tilt changes preserve fixed sources and share one louver export mesh;
selected clearance, preview isolation, undo/redo and native recovery pass. An older
parameterized-building checkpoint loads/resaves byte-exactly. The initial native
capability error lost its required names; the diagnostic was restored and its
focused rerun passes. No guard or tolerance changed. No actual GPU, full workspace
or performance suite ran; optimization remains paused.

The parametric local-assets report (`artifacts/parametric-assets/README.md`, archived)
records 19 unique focused Rust tests and one explicit CPU reference building
workflow. Shared width/height edits preserve eight source documents exactly,
regenerate five sources and move three instances, including a snapped cornice.
Preview, invalid-candidate rollback, undo/redo and native reopen pass. A real older
checkpoint loads/resaves byte-exactly. Initial CLI fixture conflicts and their
test-only correction are retained; no guard or tolerance was relaxed. No actual
GPU, full workspace or performance suite ran for this asset-orchestration change.

The local-parts report (`artifacts/local-parts/README.md`, archived) records 14 unique
focused Rust tests (4 model, 7 document, 3 CLI), an executed JSONL example and
independent-source building/creature workflows. The creature passes on explicit
CPU reference and Apple M5 Pro / Metal with exact final meshes and GLB bytes.
The building passes authored dimensions, isolated height edits and native recovery;
its old-staged-artifact comparison remains failed at the unchanged `1e-5` gate.
Initial test assertions and workflow failures remain in the archive with corrected
reruns and the coordinate diagnosis. No full workspace or performance suite ran;
optimization remains paused.

The three practical asset trials (`artifacts/asset-modeling-trials/README.md`, archived)
record a vented housing, an editable door/window module and a creature head on
explicit CPU reference execution. Geometry and native recovery pass within each
reported scope; building/head overlap uses separate assembly parts, and the
housing's original export precision gate remains failed. Retained reports include
all initial rejections, client corrections and rendered export review. Focused
API checks accompany clearer assembly routing and constructor discovery;
optimization remains paused.

The precise solid-union report (`artifacts/precise-solid-union/README.md`, archived)
records a small two-state angled bracket on explicit CPU reference and Apple M5
Pro / Metal. Both states produce exactly matching meshes, fields and GLBs, one
closed component and independent volume error at most `2.6645352591003757e-15`.
Six focused geometry/document/CLI tests and formatting pass, including one
positive native roundtrip in the final document test. The initial rounded-ring
triangulation failure and subsequent exact-ring fix are retained. No full
workspace suite or exhaustive recovery matrix was run for this addition;
optimization remains paused.

The precise cutting report (`artifacts/precise-cutting/README.md`, archived) records
plane trim, separated named bisect halves, read-only sections and bounded convex
prismatic cuts. Three small fixtures complete CPU reference/Apple M5 Pro Metal
edit-and-recovery workflows. The original joined-intake baseline completes full
recovery; its changed geometry, source fields, export, initial two-transaction
checkpoint and eight invalid-command published-state checks pass. Full native
validation after those invalid commands, changed-state reopening, undo/redo and
the returned-intake stage did not complete. The paired run was stopped; it does
not establish full original-intake recovery acceptance. Exact retained scopes
are in the summary (`artifacts/precise-cutting/summary.json`, archived).

Focused model/document/CLI/device checks, Python checks, strict Clippy, formatting
and reference/actual-device smoke are recorded separately. The workspace
remainder passes 2,408 tests with six ignored diagnostics and one stale capability
assertion excluded, across 455 reported result groups. Root's exact three-name
test expectation correction passed its targeted rerun; those records are separate;
overlapping check counts are not combined into a unique-test total. Earlier
failed and interrupted checks remain diagnostics.

Clipping and topology planning run on the CPU. Final coalesced prism caps use
original rational-ring predicates and coverage certificates; other caps/source
fragments retain represented-f64 triangulation and strict publication checks.
Configured GPU recipes transport anchored targets. The actual Metal post-cut
section probe reuses the exact returned profile and frame; that separate probe
does not establish intake native recovery. Optimization remains paused and no
performance advantage is claimed.

The precise connection pass (`artifacts/precise-connections/README.md`, archived) adds
boundary opening/capping with holes, conforming corner-preserving refinement,
matched quad bridges and explicit seam stitching. Four cases pass all 24 stages
on CPU reference and Apple M5 Pro / Metal, with exact paired meshes, fields,
roles, immutable sources, GLBs and normalized requests. The original intake's
collar/elbow/transition now form one watertight hollow duct; rail and mounting
plate remain separate. Original sources, dimensions, eight-corner elbow and
16 → 24 → 16 collar cycle stay fixed; bridges span the existing 0.125 gaps.
Original corner bits, represented surface coverage and inherited fields pass.
Maximum canonical position/volume errors are 5.329070518200751e-15 and
3.907985046680551e-14; decoded GLB position error is 1.5534106845294104e-7,
under unchanged 2e-6 gates. Export volume remains diagnostic.

Preview, replay, 32 negative checks, coupled full-native atomicity, reopening,
undo/redo and canonical baseline restoration pass. All checkpoints fit 64 MiB
(largest 50,609,618 bytes); connection-capability documents may omit whitespace
when needed without pruning history or changing state/checksums. Review fixed
collapsed final cap triangles with a scoped ear lookahead and enforced declared
stitch motion on actual decoded positions with exact source-bound certificates.
Focused checks pass 11 model, six document and one CLI tests, 395 Python tests,
strict release workspace/all-target Clippy, formatting, CPU/Metal smoke and the
11-request reference example. The complete frozen-source workspace run passes
2,386 tests across 454 groups, with six existing manual diagnostics ignored and
successful doc-test groups for six crates. Static actual-export geometry was reviewed;
browser/material/UV appearance and general exact coincident welding acceptance
are unclaimed. Topology remains CPU work, and zero-position operations may have
no GPU dispatch. Optimization remains paused.

The precise constructor pass (`artifacts/precise-constructors/README.md`, archived) adds
revolution, closed/holed sweep, matched multi-section loft and open-section sweep.
The frozen five-component intake passes its baseline/change/return cycle on CPU
reference and Apple M5 Pro / Metal with exact paired meshes, fields, roles,
immutable sources, GLBs and normalized requests. Worst canonical volume and
position errors are 8.881784197001252e-15 and 5.329070518200751e-15 under unchanged
2e-6 gates. Decoded GLB position error is 1.5534106845294104e-7; export volume is
diagnostic. All native checkpoints stay within 64 MiB (largest 47,000,748 bytes).
Private previews, prepare/commit, replay, ten rejection checks per executor,
full native coupled-batch comparison, changed-state continuation, undo/redo and
canonical baseline geometry/field/role restoration pass. Generated IDs and
history advance. Baseline/returned saves reopen byte-identically; changed-state
full native content compares exactly after reopening.

Review reproduced and fixed an uncapped-loop precision inversion by bounding
recipes with exact conservative authored-section clearances as well as mesh
features. Final focused checks pass 22 Rust tests, 387 Python tests, strict
release workspace/all-target Clippy, two legacy native roundtrips and an
11-request reference example. The coverage report (`artifacts/precise-constructors/coverage-summary.json`, archived)
labels the supplemental workspace invocation begun before the last correction;
it is not a frozen final-source full-suite run. Static decoded actual-GPU exports
were reviewed. Five separate parts and 0.125 interface gaps remain; joined-duct,
analytic-surface and browser/material/UV appearance acceptance are unclaimed.
Retained diagnostics include driver/oracle corrections, a 120-second client
wait failure, interrupted attempts and the thin-loop repro. The final client's
600-second response allowance changes no engine geometry/resource bound.
Source overlays and hashes bind the accepted run; later Markdown edits are
audited separately. Optimization remains paused.

The precise rounded-detailing pass (`artifacts/precise-rounded-detailing/README.md`, archived)
passes the same original enclosure source and combined wall/height/draft cycle
with a capsule opening, rounded recess, blended bosses and segmented lip, plus
three independent simple fixtures. CPU reference and actual Apple M5 Pro / Metal
agree exactly on all 24 stage meshes/IDs, fields, roles, source, GLBs and normalized
requests. Frozen 2e-6 gates pass with worst canonical volume/position errors
5.684341886080801e-13 and 7.993605777301127e-15; decoded GLB position error is
3.747381942531547e-7. Exported f32 volume remains diagnostic. All checkpoints stay
within 64 MiB (largest 54,324,815 bytes), including byte-identical return reopening.
Successful prepare/commit, replay, individual geometry-specific rejection checks,
distinct-feature batch rollback, native continuation and undo/redo pass.
Sixteen focused Rust tests, 374 Python tests, strict release workspace/all-target
Clippy, ten exact old checkpoints and the nine-request reference example pass.
The complete workspace regression passes 2,344 tests across 452 groups, with six
existing manual diagnostics ignored and successful doc-test groups for six crates.
Static decoded-GLB views and fixed-scale
closeups were reviewed separately; browser/material/UV appearance acceptance is
unexecuted. Miter rim joins are not spherical patches. The report retains the
diagnostic preflight's expected source/executable hash drift, complete final
source overlay and post-run Markdown audit. Ordinary f32 and original-panel/Y
surface fidelity limits remain open; optimization remains paused.

The precise solid-detailing pass (`artifacts/precise-solid-detailing/README.md`, archived)
adds planar pockets, parallel-exit openings, integrated pads, physical chamfers and
bounded atomic parameter batches. The original combined enclosure cycle and four
independent primitive controls pass reference and Apple M5 Pro / Metal, with exact
meshes, attributes, roles, source, GLBs and normalized requests. Original fixtures,
source corner domains and 2e-6 gates remain unchanged. Worst canonical volume error
is 1.7053025658242404e-13; maximum checkpoint size is 25,092,680 bytes below the
unchanged 64 MiB cap, with byte-exact returned reopening. The report preserves
earlier winding, role-order, verifier and sequential checkpoint-size failures.
Current checks pass 56 focused Rust tests, 363 Python tests, strict workspace
Clippy, eight old profile checkpoints and CPU/Metal smoke. The full workspace
runtime suite was not rerun. Static export preview review is separate from
unexecuted browser visual acceptance. Optimization remains paused.

The precise profile-solid pass (`artifacts/precise-profile-solids/README.md`, archived)
adds authored f64 draft/stepped/hollow construction and persistent same-kind
parameter edits. The original combined wall/height/draft enclosure cycle passes
CPU reference and Apple M5 Pro / Metal with unchanged inputs and 2e-6 gates.
Changed volume error is 5.684341886080802e-14 and maximum point error is
8.881784197001252e-16. Preview, replay, invalid-edit atomicity, native reopening,
history and exact baseline geometry/attribute/output restoration pass; paired
meshes, content, GLBs and normalized requests agree. Exported f32 volume is a
separate diagnostic. Optimization remains paused; see the report for focused
check counts, source/binary hashes, retained attempts and compatibility scope.
The full workspace run was interrupted during integration-test compilation.
Broader document/model suites were also stopped with unrelated long-running
regressions still active. This milestone claims focused coverage, not a completed
full regression pass.

The precise feature-stack workflow (`artifacts/precise-feature-stack/README.md`, archived)
passes a persistent original-canopy thickness cycle `0.1 → 0.12 → 0.1` on CPU
reference and Apple M5 Pro / Metal. The source is constructed and baked once per
session, saved/reopened at changed thickness, then edited back. Exact source and
unrelated-attribute checks, canonical geometry/output-role restoration, atomic
failure, preview/replay, undo/redo and independent GLB audits pass. Generated IDs
advance; paired executors agree exactly for the same normalized request sequence.
The original 8e-7 exported-thickness gate passes with worst residual
1.4218709798452522e-7. The run summary (`artifacts/precise-feature-stack/canopy/summary.json`, archived)
records all three stages and verifies 979 frozen source files plus its binary.
The complete workspace coverage (`artifacts/precise-feature-stack/checks/coverage-summary.json`, archived)
passes in one invocation: 2,284 Rust tests pass, six existing manual diagnostics
are ignored, and doc tests for six crates pass. Final formatting, 344 Python
tests, strict Clippy and CPU/actual-Metal integration smoke pass as well.
This is not the older multi-control changed recipe and does not add precise Scalar
programs. Mathematical export and f32-consumer diagnostics retain their separate
scope. Optimization remains paused.

The precise surface solids workflow (`artifacts/precise-surface-solids/README.md`, archived)
passes baseline thickness 0.1 and changed thickness 0.12 on CPU reference and
actual Apple M5 Pro / Metal. It uses explicit program baking, f64 shelling/rigid
placement and local-coordinate GLB export. Meshes, IDs and GLB bytes agree
exactly. Independent source geometry and exported triangle/winding/thickness
checks pass, along with previews, request replay, failure atomicity, undo/redo
and native recovery. The post-run audit (`artifacts/precise-surface-solids/checks/post-run-hash-audit.json`, archived)
verifies 974 frozen source files and the executable hash. Maximum model and
exported thickness residuals are 1.1518563880486e-15 and 1.4218709798452522e-7,
both below the original 8e-7 gate. The old precise checkpoint (`artifacts/precise-surface-solids/checks/legacy/report.json`, archived)
loads with exact typed geometry/attribute bits and resaves the same envelope.

The original ordinary-f32 shell rejection remains intact. Original source
operands, target geometry and acceptance gates are unchanged; independent
consumer construction is reordered to avoid temporary contact before precise
roof staging. Export position tolerance applies to f64 serialized-node
evaluation, while the separately reported f32-consumer error can be larger.
Precise Scalar programs and visual acceptance remain unavailable. Optimization
is paused. Earlier failed attempts and corrected verifier assumptions remain
in the retained evidence.
The final coverage summary (`artifacts/precise-surface-solids/checks/coverage-summary.json`, archived)
records 2,274 passing Rust tests across all 442 workspace executables, six ignored
manual diagnostics, successful doc tests, 335 Python tests, strict Clippy and
reference/actual Metal smoke. The original full run encountered a stale chamfer
assertion that also fails on the parent commit. A test-only correction follows
the existing crease policy. The continuation reuses only successful Cargo-fresh
executables and runs the remaining/failed targets and doc tests; the report
distinguishes this split coverage from a single passing invocation.

The connected surface modeling milestone (`artifacts/connected-surface-modeling/README.md`, archived)
is **partially accepted**. Quad sheet output, variable open sections and welded
open-chain lofts are implemented. The
primitive-only workflow (`artifacts/connected-surface-modeling/primitive-workflow/summary.json`, archived)
passes baseline and changed controls on explicit CPU reference and actual Apple
M5 Pro / Metal, with exact meshes, IDs, assemblies and GLB bytes. It excludes the
shell step, retaining a welded roof/fascia/lip source mesh and splitting face
groups only for assembly viewing. Independent vertex/area/topology checks and
transactional/native recovery cover that narrower scope.

The original finished canopy rejects at `quad_shell` before staging on both
executors: CPU report (`artifacts/connected-surface-modeling/connected-surfaces-reference-2/summary.json`, archived)
and Metal report (`artifacts/connected-surface-modeling/connected-surfaces-gpu-2/summary.json`, archived).
Baseline thickness 0.1 has nearest-f32 Y error `2.0021359059541055e-7` above
`2.0000000298023224e-7`; changed thickness 0.12 has error
`1.3491597083969964e-7` above `1.155799453074431e-7`. Targets and precision guards
remain unchanged. The [feature guide](connected-surface-modeling.md#connected-canopy-fixture-and-verification-status)
records the exact target and local-feature operands, distinguishing these actual
rejections from a separate hypothetical synthetic staged-thickness failure.
Final scoped checks pass **191 Rust tests**: 17 model (6 chain, 5 variable sweep,
6 rail), 13 document, 136 native, 21 CLI, one schema-contract, one program
preallocation-bound and two GPU-crate tests (explicit CPU reference and actual
Apple M5 Pro / Metal, with 31 Metal dispatches). Quick integration passes
formatting, strict workspace Clippy, release CLI build, reference smoke and
332 Python tests. The primitive post-run hash audit (`artifacts/connected-surface-modeling/primitive-workflow/post-run-hash-audit.json`, archived)
verifies 967 frozen source hashes and the executable hash. Maximum coordinate,
area and unrelated-volume errors are `1.0656095845718028e-6`,
`1.7209692042552405e-6` and `7.152557407463789e-9`, below their unchanged `2e-5`,
`2e-4` and `2e-5` bounds. The legacy proof (`artifacts/connected-surface-modeling/checks/legacy/report.json`, archived)
loads old baseline/changed checkpoints exactly and freshly regenerates their
triangle meshes, IDs and attributes exactly. These passing checks do not clear
the finished-canopy rejection.
Visual review remains unavailable because browser use is disabled in Work
settings. The full workspace runtime suite was not rerun. No complete
finished-shell or performance acceptance is claimed. Optimization remains paused.

The rail-guided canopy workflow (`artifacts/rail-guided-surfaces/README.md`, archived)
passes baseline and changed width, curvature and section controls on explicit
CPU reference and actual Apple M5 Pro / Metal, with exact meshes, IDs, assemblies
and GLB bytes. The paired summary (`artifacts/rail-guided-surfaces/workflow/summary.json`, archived)
records maximum vertex error 3.662109378410605e-6, sheet-area error
5.608142558788387e-6 and closed-volume error 1.4327228315957896e-6 under frozen
2e-5, 0.0002 and 2e-5 bounds. Open roof/gutter boundaries and the separate closed
support pass independent checks; an unrelated component remains exact under
fresh IDs. **13 model tests, 25 document tests, 134 native tests, 20 CLI tests,
1 schema test, 2 GPU-crate tests (reference and actual Metal), and 325 Python
tests** pass, plus formatting, strict workspace Clippy, release build and reference
smoke. The workflow verifies 956 frozen source hashes and its executable hash,
read-only diagnostics, preview/commit, regeneration, live replay/undo/redo,
current-state native recovery and GLB export. Components remain separate; no
welded-contact, collision-clearance, structural or analytic-continuity result is
claimed. Visual review was unavailable because local browser use is disabled in
Work settings. The full workspace runtime suite was not rerun. Optimization
remains paused; no performance result is claimed.

The sampled path shaping workflow (`artifacts/path-shaping/README.md`, archived) passes
baseline and shared radius/opening-width edits on explicit CPU reference and
actual Apple M5 Pro / Metal with exact source meshes, IDs, assemblies and GLBs.
It composes physical-distance splits, planar offset rails, exact endpoint joining,
circular corner samples and deformation of an existing ribbed panel. Independent
vertex and volume errors are at most 3.888252408046355e-6 and
9.844870284547724e-7 under unchanged 0.0002 bounds; sampled station diagnostics
pass 1e-12. The 200-vertex/396-triangle panel retains detail and attributes;
physical openings and the final authored 0.02 world-Z gap pass scoped checks.
An unrelated consumer remains exact under fresh IDs. **5 path geometry tests,
6 deformation tests, 16 document/resource tests, 4 native/prefix/order tests,
3 CLI tests, 1 schema test, 1 actual Metal GPU test and 317 Python tests** pass,
plus formatting, strict workspace Clippy, release build and reference smoke.
The paired workflow verifies 948 frozen source hashes and its executable hash,
preview/replay, undo/redo, native recovery and GLB export. Earlier presentation
overlap, fixture-count mistakes, canceled stale GPU work and failed format/Clippy
checks remain separate from final acceptance. Visual review was unavailable
because local browser use is disabled in Work settings; no visual acceptance is
claimed. The full workspace runtime suite was not rerun. Optimization remains paused.

The curve-driven walkway workflow (`artifacts/curve-driven-modeling/README.md`, archived)
passes baseline and shared bend/rail-section edits on explicit CPU reference and
actual Apple M5 Pro / Metal, with exact source meshes, IDs, assemblies and GLBs.
Independent cubic/trim/reverse stations, repetition frames, loft dimensions and
volumes, closed seam topology, scoped opening clearance and sampled vertical gaps
pass the frozen bounds. Maximum position error is 7.735498286365328e-6 and volume
error is 2.3228323956236974e-6 under the unchanged 0.0002 bounds. One unrelated
consumer retains exact geometry, connectivity, attributes and placement under
fresh IDs. **7 authored-curve model tests, 2 closed-sweep tests, 10 document tests,
4 focused native/prefix/order tests, 2 CLI tests, 2 final Metal GPU tests and 311
Python tests** pass, plus format, strict Clippy, release build and reference smoke.
The frozen workflow verifies 940 source hashes and its executable hash; earlier
developmental oracle rejection and the final nearest-f32 presentation-frame check
remain documented. Source Y-up maps through one rigid assembly transform to the
viewer's Z-up and the exporter's glTF Y-up. Visual review was unavailable because
local browser use is disabled in Work settings; no visual acceptance is claimed.
The full workspace runtime suite was not rerun. Optimization remains paused.

The reusable curves/profile workflow (`artifacts/reusable-curves-profiles/README.md`, archived)
passes two shared-resource variants on explicit CPU reference and actual Apple
M5 Pro / Metal with exact meshes, IDs, assemblies and GLBs. Independent sampled
sections, incidence and volumes pass; maximum section error is 6.181222467205316e-8
under the unchanged 0.0002 bound. An unrelated consumer retains exact geometry
and attributes under fresh allocation IDs. **4 model tests, 5 document tests,
4 focused native tests, 1 CLI diagnostic test, 2 focused GPU tests and 306 Python
tests** pass, plus format, strict Clippy and reference smoke. Frozen final-source
Metal runs and earlier failed staging diagnostics are retained. Visual review
was unavailable; no visual acceptance is claimed. The full workspace runtime
suite was not rerun. Optimization remains paused.

The composable plants workflow (`artifacts/composable-plants/README.md`, archived) adds
multi-fork branch graphs, asymmetric leaves, connected grass/rosettes and a shared
root-to-trunk collar. Baseline and changed cases pass explicit CPU reference and
actual Apple M5 Pro / Metal with exact source meshes, IDs, assemblies and paired
full/plants GLBs, while preserving the house. Focused model, document/native and
two GPU tests pass; **306 Python tests**, strict Clippy, format and reference smoke
pass. Exact logs, frozen hashes and the initial rejected collar target are retained.
The full workspace runtime suite was not rerun. Visual review was unavailable
because local browser use is disabled in Work settings; no visual acceptance is
claimed. Optimization remains paused.

The vegetation workflow (`artifacts/vegetation-modeling/verification.md`, archived) adds
shared single-Y branch networks, leaf blades, joined fronds and lobed root flares.
Both woodland variants pass on CPU and Apple M5 Pro / Metal with exact source
meshes, IDs, assemblies and four paired full/vegetation GLBs. **19 model tests**,
**7 document/native tests**, one actual GPU test covering eight cases, **265 Python
tests**, four runtime examples, strict Clippy and reference smoke pass. Independent
checks cover authored sections/leaf points, junction topology, root volume, foliage
attachments and unchanged house geometry under fresh revision-scoped IDs. Two
initial verifier assumptions about f32 frames and cross-revision IDs were corrected;
failed attempts and recovery evidence (`artifacts/vegetation-modeling/review-notes.md`, archived)
are retained. Authored controls and geometric bounds were unchanged. The full
workspace runtime suite was not rerun. Optimization remains paused.

The building shell workflow (`artifacts/building-shell-modeling/verification.md`, archived)
adds joined wall paths/openings, footprint roofs and two-flight L/U stairs. Baseline
and changed two-story L houses pass on CPU and Apple M5 Pro / Metal with exact
source meshes, IDs, assemblies and four paired full/cutaway GLBs. **14 model tests**,
**6 document/native tests**, one actual GPU test covering nine construction cases,
**236 Python tests**, strict Clippy and reference smoke pass. Independent acceptance
includes roof interior slopes, gable closure, foundation coverage, opening voids and
stair/floor connections. A false closure rejection in the first attempt was fixed
using exact orientation in the checker; geometry and frozen targets were unchanged.
The full workspace runtime suite was not rerun. Optimization remains paused.

The site access workflow (`artifacts/site-access-modeling/README.md`, archived) adds
absolute-elevation corridors, explicit target-surface cut/fill, retaining walls
and 1–29-riser stairs with landings. Baseline and changed hillside entrances pass
on CPU and Apple M5 Pro / Metal with exact source meshes, entity IDs, assemblies
and four paired GLBs. **32 model tests**, **13 document/native tests**, one actual
GPU comparison covering all four operations, **227 Python checks**, strict Clippy
and reference smoke pass. Independent overlays, volumes, stair connections and
strict represented slope bounds pass. Exact scope and review corrections (`artifacts/site-access-modeling/verification.md`, archived).
The full workspace runtime suite was not rerun. Optimization remains paused.

The terrain site modeling workflow (`artifacts/terrain-site-modeling/README.md`, archived)
adds bounded grading, irregular footing solids, variable-width rounded profile
strips, shared T/Y junctions and explicit current-state checkpoints. Baseline and
changed courtyard cases pass on CPU and Apple M5 Pro/Metal with exact meshes, IDs,
assemblies and four paired GLBs. **22 model tests**, **32 document/native/schema tests**,
the CLI checkpoint test, GPU fixtures, **219 Python tests**, strict Clippy and
reference smoke pass. Exact scope and retained evidence (`artifacts/terrain-site-modeling/verification.md`, archived).
The full workspace runtime suite was not rerun. Optimization remains paused.

The terrain environment workflow (`artifacts/terrain-environment/README.md`, archived)
adds heightfields, terrain-following strips, sampled rigid support and controlled
stylized trees. Baseline and changed terrain pass with exact CPU/Metal source
meshes, assemblies and four paired GLB exports. Foundation/path checks, 720
tree-to-house-shell clearance pairs per case, replay, undo/redo and per-case native
reopening pass. Accumulated history still exceeds the unchanged 64 MiB checkpoint
limit; the retained run verifies atomic rejection and fresh per-case checkpoints.
Exact scope, reuse and checks (`artifacts/terrain-environment/verification.md`, archived).
Optimization remains paused.

The coupled building workflow (`artifacts/environment-building/README.md`, archived)
adds dimensional building controls, sloped support and read-only named-instance
clearance inspection. Baseline, resized and sloped cases pass on CPU and actual
Apple M5 Pro/Metal with exact source meshes, reports and six GLBs. **33 focused
Rust tests**, **203 Python tests**, strict workspace Clippy and reference smoke
pass. Review fixed thin-triangle distance overestimation, placed-world self-contact
and ordinary shader intermediate rounding without changing the frozen controls
or comparison gates. Exact scope and retained failed regressions (`artifacts/environment-building/verification.md`, archived).
The full workspace runtime suite was not rerun. Optimization remains paused.

The cottage environment workflow (`artifacts/environment-cottage/README.md`, archived)
composes 43 reusable parts and 156 instances using existing primitives. CPU and
Apple M5 Pro/Metal agree exactly on source meshes, resolved assemblies and both
door-pose GLBs. Doorway/fence probes, bounded tree/roof checks, request replay,
native reopening and 10 focused Python tests pass. The final preview received
visual review. No Rust algorithms changed and the workspace runtime suite was
not rerun. Exact scope (`artifacts/environment-cottage/verification.md`, archived).
Optimization remains paused.

The profile solid construction pass (`artifacts/profile-solid-construction/README.md`, archived)
adds concave drafted, stepped and hollow bodies. Three frozen cases pass on CPU and
Apple M5 Pro/Metal. **Acceptance is partial:** combined wall/height/draft regeneration
exceeds its volume gate (4.14335e-6 error versus 2e-6 allowed), despite valid geometry,
recovery and exact CPU/GPU mesh/GLB agreement. **136 distinct focused Rust tests**,
**179 Python tests**, formatting, strict Clippy and reference smoke pass.
Exact verification scope (`artifacts/profile-solid-construction/verification.md`, archived).
The full workspace runtime suite was not rerun. Optimization remains paused.

The planar offset modeling pass (`artifacts/planar-offset-modeling/README.md`, archived)
adds miter, bevel and sampled-round joins, trim bands, bounded topology events and
attributed profile extrusion. The frozen concave armor/slot workflow passes on CPU
and Apple M5 Pro/Metal, with exact meshes/GLB, width regeneration and native recovery.
**135 distinct focused Rust tests**, **174 Python tests**, formatting, strict
workspace Clippy and reference smoke pass. Topology events remain bounded to the
orthogonal miter arrangement; the full workspace runtime suite was not rerun.
Exact verification scope (`artifacts/planar-offset-modeling/verification.md`, archived).
Optimization remains paused.

The rounded-edge modeling pass (`artifacts/rounded-edge-modeling/README.md`, archived)
accepts both frozen attributed partial/complete enclosure chains on CPU and actual
Apple M5 Pro/Metal, including radius regeneration, native recovery and exact stage
meshes/GLB. **46 distinct focused Rust tests**, **170 Python tests**, format, strict
workspace Clippy and reference smoke pass. Selected creases are consumed and
unselected descendants preserved within degree-one/complete-degree-three bounds;
creased degree-two junctions still reject. The full workspace runtime suite was not
rerun. Exact verification scope (`artifacts/rounded-edge-modeling/verification.md`, archived).
Optimization remains paused.

The seam-aware bevel and mixed surface inset pass (`artifacts/seam-bevel-mixed-inset/README.md`, archived)
completes the unchanged original attributed-box chain and two new mixed/shell
inset→extrude workflows on CPU and actual Apple M5 Pro/Metal, with exact stage
meshes and exports. **50 distinct focused Rust tests**, **165 Python tests**,
strict workspace Clippy and reference smoke pass. The earlier six-case suite
also passes on reference. Incident bevel creases, fillet seams and the separate
bridge-shell precision case remain bounded rejections. Explicit inset cap
diagonal retention is an intentional regeneration behavior change documented
in the exact verification scope (`artifacts/seam-bevel-mixed-inset/verification.md`, archived).
The full workspace runtime suite was not rerun. Optimization remains paused.

The core primitive composition pass (`artifacts/core-primitive-composition/README.md`, archived)
broadens existing inset and extrusion contracts and checks frozen planar, concave,
curved and mixed-face edit chains. Its verification report (`artifacts/core-primitive-composition/verification.md`, archived)
records **70 distinct focused Rust tests** (including actual Metal), **159 Python
tests**, strict Clippy and reference smoke. Five workflows complete on both CPU
and Metal with exact stage meshes/GLB; the original attributed-box bevel rejects
protected seams, and the bridge-shell extension retains its precision rejection.
Overall workflow acceptance remains partial. Optimization remains paused.

The orientation fitting pass (`artifacts/orientation-surface-fitting/README.md`, archived)
adds independent finite normal/tangent constraints, named conflict diagnostics and
private CPU jobs with progress, cancellation and work budgets. Independent curved
targets pass publication, native recovery and CC1 continuation; actual Metal
execution agrees exactly with the CPU reference. **Surface acceptance remains
incomplete.** Both unchanged larger fixtures enter fitting, then their reference
and Metal-configured jobs cancel cleanly after the declared wall-time window with
unchanged meshes. No candidate is published; new recovery and frozen quality gates
remain unexecuted. Root verification passes **115 distinct focused Rust
tests**, including two actual Apple M5 Pro/Metal tests, and **152 Python tests**,
plus formatting, strict workspace Clippy and reference smoke.
Exact verification scope (`artifacts/orientation-surface-fitting/verification.md`, archived)
records review corrections, final versus workflow binary hashes, and repeated tests.
The complete workspace runtime suite was not rerun. Optimization remains paused.

The reference-guided reconstruction pass (`artifacts/reference-guided-reconstruction/README.md`, archived)
adds exact finite-sample influence reports, bounded connected f64 position/frame
fitting and composed precise targets. **Surface acceptance remains incomplete.**
The original panel rejects conflicting shared-corner frame targets before geometry
dispatch, with unchanged source and authored controls. The expanded Y model and
CPU/Metal-configured fitting attempts time out within their 1,800-second execution
windows without a candidate; its quality gate and new recovery remain unexecuted.
A timeout supplies no infeasibility conclusion. Focused checks pass **93
distinct Rust tests**, including seven actual Apple M5 Pro/Metal tests, and **151
Python tests**. Exact verification scope (`artifacts/reference-guided-reconstruction/verification.md`, archived)
distinguishes bounded regression success from the original and Y workflow gates,
and records final versus superseded binaries. The complete workspace runtime
suite was not rerun. Optimization remains paused.

The precise junction finishing pass (`artifacts/precise-junction-finishing/README.md`, archived)
adds f64 blending rows, position-constrained fairing, semantic spatial selections
and read-only diagnostics. **Acceptance remains partial.** The Y fixture passes
CPU/Metal composition and native continuation with exact mesh agreement, but its
1,156-sample fidelity gate fails. The original composed attempt rejects at the fold
guard; smaller-motion private candidates validate but fail the unchanged
2,890-sample gate. Final verification passes **44 focused Rust tests**, including
actual Apple M5 Pro/Metal, **145 Python tests**, strict workspace Clippy, formatting
and the reference smoke. Exact verification scope (`artifacts/precise-junction-finishing/verification.md`, archived)
distinguishes final regressions from earlier workflow binaries. The complete
workspace runtime suite was not rerun. Optimization remains paused.

The precise modeling boundary (`artifacts/precise-modeling-boundary/README.md`, archived)
adds opt-in f64 storage, compensated GPU recipes, production attributes and
validation, bounded subdivision and separate document/API/native recovery.
**Acceptance remains partial.** The original panel now constructs and recovers on
reference and actual Apple M5 Pro/Metal with all 45 mouths and 208 canonical coarse
targets unchanged. The cage and both subdivision meshes agree exactly. All 2,890
quality samples remain covered, but the original one-pass gate fails on normal
variation and worst height error; the second pass also fails. The nominal blend-2
control passes meaningful regeneration and recovery. Root verification passes
**1,883 workspace Rust tests** (six diagnostics ignored), followed by **seven final
precise-document tests** including one new allocator-history regression, plus
**136 Python tests**. Strict Clippy, formatting and reference/actual Metal smoke
pass. Verification scope and binary distinctions (`artifacts/precise-modeling-boundary/verification.md`, archived)
separate these checks from the failed fidelity gate. Optimization remains paused.

The readability and agent guide pass (`artifacts/readability-agent-guide/README.md`, archived)
shortens the entry documentation and separates chart certification, station routing
and workflow stages without changing contracts or precision bounds. Verification
passes **22 focused Rust tests including four manual exports, 110 Python tests**,
strict workspace Clippy, the reference smoke and updated README examples. All four
diagnostic exports match retained bytes. The limited synthetic control retains
exact indexed mesh/GLB equality on reference and actual Apple M5 Pro/Metal; the
original panel still rejects atomically at coarse world-f32 placement. Its quality
gate remains unexecuted. The full workspace runtime suite was not rerun.
Optimization remains paused.

The inverse profile chart milestone (`artifacts/inverse-profile-charts/README.md`, archived)
adds explicit normal-offset mapping, immutable-reference chart frames and bounded
station-delta transport. **Acceptance remains partial.** All 45 original mouth
inverses and physical bands pass, with independent numerical agreement, but the
unchanged original panel rejects atomically at coarse world-f32 placement on
reference and actual Apple M5 Pro/Metal. Its strict 2,890-sample quality gate is
unexecuted. The explicitly labeled blend-1024 small-motion synthetic control
passes publication/recovery and exact indexed mesh/GLB parity; the nominal blend-2
control still rejects. Final verification executes **42 distinct routine Rust
tests plus 3 explicitly invoked ignored diagnostics (45 distinct executed), and
110 Python tests**, all host checks on the root CPU. Strict workspace Clippy,
formatting and quick reference smoke pass. Final-CLI actual Metal control meshes
and GLBs match the earlier workflow snapshot exactly. The full workspace runtime
suite was not rerun. Exact check scope and logs (`artifacts/inverse-profile-charts/verification.md`, archived)
retain executor and binary distinctions. Optimization remains paused.

The curved junction and precision follow-up (`artifacts/curved-junction-precision/README.md`, archived)
adds explicit background/band contracts and a private coordinate-storage prototype.
**Acceptance remains partial.** A synthetic planar-reference control passes API
publication, recovery and exact reference/Metal mesh and GLB comparison. The
unchanged original curved panel rejects atomically on both executors; its strict
quality gate remains unexecuted. All twenty prior Y reports fail the newly adopted
fidelity gate. Ten private f64/anchored shell candidates pass bounded numerical
audits, but production precise storage and shelling remain unfinished. Focused
verification passes **149 distinct Rust tests and 104 Python tests**, strict
workspace Clippy, formatting, the reference smoke and a final-binary Metal control.
The full workspace runtime suite was not rerun. Optimization remains paused.

The dimensional junction milestone (`artifacts/dimensional-junction-modeling/verification.md`, archived)
adds bounded width/depth/radius/blend controls and multiple physical blending rows,
with scalar programs, semantic outputs and native recovery. **Acceptance is partial.**
The original curved incoming sections remain unsupported, the frozen +10° branch
variant rejects at strict f32 placement, and normal-shell finishing is blocked by
the same precision policy. The nominal Y retains all 1,156 quality samples, but
central normal RMS error is about 19° against its independent target; finite
fairing improvement does not establish target fidelity. Twenty complete indexed
CPU/Metal mesh pairs and twenty GLB byte pairs match; all forty GLBs pass Khronos
validation with zero errors or warnings. The root workspace gate passes **1,819
Rust tests** (one existing diagnostic ignored), plus reference and actual Metal
smoke; final Python checks pass **99 tests**. Full per-stage outcomes and validation
scope are retained in the report. Optimization remains paused.

The profile junction and row-control milestone (`artifacts/full-profile-junctions/verification.md`, archived)
adds bounded junction-core replacement and whole joining rows, composed with
existing constrained fairing. The combined 230-face region covers all five profile
bands; only 30 core faces change topology. All 2,890 frozen samples remain covered,
with junction normal RMS reductions of **1.13%** against the legacy target and
**4.12%** against the analytic target. Normal variation and several height/mean
errors regress explicitly. Eight complete indexed CPU/Metal mesh pairs and eight
GLB pairs match; all 16 GLBs validate cleanly. Full-history edited save exceeds
64 MiB, while verified staged finishing checkpoints fit at up to **63,615,685 bytes**.
The root workspace gate passes **1,805 Rust tests** and final Python checks pass
**90 tests**. Optimization remains paused.

The surface topology transition milestone (`artifacts/surface-topology-transitions/verification.md`, archived)
adds generated pole-splitting patches, controlled shoulder replacements and
finite tangent-controlled junction patches. The same curved panel has **1,023
cage → 2,134 shell → 8,536 subdivision quads**. All **12 complete CPU/Metal mesh
pairs and 12 GLB pairs** agree exactly; all 24 exports pass Khronos validation
without errors or warnings. Editable recovery passes within the original 64 MiB
native limit using exact source-reference subsets, verified against complete
full-reference cages. The workspace gate passes **1,788 Rust tests**; the final
Python suite passes **82 tests**. Central interior height RMS improves
**0.002780 → 0.001880**, while junction variation changes only about **0.0285%**,
junction normal RMS regresses slightly and worst junction metrics are unchanged.
All ten physical quality grids retain full coverage and all regressions are
recorded. Optimization remains paused.

The authored path-finishing milestone (`artifacts/authored-path-finishing/verification.md`, archived)
adds guided interior rows/poles, physical branch blends/supports, rounded/tapered
endings and true shared-topology boundary outlets. The combined panel has
**1,024 cage → 2,136 shell → 8,544 subdivision quads**, exactly reaching the
shell's unchanged source-face ceiling. All **20 complete CPU/Metal mesh pairs and
20 GLB byte pairs match exactly**; all 40 exports pass Khronos validation without
errors or warnings. Both native cages reopen, restore parameters and derive their
finishes. The final gate passes **1,769 Rust tests** and **76 Python tests**, strict
Clippy and reference/Metal smoke. Quality remains mixed: worst junction-normal
deviation against the legacy cage increases **33.3° → 45.3°**, while deviation
against the independently authored rounded-junction target decreases **24.1° →
15.1°**. High-valence fill, finite sampling and precision/resource limits remain
explicit. Optimization remains paused.

The authored surface-path milestone (`artifacts/authored-surface-paths/verification.md`, archived)
adds paths independent of source edges, sampled circular turns and station controls,
concave closed borders, and one shared-topology branch. The curved panel has
**678 cage → 1,436 shell → 5,744 subdivision quads**. Eight complete CPU/Metal mesh
pairs and eight GLB pairs agree exactly; all sixteen exports validate without
errors or warnings. Both native cages restore parameters and derive their finishes
with zero detected intersections. The final gate passes **1,744 Rust tests**,
strict Clippy and reference/Metal smoke; the final Python suite passes **67 tests**.
High-valence interior fill and finite smoothing loss remain explicit: the branch
junction has a worst sampled normal deviation of **33.3176°** against the cage.
Native bounds and precision guards are unchanged. Optimization remains paused.

The surface-following profile milestone (`artifacts/surface-profiles/verification.md`, archived)
adds curved-source runs, bounded T/Y junctions, convex closed borders and controlled
terminations. The editable shoulder has **909 cage → 1,850 shell → 7,400 subdivision
quads**. Seven complete CPU/Metal mesh pairs and seven GLB pairs agree exactly;
all fourteen workflow exports validate without errors or warnings. Reopened cages
restore parameters and derive baseline/changed finishes with zero detected CPU
spatial intersections. Worst sampled cap-normal error improves while mean normal
and height errors regress. The final gate passes **1,724 Rust tests**, strict
Clippy and reference/Metal smoke; the final Python run passes **60 tests**.
Native persistence retains the cage plus complete recipe within the unchanged
64 MiB bound. Optimization remains paused.

The flexible profile milestone (`artifacts/extended-profiles/verification.md`, archived)
adds bounded oblique Y junctions with variable sections, closed convex circuits,
true boundary outlets and explicit shoulder rows. The editable panel has
**930 detailed → 1,930 shell → 7,720 subdivision quads**. Independent recovery
checks distinguish geometry changes from ID allocation and verify full native
rollback. Finite shoulder mean errors improve while peak normal error and
variation worsen. The Blender suite now measures complete bevel endpoint
differences separately from its matched shared interior. The final gate passes
**1,707 Rust tests and 54 Python tests**, strict Clippy and reference/Metal smoke.
Native persistence uses the editable authoring cage plus recipe: saving the full
high-detail history exceeded the existing 64 MiB bound. Optimization remains paused.

The modeling composition milestone (`artifacts/modeling-composition/verification.md`, archived)
adds connected curved sections through supported turns/branches, denser quad end
layouts and authored-direction shelling of already detailed surfaces. The combined
panel has **419 detailed → 886 shell → 3,544 subdivision quads**. Eight CPU/Metal
mesh pairs match exactly, six GLB pairs are byte-identical and all twelve exports
validate without errors or warnings. The native Blender suite compares six
cut/bevel/shell/bend/subdivision cases with explicit end, UV and tessellation policy
differences. Finite end normal/height errors improve while some local normal
variation worsens; pinching, oblique graph and downstream precision limits remain.
The final gate passes **1686 Rust tests and 51 Python tests**, strict
Clippy and reference/Metal smoke. Optimization is paused.

The curved profile sections milestone (`artifacts/curved-profile-sections/verification.md`, archived)
adds authored wall knots, Hermite taper depth and annular quad end rows for bounded
individual straight ribs/channels through Rust, selections, Scalar programs and
native recovery. The receiver has **792 base-shell → 928 ribbed-body → 3,712
subdivision quads**; the rib is solid on a pre-shelled body. Twelve CPU/Metal mesh
pairs match exactly; ten GLB pairs are byte-identical and all twenty exports validate
without errors or warnings. Against the same newly authored curved target, sampled
RMS height error falls about 30.3% and RMS normal error about 26.9%, while peak normal
error and raw normal variation worsen. End pinching and downstream precision/shell
limits remain explicit. The full gate passes **1,662 Rust tests and 38 Python tests**,
strict Clippy and reference/Metal smoke. Optimization is paused.

The profile transition controls milestone (`artifacts/profile-transition-controls/verification.md`, archived)
adds independent physical floor/shoulder collars, controlled taper poles and
crease-aware finite patch fairing through Rust, JSONL, Scalar programs and native
recovery. The unchanged-dimension receiver uses **462 flat → 992 shell → 3,968
subdivision quads**. Twelve CPU/Metal mesh pairs match exactly; ten GLB pairs are
byte-identical and all 20 exports validate cleanly. The full gate passes **1647
Rust tests and 36 Python tests**, plus strict Clippy and reference/Metal smoke.
Fixed physical cap samples show about 34% lower ramp RMS error and 38% less
transverse variation, with 21% higher RMS normal variation. End pinching and
strict downstream shell precision remain explicit limitations. Optimization is paused.

The connected profile network milestone (`artifacts/quad-profile-networks/verification.md`, archived)
adds multi-segment channels/ribs, connected planar T/Y/X trees, variable sections,
finite caps and true boundary outlets through Rust, JSONL and native recovery.
The receiver workflow has **430 flat quads → 928 shell quads → 3,712 subdivision
quads**. Eight CPU/Metal mesh pairs match exactly; six GLB pairs are byte-identical
and all 12 exports validate without errors or warnings. Independent geometry,
normal offsets, bend invariants and recovery pass. Review added convexity-checked
cap templates with an oblique-input fallback. Rib cap/shoulder pinching and strict
feature-relative precision remain documented limitations. The full workspace gate
preceded the final cap refinements; final focused CPU/Metal checks pass as recorded.
Optimization remains paused.

The local profiled junction milestone (`artifacts/quad-profile-graphs/verification.md`, archived)
adds explicit floor/wall/shoulder profiles, shared planar T/Y/X junctions, closed
caps and true sheet-boundary mouths with exact outside preservation. The forearm
workflow has **147 cage quads → 334 shell quads → 1,336 subdivision quads**.
Seven CPU/Metal mesh pairs match exactly; five GLB pairs are byte-identical and
all ten exports validate cleanly. Independent geometry, full regeneration and
native continuation pass. Convex floor layout preference fixes the reviewed
T-junction subdivision contact; bounded mouth fallbacks and downstream limits
remain documented. Optimization remains paused.

The branching quad detail milestone (`artifacts/quad-detail-junctions/verification.md`, archived)
adds sampled shared T/Y/X relief, nodal width/depth transitions and a recessed
channel attached to an interior raised rim. The forearm workflow uses **1,024 cage
quads → 2,176 shell quads → 8,704 subdivision quads**. Its report records independent
shape/topology checks, CPU/Metal comparisons, finite transition-quality measurements
and native recovery. Whole-component refinement and the **64 MiB full-history
checkpoint limit** remain explicit constraints. Optimization remains paused.

The readability cleanup (`artifacts/readability-cleanup/verification.md`, archived)
splits quad-route planning into private phases, clarifies control adapters and
verification checks, and replaces crate README chronology with contract/source maps.
The full schema, focused route contract and **22 rejection cases** match the prior
binary. All **ten mesh snapshots and ten GLB exports** match the retained forearm
workflow byte-for-byte. The full gate passes **1,565 Rust tests, zero failures and
one existing ignored diagnostic**, strict Clippy, formatting, **31 Python tests**
and reference/Metal smoke. Modeling behavior is unchanged; optimization remains paused.

The all-quad bevel route milestone (`artifacts/quad-bevel-routes/verification.md`, archived)
adds bounded multi-corner paths and closed loops, all-quad corner patches with
support/connection controls, and progressive endings on the same turning route.
Rust, named selections, Scalar programs, JSONL and native recovery are covered.
The forearm armor has **380 cage quads → 824 shell quads → 3,296 subdivision
quads**. Five CPU/Metal mesh pairs match exactly; five GLB pairs are byte-identical
and ten exports validate without errors or warnings. Independent boundary, rim
cycle, ending-valence and shell-offset checks pass, alongside regeneration,
rollback and native continuation. The full gate passes **1,565 Rust tests, zero
failures and one existing ignored diagnostic**, strict Clippy, formatting,
**31 Python checks** and reference/Metal smoke. Channel-transition pinching remains;
dense corner patches can fail downstream shell checks. Optimization remains paused.

The connected curved bevel milestone (`artifacts/connected-curved-bevels/verification.md`, archived)
adds longer two-arm miter/patch joins, progressive all-quad endings and conforming
interior station insertion through Rust, named selections, Scalar programs and
JSONL. Review added semantic pole anchors so inserted non-dyadic stations compose
without relaxing distance tolerances. The connected shoulder guard has **176 mixed
cage faces → 772 shell triangles → 2,316 subdivision quads**. All six CPU/Metal mesh
pairs match exactly; four GLB pairs are byte-identical and eight exports validate
without errors or warnings. Independent station, pole, shell-offset and closed-loop
checks pass, alongside regeneration, rollback and native continuation. The full
gate passes **1,545 Rust tests, zero failures and one existing ignored diagnostic**,
strict Clippy, formatting, **31 Python checks** and reference/Metal smoke. Corner
pinching and surface rippling remain visible; connected joins and progressive
endings use separate collars in the fixture. Optimization remains paused.

The controlled curved bevel milestone (`artifacts/controlled-curved-bevels/verification.md`, archived)
adds physical width stations, authored taper lengths, boundary caps, quad end
transitions and bounded two-edge miter/patch corners through Rust, selections,
Scalar programs and JSONL. The closed shoulder workflow has **15 cage quads →
38 shell quads → 152 subdivision quads**, with exact CPU/Metal agreement across
seven mesh pairs, seven byte-identical GLB pairs and 14 clean exports. Independent
checks cover inset positions, variable setbacks and thickness; regeneration,
rollback and native continuation pass. The full gate passes **1,521 Rust tests,
zero failures and one existing ignored diagnostic**, strict Clippy, formatting,
**31 Python checks** and reference/Metal smoke. Optimization remains paused.

The curved modeling milestone (`artifacts/curved-modeling/verification.md`, archived)
adds local surface-region insets and curved quad-chain bevels through Rust,
named selections, Scalar programs and JSONL. The editable shoulder surface has
**32 cage faces → 124 subdivision quads**, with exact CPU/Metal mesh agreement,
three byte-identical GLB pairs and six clean exports. Review added an original-f64
fold audit and fixed subdivision's preferred-diagonal assumption at tapered tips.
The example remains an open surface; an added thin-shell attempt rejects at the
existing precision bound, with rollback verified. The full gate passes **1,498
Rust tests, zero failures and one existing ignored diagnostic**, strict Clippy,
formatting, **31 Python checks** and reference/Metal smoke. Optimization remains paused.

The flexible quad connections milestone (`artifacts/flexible-quad-connections/verification.md`, archived)
adds adaptive same-parity bridges and generated three-to-five-spoke fills through
Rust, named selections, Scalar programs and JSONL. The editable 8↔12 connection
closes into **78 quads**, with exact CPU/Metal mesh agreement and byte-identical
GLBs; both exports validate with zero errors or warnings. Review fixed empty-free
reference handling and clarified generated-count, precision and attribute bounds.
The full gate passes **1,470 Rust tests, zero failures and one existing ignored
diagnostic**, strict Clippy, formatting, **31 Python checks** and reference/Metal
smoke. Optimization remains paused.

The agent workflow milestone (`artifacts/agent-workflow/verification.md`, archived) adds
shared count-checked semantic targets, structured diagnostics and actual-planner
preflight, final-candidate transaction goals, region differences, candidate overlays,
focused discovery and a standard-library Python client. Six fixture scenarios pass
on CPU reference and Metal: five meshes match exactly; the bent tube stays within
the existing sweep parity bound. A single non-blinded Sol 6.1 modeling trial also
passes independent geometry checks; it is not an agent-success benchmark. The full
gate passes **1,446 Rust tests, zero failures and one existing ignored diagnostic**,
strict Clippy, formatting, **31 Python checks** and reference/Metal smoke. Review
fixed preview-token recovery and recursive Boolean schema discovery. Optimization
remains paused.

The constrained subdivision milestone (`artifacts/constrained-subdivision-modeling/verification.md`, archived)
adds joint position/frame/multi-view fitting, constrained finite-surface fairing,
curve-guided quad-cage brushes and paired contour spacing through Rust, named
selections, Scalar programs and JSONL. The connected head retains **980 cage quads**
and **3,920 subdivided quads**. All **19 CPU/Metal mesh pairs** match exactly, 12 GLB
pairs are byte-identical and all 24 exports validate without errors or warnings.
Selected-patch bending drops **56.65%** while authored target tolerances hold. Native
replay, partial blink, smile, fixed vertices and fields pass; coarse visual pinching
remains. The full gate passes **1,426 Rust tests, zero failures and 1 existing
ignored diagnostic**, strict Clippy, formatting, 24 Python checks and reference/Metal
smoke. All 28 example responses pass. Optimization remains paused.

The subdivision form control milestone (`artifacts/subdivision-form-controls/verification.md`, archived)
adds axis/plane/source-normal handles, geometric triangle-frame fitting and explicit
orthographic contour correspondences through Rust, named selections, typed programs
and JSONL. The connected head retains **980 cage quads**, then **3,920 subdivided
quads**. All **18 CPU/Metal mesh pairs** match exactly, 12 GLB pairs are byte-identical,
and all 24 exports validate without errors or warnings. Native replay, partial blink,
smile, fixed vertices and fields pass; coarse visual pinching remains. The full gate
passes **1,408 Rust tests, zero failures and one existing ignored diagnostic**,
strict Clippy, formatting, 24 Python checks and reference/Metal smoke. All 27 example
responses pass. Optimization remains paused.

The subdivision surface control milestone (`artifacts/subdivision-surface-control/verification.md`, archived)
adds sampled surface handles, authored contour fitting and selected reference patch
fitting through the Rust, named-selection, typed-program and JSONL APIs. The head
retains its **980-quad cage**, with **3,920 quads** after one subdivision pass.
All **17 CPU/Metal mesh pairs** match exactly, 12 GLB pairs are byte-identical and
all 24 exports validate without errors or warnings. Cheek, eyelid and lip fits
preserve fixed vertices and fields; native reopening, partial blink and smile pass.
The coarse fixture retains visible pinching. CPU planning and numerical audits
remain explicit; Metal constructs the candidates. The full gate passes **1,388
Rust tests, zero failures and one existing ignored diagnostic**, strict Clippy,
formatting, 24 Python tests and reference/Metal smoke. Optimization remains paused.

The local quad shape control milestone (`artifacts/quad-shape-control/verification.md`, archived)
adds longer generated support rows, physical spacing profiles with pins/tapers,
atomic multi-hop pole corridors and finite-subdivision patch fairing. Its connected
head reaches **980 → 3,920 quads**; all **30 CPU/Metal mesh pairs** match exactly,
12 GLB pairs are byte-identical and all 24 exports validate without errors/warnings.
The bounded cheek bending metric drops approximately 30% using the same pose masks;
coarse visual pinching remains. Native continuation, partial blink, smile, outside
fields and independent geometric expectations pass. The full workspace passes
**1,370 Rust tests, zero failures and one existing ignored diagnostic**, formatting,
strict Clippy, 24 Python checks and reference/Metal smoke. Optimization remains paused.

The local quad detail milestone (`artifacts/local-quad-detail/verification.md`, archived)
adds short solved/authored row insertion, generated five-by-four strip termination
and one-step 3/5 pole-pair relocation. Its connected face workflow verifies native
reopening, partial blink, smile and subdivision: **976 → 3,904 quads**. All **22
CPU/Metal mesh pairs** match exactly; six GLB pairs are byte-identical and all twelve
exports have zero validator errors/warnings. Both inserted eyelid vertices and both
relocated mouth-corner poles move under the corresponding authored poses. The full
workspace passes **1,341 Rust tests, zero failures and one existing ignored manual
diagnostic**, formatting, strict Clippy, 24 Python checks and actual Metal/reference
smoke. All 27 JSONL example responses pass. The coarse cage still shows pinching;
these remain bounded modeling primitives. Optimization stays paused.

The local quad contour milestone (`artifacts/local-quad-contours/verification.md`, archived)
adds pinned open-chain fitting with optional neighborhood deformation, solved
pole-quartet placement and partial support-row removal with authored quad ends.
The connected face cage reaches **974 → 3,896 quads**, passes exact native cage
reload, jaw opening, independent topology/field/placement/subdivision checks, and
visual review. All **17 CPU/Metal mesh pairs** match exactly; **three GLB pairs**
are byte-identical and all six exports have zero validator errors/warnings.
The complete workspace run passes **1,318 Rust tests, zero failures and one
existing ignored manual diagnostic**, formatting, strict Clippy, 24 runner tests
and actual Metal/reference smoke. All three JSONL examples pass. The new solves
and exact certificates retain CPU planning/validation; optimization remains paused.

The surface-following modeling milestone (`artifacts/surface-following-modeling/verification.md`, archived)
adds source-normal region extrusion, width/depth curved insets and boundary-driven
ARAP patch fitting. The head reaches **504 → 2,016 → 8,064 quads**, and curved armor
**128 → 512 → 2,048**, with independent placement, field and subdivision checks.
All 25 CPU/Metal mesh pairs match exactly; seven GLB pairs are byte-identical and
all 14 exports validate with zero errors/warnings. Editable cages reload exactly
as meshes; the final subdivided head exceeds the existing 64 MiB native bound and
is retained as snapshots/HTML/GLB. The complete workspace run passes **1,298 tests,
zero failures and one existing ignored manual diagnostic**, formatting, strict
Clippy, 24 Python checks and actual Metal/reference smoke. All 33 schemas,
145 operation contracts and 356 request shapes validate. Optimization remains paused.

The curved character modeling milestone (`artifacts/curved-character-modeling/verification.md`, archived)
adds curved quad-region extrusion, authored multi-face quad insets and closed-loop
polyline fitting with landmarks and pins. The closed head combines attached nose
and ears, capped eye/mouth recesses, fitted contours and a masked jaw transform.
Its 168-quad cage reaches 672 and 2,688 smooth quads with zero creases. Independent
Catmull–Clark stencil error is below `5.41e-8`. All 14 CPU/Metal snapshots and four
GLB pairs match exactly; all eight exports validate with zero errors and warnings.
The full workspace run passes **1,271 tests, zero failures and one existing ignored
manual diagnostic**, formatting, strict Clippy, 24 Python checks and reference/
actual-Metal smoke. All 33 schemas, 142 operation contracts and 340 request shapes
validate. These remain bounded authored primitives; optimization stays paused.

The subdivision-ready topology milestone (`artifacts/subdivision-topology-tools/verification.md`, archived)
adds mixed-face quad patch replacement, curved chart inset bands and bounded closed
quad-strip removal. The authored head passes eye-first validation, eye/mouth cavity
construction, support-row removal, jaw/cheek deformation and two smooth subdivision
levels: 86 → 344 → 1,376 quads, with zero creases. Independent retained-vertex
Catmull–Clark error is below `5.9e-8`; deformation volume error is `1.15e-8`.
All 11 CPU/Metal mesh snapshots and eight GLB pairs match exactly. All 16 GLBs
validate with zero errors and warnings. This authors a new subdivision-ready cage;
the historical cut-head rejection below remains valid. Optimization is paused.
The full workspace run passes **1,248 tests, zero failures and one existing ignored
manual diagnostic**, formatting, strict Clippy, 24 Python checks and reference/
actual-Metal smoke. All 33 schemas, 139 contracts and 326 example requests validate.

The facial modeling milestone (`artifacts/facial-modeling-tools/verification.md`, archived)
adds developable surface bands, authored irregular quad fills, variable-density
remeshing and volume-constrained ARAP. The connected head has eyelid/lip bands,
recessed sockets, a capped mouth cavity and jaw/cheek deformation. Ten CPU/Metal
mesh pairs and eight GLB pairs match exactly; all 16 exports validate without
errors or warnings. Represented head volume error is `1.26e-8`. Density remeshing
reports nonconvergence at its edit cap. Smooth subdivision of the detailed cut
head remains unsupported; its preview is explicitly faceted refinement, while a
separate rounded fixture passes smooth subdivision. Optimization remains paused.
The full workspace run passes **1,224 tests, zero failures and one existing ignored
manual diagnostic**, formatting, strict Clippy, 24 Python checks and reference/
actual-Metal smoke. All 33 schemas, 136 contracts and 321 example requests validate.

The anatomy modeling milestone (`artifacts/anatomy-modeling-tools/verification.md`, archived)
adds authored intrinsic surface cuts, curve-guided pinch/flatten/clay, bounded
hard-handle ARAP and attached quad pole templates. The hand, open fingerless glove
and surface-detailing workflows pass on CPU reference and Apple M5 Pro/Metal.
Six GLB pairs are byte-identical; all 12 exports validate without errors or warnings.
Review added topological span continuity and exact f64 JSON round trips for native
checkpoint controls. Optimization remains paused; the glove is an authored back
sheet matched to the rest hand, not a closed collision-fitted garment.
The full workspace run passes **1,193 tests, zero failures and one existing ignored
manual diagnostic**, plus formatting, strict Clippy, 24 Python checks and
reference/actual-Metal protocol smoke. All 31 schemas, 132 operation contracts
and 316 example requests validate.

The organic character tools milestone (`artifacts/organic-character-tools/verification.md`, archived)
adds connected projected quad strips/bridges/fills, protected triangle remeshing,
explicit detail transport/reprojection and locked weight/corrective authoring.
The combined audit checks 16 exact CPU/Metal mesh pairs, four predictions, one
full ancestry map and seven byte-identical static GLB pairs. All 14 static exports
and the skinned export validate without errors or warnings. The shoulder corrective
reconstructs 15 authored targets exactly; independent pose/export error is below
1.031e-7. Twenty-nine schemas, 128 contracts and 311 example requests validate.
Remeshing explicitly reports nonconvergence at the edit cap; fitting remains
selected-surface and precision-bounded. Optimization remains paused.
The full workspace run passes **1,154 tests, zero failures and 1 existing ignored
manual diagnostic**, plus formatting, strict workspace Clippy, 24 Python checks
and explicit-reference/actual-Metal protocol smoke with exact mesh agreement.

The character foundations milestone (`artifacts/character-foundations/verification.md`, archived)
adds organic shaping, replayable symmetry and brushes, quad flow and retopology,
derived subdivision/multiresolution detail, editable skin weights, morphs, pose
diagnostics and skinned GLB export through Rust and JSONL. The combined audit checks
nine exact CPU/Metal mesh pairs, three exact derived previews and five byte-identical
static GLB pairs; all ten static exports plus the skinned export have zero glTF errors
or warnings. Independent skin/decoded-export pose errors are about `1.18e-7`.
Twenty-six schemas, 124 operation contracts and 306 example requests validate;
both new runnable examples pass all 13 requests. The original retopology one-ULP
comparison failure is retained separately from the corrected placement proof.
The full workspace run passes **1,117 tests, zero failures and one existing ignored
manual diagnostic**, plus formatting, strict Clippy, 24 Python checks and
reference/actual-Metal smoke. These are bounded authored character tools, with separate guarded skin/detail JSON
state, linear blend skinning and STEP clips. Optimization remains paused.

The wrist topology milestone (`artifacts/wrist-primitives/verification.md`, archived) adds
zero-tip bevels, explicit 2:1 all-quad bridges, pinned quad collar resampling and
physical support offsets on compatible faceted collars. The editable wrist body
and separate rail contain 553 logical faces and 562 render triangles. All 22 full
CPU/Metal snapshots and both GLBs match exactly; export validation reports zero
errors or warnings. Independent geometry, source fields, regeneration, recovery
and native continuation checks pass. Twenty schemas, 119 contracts and 293 example
requests validate. The full workspace run passes **1,068 tests, zero failures and
one existing ignored manual diagnostic**, plus formatting, strict Clippy, 24 Python
checks and reference/actual-Metal smoke.
Support cuts preserve source triangles through mixed partitions; the final variable
shell publishes triangle skins. Optimization remains paused, with no new Blender
parity or scaling claim.

The shoulder primitives milestone (`artifacts/shoulder-primitives/verification.md`, archived)
adds variable-width profile bevels, surface-matched bridges/fills, quad-preserving
shells and authored three-port surfaces through Rust, selections, programs and
JSONL. The editable shoulder body and separate raised cover retain 252 quads
(504 render triangles), forming two closed oriented components. All 26 complete
CPU/Metal snapshots and both GLBs match exactly; GLB validation reports zero
errors or warnings. Independent geometry, source fields, regeneration, recovery
and native continuation checks pass. Twenty schemas, 115 contracts and 267
example requests are validated. Sampled continuity, positive bevel widths,
complete quad sheets and explicitly authored branch correspondence remain limits.
Optimization is paused; there is no new Blender parity or scaling claim.
The full workspace run passed **1,042 tests, zero failures and one existing ignored
manual diagnostic**, plus formatting, strict Clippy, 24 Python checks and reference/Metal smoke.

These results describe the recorded revisions, not a fresh run of the current checkout.
Retained artifacts are evidence and, in some cases, test fixtures. Use disposable
outputs and integration tests for routine reruns; see [contributing](../CONTRIBUTING.md).

The code cleanup and agent-facing workflow pass (`artifacts/agent-cleanup/verification.md`, archived)
separates CLI protocol/discovery and native persistence, adds focused operation
schemas, and provides repeatable reference/GPU check commands. Differential checks
preserve existing capabilities, schemas and historical checkpoint bytes.

The spatial surface primitives milestone (`artifacts/elbow-primitives/verification.md`, archived)
passed **1,018 workspace tests, zero failures and one existing ignored manual diagnostic**,
plus formatting, strict Clippy, 24 Python checks and reference/actual-Metal smoke. It adds attached multi-section lofts, nonplanar Coons patches, variable shells with
logical holes, and angled custom-profile bevels through all public API layers.
Its elbow housing has 304 triangles, one closed connected shell and editable
thickness reinforcement. All 18 full CPU/Metal snapshots and both GLBs match
exactly; GLB validation reports zero errors or warnings. Independent geometry,
attribute, regeneration, recovery and native continuation checks pass. Twenty
schemas, 110 operation contracts and 237 example requests are validated. Shell
skins explicitly triangulate; sampled geometry and convex/trivalent bevel bounds
remain. Optimization stays paused; the native Blender comparison counts do not change.

The boundary shape primitives milestone (`artifacts/forearm-primitives/verification.md`, archived)
passed **981 workspace tests, zero failures and one existing ignored manual diagnostic**,
plus formatting, strict Clippy, 24 Python checks and reference/actual-Metal smoke. It adds attached curve extrusion, open-chain physical offsets, authored custom-profile
bevels and guided quad fills through Rust, selections, programs and JSONL. Its
editable forearm fixture has 173 triangles and one connected surface with open cuff
and conduit outlet. Independent checks cover profile positions/charts, dome shape
and tangent controls, physical offsets, sampled transport/scale/twist, source reuse,
attributes and recovery. All 18 complete CPU/Metal mesh snapshots and both GLBs
match exactly; GLB validation reports zero errors or warnings. Twenty schemas and
106 operation contracts are checked. This is a surface housing without wall
thickness, and these four operations are outside the native Blender fixtures.
Optimization remains paused.

The loop connection primitives milestone (`artifacts/loop-connections/verification.md`, archived)
passed **954 workspace tests, zero failures and one existing ignored manual diagnostic**,
plus formatting, strict Clippy, 24 Python checks and reference/actual-Metal smoke.
Internal support offsets, pinned boundary resampling, curved quad bridges and
developable surface wireframes are exposed through Rust, selections, programs and
JSONL. The editable intake has 332 triangles: one connected open panel/duct and a
separate closed eight-aperture grille. Independent checks cover every vertex and
all 172 UV charts, physical offsets, cubic samples, volume, incidence and recovery.
Six complete CPU/Metal mesh snapshots and both GLBs match exactly; GLB validation
has zero errors or warnings. Twenty schemas and 102 operation contracts are checked.
These four operations are outside the retained native Blender fixtures.
Optimization remains paused.

The edge and frame primitives milestone (`artifacts/edge-frame-primitives/verification.md`, archived)
passed **924 workspace tests, zero failures and one existing ignored manual diagnostic**,
plus formatting, strict Clippy, 24 Python checks and reference/actual-Metal smoke.
It adds physical boundary offsets, connected planar wireframe struts, sampled rounded
trihedral corners and radial ellipsoid shaping through Rust, selections, programs
and JSONL. Its editable vent has 1192 triangles, four closed components and 24
connected-grille apertures. Independent geometry/attribute audits, exact CPU/Metal
snapshots, native continuation and error-free GLB validation pass. Twenty schemas
and 98 operation contracts are checked. The four new operations are not included
in the retained native Blender fixtures. Optimization remains paused.

The mesh shaping and grip milestone (`artifacts/mesh-shaping/verification.md`, archived)
passed **873 workspace tests, zero failures and one existing ignored manual diagnostic**,
plus formatting, strict Clippy, 24 Python checks and reference/actual-Metal smoke. It adds signed normal offsets, circle/ellipse loop shaping, pinned source-arc spacing
and attached spin/screw extrusion through Rust, selections, programs and JSONL.
The editable grip, curved guard and hollow socket have 136 vertices and 268 triangles.
Independent sample, normal, volume, manifold and aperture checks pass, along with
exact CPU/Metal meshes, native continuation and GLB validation without errors or
warnings. Twenty schemas and 94 operation contracts are checked. Twenty-three native
Blender cases pass their declared classifications; circularization and loop spacing
are excluded from native comparisons. Optimization remains paused.

The topology editing and armor-panel milestone (`artifacts/topology-editing/verification.md`, archived)
passed **831 workspace tests, zero failures and one existing ignored manual diagnostic**,
plus formatting, strict Clippy, 21 Python checks and reference/actual-Metal smoke.
Explicit triangulation, compatible triangle-pair quads, vertex slide and edge/vertex
rip are available through Rust, selections, programs and JSONL. The editable two-piece
armor panel has 36 logical faces and 72 triangles; independent area, winding, channel,
attribute, recovery and native-continuation checks pass, with exact CPU/Metal meshes.
The GLB has no validation errors or warnings. Twenty schemas and 90 operation contracts
are checked. Eighteen native Blender cases pass their declared classifications: eleven
direct matches, two UV/seam policy differences, one quad representation difference and
four support differences. This remains bounded comparison evidence. Optimization is paused.

The local modeling and Blender comparison milestone (`artifacts/local-mesh-modeling/verification.md`, archived)
passed **791 workspace tests, zero failures and one existing ignored manual diagnostic**,
plus formatting, strict Clippy, 15 Python checks and reference/actual-GPU smoke. It adds
selective face subdivision, individual-face inset/extrusion, broader dissolve
and surface-space knife paths through all three operation layers and JSONL. Its
combined 31-face solid matches analytic volumes and exact reference/Metal meshes
through regeneration and native continuation. Twenty schemas and 85 operation
contracts are checked. Eleven native Blender 5.1.1 comparisons distinguish six
geometry/field matches, two generated UV/seam policy differences and three intentional
support differences. This is bounded BMesh evidence, not overall Blender parity or
an MCP/agent-success comparison. Optimization remains paused.

The mesh editing primitive milestone (`artifacts/mesh-edit-primitives/verification.md`, archived)
passed **745 workspace tests, zero failures and one existing ignored manual diagnostic**,
plus formatting, strict Clippy and reference/actual-GPU smoke. Edge subdivision,
target/position welds, planar vertex truncation, boundary extrusion and segmented
region scale/twist/translation are available through Rust, selections, programs and
JSONL discovery. A semantic program chains all five into a 32-face open mesh;
default/resized GPU and reference results match exactly. Independent volume,
incidence, attributes, regeneration and native-continuation checks pass. The GLB
has no validation errors or warnings. Vertex-bevel segmentation refines a planar
cap, and welds preserve every face and hole. Optimization remains paused.

The closed features and live component milestone (`artifacts/closed-features/verification.md`, archived)
passed **704 workspace tests, zero failures and one existing ignored manual diagnostic**,
plus formatting, strict Clippy and reference/actual-GPU smoke. Closed-loop grooves/ribs,
attached edge flanges and atomic feature patterns compose into a wall-mounted power
unit with 112 logical faces and 432 triangles. A live component selection defined
before the details includes all later faces in edits and assembly export. Default
and resized GPU/reference meshes match exactly; independent volume, topology,
attribute, GLB and aperture-ray audits pass. Khronos validation reports no errors or
warnings, and actual Godot 4.7 import passes. Seed retirement/disconnection and
precision failures reject atomically. Optimization remains paused.

The feature finishing and reinforcement milestone (`artifacts/feature-finishing/verification.md`, archived)
passed **664 workspace tests, zero failures and one existing ignored manual diagnostic**,
plus formatting, strict Clippy and reference/actual-GPU smoke. Pocket/lip finishing,
integrated raised profiles and planar path grooves/ribs compose on an attributed
housing with three parts and 476 triangles. Default/resized GPU/reference meshes
match exactly; independent volume, fit, field and GLB audits pass, as do schema
examples, native continuation, Khronos validation and actual Godot 4.7 import.
A shared hole-bridge correction handles multiple holes meeting at duplicated bridge
endpoints, covered by permutation/winding/area/overlap regressions. Operations remain
bounded to documented planar topology, miter corners and explicit generated charts.
Optimization stays paused.

The integrated pockets and panel-seat milestone (`artifacts/integrated-pockets-panels/verification.md`, archived)
passed **632 workspace tests, zero failures and one existing ignored manual diagnostic**,
plus strict Clippy, formatting, reference/GPU smoke and schema checks. A finished
hollow enclosure exercises attributed planar inset/extrusion, a blind slot pocket,
a cut-in support lip and through aperture, and a fitted cover/gasket: three parts,
three instances and 228 triangles. Default and resized full GPU/reference meshes
match exactly. Independent fit, contact, volume, affine-field and GLB audits pass;
Khronos validation reports zero errors/warnings and Godot 4.7 import passes.
Generated attribute samples have explicit f64 residual rejection; chained transfers
can accumulate error. Optimization remains paused.

The rounded connected bevel milestone (`artifacts/rounded-connected-bevels/verification.md`, archived)
passed **601 workspace tests, zero failures and one existing ignored manual diagnostic**,
plus strict Clippy and formatting. Its equipment housing has an angled shoulder,
side grip recess, recessed cavity and removable vented service plate on four
standoffs: three reusable parts, six instances and 1,520 triangles. Actual Metal
GPU/reference geometry and channels match exactly through dimensional/bevel-width
replay; full document failure atomicity, undo/redo and native continuation pass.
Independent circular-profile, envelope, attribute, cavity/contact and GLB audits,
Khronos validation and actual Godot 4.7 import pass. General radial corners remain
bounded sampled transitions, without a universal rolling-ball/tangency guarantee.

The connected-edge finishing milestone (`artifacts/connected-edge-finishing/verification.md`, archived)
passed **574 workspace tests, zero failures and one existing ignored manual
diagnostic**, plus strict Clippy and formatting. Its armored hatch exercises mixed
convex/reentrant chamfer junctions and double-ended segmented bore rims across
four reusable parts and seven instances (614 triangles). Actual GPU/reference
geometry and UVs match exactly before and after resize; full native continuation,
independent geometry/export audits, glTF validation and Godot 4.7 import pass.
The API now exposes 19 schemas, 64 operation contracts and 36 game contracts.

The preceding shaped-opening milestone passed **544 tests, zero failures and one existing
ignored manual diagnostic**, with strict Clippy and formatting passing.

The equipment-enclosure workflow (`artifacts/shaped-openings-panel-seats/verification.md`, archived)
validates concave offsets, shaped slot rims and a matching seat/cover/gasket across
seven reusable parts and ten instances (672 triangles). GPU/reference positions
and both UV channels match exactly before and after parameter changes. Independent
fit/volume audits, glTF validation and actual Godot 4.7 import pass. The API exposes
19 schemas, 62 operation contracts and 36 game contracts.

The openings/fitted-panels milestone passed **504 workspace tests, 0 failed,
1 existing ignored manual diagnostic**, plus strict Clippy and formatting. All
19 schemas, 58 operation contracts and 36 game contracts were discoverable through
the API at that revision. The seven-part, 940-triangle cosmetic receiver validates complete opening
rims, two fitted curved panels, attributed rail bevels and projected fasteners.
Independent closest-feature distances certify the panel gaps, and analytic volume
and profile checks verify the opening. GPU/reference maximum position difference
is 1.79e-7 under the unchanged 2e-6 policy; both UV channels match exactly. Khronos
reports zero errors/warnings and actual Godot import passes. See
opening/panel verification (`artifacts/openings-fitted-panels/verification.md`, archived) for
reproducible checks, final-build replay and bounded contracts. Optimization remains paused.

The finished-asset editing milestone passed **476 workspace tests, 0 failed,
1 existing ignored manual diagnostic**, plus strict Clippy and formatting. All
18 schemas, 56 operation contracts and 36 game contracts were discoverable through
the API at that revision. The robot forearm validates local convex/concave bevels, curved quad
support editing and six surface-mounted details through parameter replay, native
reopening and GPU/reference comparison (maximum position difference 2.98e-7
under the unchanged 2e-6 policy). Its four assembled instances total 896 triangles;
Khronos reports zero errors/warnings and actual Godot import passes. See
finished-asset verification (`artifacts/finished-asset-editing/verification.md`, archived) for
reproducible evidence and bounded contracts. Optimization remains paused.

The shell-finishing milestone passed **460 workspace tests, 0 failed, 1 existing
ignored manual diagnostic**, plus strict Clippy and formatting. Eighteen schemas,
52 operation contracts and 36 game contracts were discoverable at that revision. The shoulder workflow
verifies attributed shell rims, a hollow conduit and seven seated curve-following
fasteners through parameter replay, native reopening, GPU/reference comparison,
Khronos validation and actual Godot import. Maximum position difference is
4.77e-7 under the unchanged 2e-6 policy; UV channels match exactly. See
shell-finishing verification (`artifacts/shell-finishing/verification.md`, archived) for the
four-part, 1,576-triangle asset, reproducible checks and bounded claims.

The curved hard-surface milestone records **410 workspace tests passed, 0 failed,
1 existing ignored manual diagnostic**, followed by focused UV, tangent and JSONL
regression checks after review fixes. Strict workspace Clippy and formatting pass.
Sixteen schemas, 46 operation examples and 36 game contracts were discoverable at that revision.
The helmet workflow exercises editable crease/lattice controls, conforming,
bevels, two UV channels, regeneration, persistence, articulated export and Godot
import. See curved hard-surface verification (`artifacts/curved-hard-surface/verification.md`, archived)
for measured GPU/reference tolerances, independent export checks and bounded claims.

The previous articulated game-asset milestone passed **386 tests, 0 failed, 1 existing
ignored manual diagnostic**, plus strict workspace Clippy and formatting. Sixteen
schemas and 33 game contracts were discoverable at that revision. Independent Godot import checks, with animation key reduction disabled, verify
rigid animation, fixed hinge pivots and attached collision; one axis-parallel physics
ray mismatch is retained as a known negative case. See
articulated verification (`artifacts/articulated-game-assets/verification.md`, archived) for
the crate workflow, exact bounds and engine-import evidence.

The previous modular game-asset milestone recorded **362 tests**, with one existing ignored
manual diagnostic, plus strict workspace Clippy and formatting. The doorway
matches GPU/CPU meshes and GLB bytes, preserves attributes through parameter
regeneration and save/reopen, and keeps its collision aperture open. Khronos
validation reports zero errors/warnings. Thirteen schemas and 27 game contracts
were discoverable at that revision. See modular verification (`artifacts/modular-game-assets/verification.md`, archived)
for evidence, bounded contracts and final follow-up checks.

The previous game asset checkpoint recorded **334 passed, 0 failed, 1 ignored**
(the pre-existing manual Metal diagnostic). Game-specific model, document, CLI and
GPU tests were rerun after review. Strict Clippy and formatting pass. The game kit
matches the explicit CPU mesh exactly, including attributes, and survives parameter
changes, rejection, undo/redo and native reopening. Rock LODs reach 80→60→40 triangles.
Both GLBs pass Khronos validation with zero errors and zero warnings. Eight generated
schemas and all 43 operation examples pass independent schema validation; 22 game
contracts were discoverable through the API at that revision.
Game verification (`artifacts/game-assets/verification.md`, archived) ·
Workspace tests (`artifacts/game-assets/validation/workspace.log`, archived) ·
Final game tests (`artifacts/game-assets/validation/targeted-final.log`, archived).
The previous 316-test checkpoint (`artifacts/angled-modeling/verification.md`, archived)
retains the angled duct, concave CSG, face-local feature and partial fillet evidence.
The previous 302-test checkpoint (`artifacts/mechanical-modeling/verification.md`, archived)
retains the enclosure/lid and mechanical feature evidence.
The previous 286-test checkpoint (`artifacts/modeling-primitives/verification.md`, archived)
retains hollow-body, gasket, chamfer and deformation workflow evidence.
The previous 270-test checkpoint (`artifacts/composable-bracket/verification.md`, archived)
retains the composable-solid bracket workflow evidence.
The earlier 259-test checkpoint (`artifacts/solid-modeling-verification/report.json`, archived)
retains the preceding loft, Boolean, repetition and subdivision workflow evidence.

Examples include a hollow tapered duct (`artifacts/loft-duct/report.json`, archived),
mirror/arrays and subdivision (`artifacts/repetition-subdivision/report.json`, archived),
Boolean solids (`artifacts/solid-booleans/report.json`, archived),
mounting plate (`artifacts/mounting-plate/verification.md`, archived), and
bent hollow tube (`artifacts/bent-hollow-tube/verification.md`, archived).
Recorded drivers refuse to overwrite evidence; use the integration tests for routine
reruns. See [contributing](../CONTRIBUTING.md) for evidence and validation conventions.
