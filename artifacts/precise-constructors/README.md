# Precise constructor acceptance

Optimization is paused. This pass adds authored f64 revolution, hollow profile
sweep, matched multi-section loft and open-section sweep, with typed direct APIs,
precise feature-stack edits, discovery and native recovery. Read the
[constructor contract](../../docs/precise-constructors.md) for supported topology,
immutable source domains, framing, precision, attributes and named outputs.

The [paired intake](summary.json) passes all six baseline/changed/returned states
on explicit CPU reference and actual **Apple M5 Pro / Metal**, with exact meshes,
IDs, fields, named output memberships, immutable sources, GLBs and normalized
requests for corresponding executor states. The five parts are a revolved collar,
hollow bent tube, matched round-to-chamfered-rectangle transition, shelled open
U-section rail and two-hole mounting plate. Interface gaps remain 0.125; this is a
separated assembly, without welded or Boolean-joined duct acceptance.

| Measure | Recorded result | Gate |
| --- | --- | --- |
| Maximum canonical position error | 5.329070518200751e-15 | 2e-6 |
| Maximum canonical volume error, checking parts and assembly independently | 8.881784197001252e-15 | 2e-6 |
| Maximum decoded GLB position error | 1.5534106845294104e-7 | 2e-6 |
| Largest native checkpoint | 47,000,748 bytes | 67,108,864 bytes |
| Baseline vertices / edges / faces | 216 / 478 / 262 | Five closed components, total Euler characteristic 0 |
| Changed vertices / edges / faces | 248 / 542 / 294 | Same component topology |

[Metrics](acceptance-metrics.json), [frozen controls](frozen-controls.json) and the
[complete paired report](summary.json) record the exact scope. Represented-volume
oracles follow physical triangle diagonals; smooth loft volume and exported f32
volume remain separate diagnostics. No analytic smooth-surface, general modeling
parity, performance or cross-backend portability claim is made.

Private preview/discard, successful prepare/commit, idempotent replay, ten atomic
rejection checks per executor, changed-state continuation and undo/redo pass.
Read-only immediate snapshots compare mesh, revision, outputs, selections,
controls/source summaries and undo/redo availability. A coupled invalid apply
batch additionally compares full native history, ledger and content, allowing
allocator reservations. All three native states reopen; baseline and returned
saves reopen byte-identically. Return restores canonical baseline geometry,
attributes and named memberships; generated IDs, revisions and history advance.
The original sources, station domains and geometry gates stay fixed.

## Review and checks

Review found a real precision inversion in an uncapped profile whose outer and
inner loops were one f64 step apart. Compensated decoding could reverse their
nesting under a face-altitude-only error bound. The fix uses the minimum of the
generated mesh feature and an exact conservative authored-section edge/clearance
bound for both anchor/target limits and recipe error. It also covers nonadjacent
open edges and adjacent hairpins. The original repro now rejects atomically;
a resolvable thin-wall control preserves its geometry on both executors.

[Coverage](coverage-summary.json) records final focused checks: 16 model, three
document, one CLI and two reference/actual-device integration Rust tests; 387
Python tests; strict release workspace/all-target Clippy; formatting; whitespace;
two byte-exact legacy native checkpoints; and the 11-request reference example.
The supplemental full-workspace invocation passed 2,362 tests across 453 result
groups, with six existing diagnostics ignored. It began before the final clearance
correction and overlapped focused rebuilds. It is not a frozen final-source
full-suite run; the focused reruns establish coverage of that correction.
Local Markdown file/image targets pass the [documentation link check](doc-links.json);
fragment anchors and external URLs are outside that check.
Verification uses the pinned toolchain and shared release cache with
`CARGO_PROFILE_RELEASE_LTO=off`, without changing repository build profiles.

Root reviewed [static actual-GPU exports](visual-review.json), including full
front/back framing and collar/transition closeups. Browser interaction and
material/UV appearance testing are unexecuted. New faces have per-face unit UV
charts, not a continuous sweep parameterization.

![Baseline actual-GPU export](baseline-preview.png)

Open the self-contained [baseline viewer](baseline-viewer.html) or
[changed viewer](changed-viewer.html); no server is required. The represented
meshes are available as [baseline GLB](baseline.glb) and [changed GLB](changed.glb).
Full renders and their GLB hashes are retained in the workflow archive.

## Reproduction and retained diagnostics

[Metadata](metadata.json) binds 1,368 source hashes, the executable hash, exact
invocation, frozen controls, resource limits and 600-second client response
allowance. [Overlay audit](overlay-audit.json) verifies the tracked patch applies
to base commit `e187cac24f239b23b790b39c9870af1fa3c48c9c` and that all seven new
source files match frozen hashes. [Post-run audit](post-run-audit.json) separates
later Markdown acceptance edits from the tested code and executable.

The [workflow archive](workflow-evidence.tar.gz) contains the source overlay,
protocols, actual native checkpoints as gzip, per-executor reports and renders.
Extract a gzip checkpoint to a fresh ignored path before `precise_load`; the
native API consumes JSON, not gzip. [Check evidence](check-evidence.tar.gz)
retains commands, logs, compatibility checks and the exact thin-loop repro's
post-fix rejection. [Diagnostic evidence](diagnostic-evidence.tar.gz) retains:

- A single-operand export-union driver error and its correction to a direct target.
- A rail-shell oracle correction that preserves physical quad diagonals, with a
  warped-roof negative calibration; engine targets and tolerances were not changed.
- An interrupted preflight, a 120-second client wait failure during returned native
  validation, and the later run interrupted when review found the precision bug.
- The pre-fix thin-loop request, decoded inverted radii and executable hash.

The final 600-second client allowance changes no engine precision, geometry,
history or 64 MiB checkpoint bound. A wait timeout is not a geometry rejection.
Earlier standalone reference diagnostics are not claimed as final paired
standalone workflows; final focused tests cover all four constructor families,
and the final paired workflow composes them in the intake.

[Archive audit](archive-audit.json) verifies every archived member by byte count
and SHA-256; individual indexes enumerate members. Checkpoints are compressed,
source overlays are retained, and no compiled binaries or build-cache copies are
included. Reproduce in a fresh directory under ignored `artifacts/local/`; never
rerun a driver over this retained evidence.
