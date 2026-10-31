# Precise connection acceptance

Optimization is paused. This pass adds precise boundary opening, planar capping
with holes, corner-preserving boundary refinement, matched quad bridges and
explicit seam stitching. All operations have typed APIs, discovery, named
outputs, persistent precise feature edits and native recovery. See the
[connection contract](../../docs/precise-connections.md) for supported topology,
attributes, correspondence, precision and resource bounds.

The [paired workflow](summary.json) passes four cases on CPU reference and actual
**Apple M5 Pro / Metal**, each through baseline, changed and returned states:
24 stages, with exact agreement across the 12 executor pairs on meshes, IDs,
fields, roles, immutable sources, GLBs and normalized requests.

The original constructor intake now contains **one watertight hollow duct**
joining the collar, elbow and transition, plus the separate rail shell and
mounting plate. The original collar cycle remains **16 → 24 → 16**, the elbow
retains eight original section corners, and both original 0.125 interface gaps
are filled with paired outer/inner bridges. Source dimensions, path controls and
placements are unchanged. Original corner coordinate bits survive; conforming
edge refinement covers the original represented triangles with inherited fields.
Supports compare canonically identical to the original accepted assembly.

| Measure | Recorded result | Gate |
| --- | --- | --- |
| Maximum canonical position error | 5.329070518200751e-15 | 2e-6 |
| Maximum canonical volume error, checking assembly, duct and connectors independently | 3.907985046680551e-14 | 2e-6 |
| Maximum decoded GLB position error | 1.5534106845294104e-7 | 2e-6 |
| Maximum refined source-triangle area error | 2.220446049250313e-16 | See independent source coverage checks |
| Maximum interpolated corner-field error | 1.9868215073159945e-8 | See field checks |
| Largest native checkpoint | 50,609,618 bytes | 67,108,864 bytes |
| Baseline vertices / edges / faces | 232 / 510 / 278 | Three closed components, total Euler characteristic 0 |
| Changed vertices / edges / faces | 280 / 614 / 334 | Same component topology |

[Metrics](acceptance-metrics.json) and [frozen controls](frozen-controls.json)
record the complete scope. The duct alone has one closed material component and
Euler characteristic zero, preserving its through bore. Exported f32 volume is
diagnostic, separate from canonical volume acceptance.

Private preview/discard, prepare/commit, replay, 32 negative checks, native
reopening, changed-state continuation, undo/redo and exact canonical baseline
geometry/field/role restoration pass. Generated IDs, revisions and history
advance. The intake's coupled invalid apply compares full native history and
ledger as well as published content, allowing allocator reservations. Baseline
and returned native saves reopen byte-identically; changed full state compares
exactly after reopening.

The 64 MiB checkpoint bound is unchanged. Only connection-capability documents
whose pretty JSON exceeds it may use compact JSON, preserving the complete
state, schema, checksum, requests and history. The GPU returned checkpoint is
14,482,892 bytes compact versus 74,235,234 bytes pretty, retaining all three
history transactions. No history pruning, fixture changes or precision relaxation
establish a pass.

## Review and checks

Review fixed two correctness issues. Connection-cap final-ear lookahead avoids a
collapsed last triangle on the unchanged refined trigonometric annulus; previous
constructor triangulation retains its policy. A retained stitch-motion
certificate binds both original endpoint bit patterns and checks actual decoded
positions with exact squared-distance arithmetic. A within-budget recipe error
cannot exceed the explicit movement bound. Focused tests cover forged bindings,
saturated limits, native recovery and the annular-cap regression.

[Coverage](coverage-summary.json) records 11 model, six document and one CLI
focused tests; 395 Python tests; strict release workspace/all-target Clippy;
formatting; ordinary CPU/actual-Metal integration smoke; and the 11-request
reference documentation example. The full frozen-source workspace run passes 2,386 tests across 454 result
groups, with six existing manual diagnostics ignored and successful doc-test
groups for all six crates. It includes both final connection reference and
actual-device integration tests.
The pinned toolchain and lockfile use the shared release cache with
`CARGO_PROFILE_RELEASE_LTO=off`; repository build profiles are unchanged.
[Local documentation links](doc-links.json) are checked separately; fragment
anchors and external URLs are outside that check.

Root reviewed the actual GPU baseline and changed exports from front/back,
transition and lower-inlet views, plus the baseline collar closeup. The
[static review](visual-review.json) binds the reviewed images to final GLBs.
Browser interaction and material/UV appearance acceptance are unexecuted.

![Joined intake baseline](baseline-preview.png)

Open the self-contained [baseline viewer](baseline-viewer.html) or
[changed viewer](changed-viewer.html), or use the [baseline GLB](baseline.glb)
and [changed GLB](changed.glb).

## Evidence and limits

[Metadata](metadata.json) binds 1,376 source files, executable hash, original
control/archive hashes and exact invocation. The [source overlay audit](overlay-audit.json)
reconstructs the accepted source from base commit
`ab2f95579e8d6c9a6b509514ec4d3df27baa1449`, 14 tracked patch paths and eight
new files. The [post-run audit](post-run-audit.json) separates later Markdown
acceptance edits from tested runtime source and binary.

The [workflow archive](workflow-evidence.tar.gz) contains complete protocols,
source overlay, gzip native checkpoints, reports and hash-bound renders. The
[check archive](check-evidence.tar.gz) retains actual commands and logs, including
intermediate cap-test and formatting/Clippy failures followed by passing final
checks. The [diagnostic archive](diagnostic-evidence.tar.gz) retains the checkpoint
preflight; preflight alone is not full acceptance. [Archive verification](archive-audit.json)
checks every member's byte count and SHA-256. No compiled executables or build
cache copies are retained. Uncompress a native checkpoint into a fresh ignored
`artifacts/local/` directory before loading it; never overwrite retained evidence.

Topology planning and validation remain on the CPU. Open, cap and bridge can
have zero position recipes and no GPU dispatch; resampling and moving stitches
use the configured position executor. These results do not establish GPU topology
construction, a speedup, arbitrary manifold support or general Blender parity.
Exact stitch placement does not bypass source-contact validation, and no
successful coincident disconnected exact-weld fixture is claimed. Analytic smooth
surfaces and browser/material/UV appearance remain outside this acceptance.
