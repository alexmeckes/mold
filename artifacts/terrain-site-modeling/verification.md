# Verification — terrain site modeling

Accepted 2026-10-27. The [full report](workflow/summary.json) records both executors,
both frozen cases and exact comparisons. [Run metadata](workflow/run-metadata.json)
pins the executable, source drivers, input controls and acceptance tolerances
before construction. [Source manifest](checks/tested-source-manifest.json) records
748 Rust/WGSL/JSON/config file hashes and the parent revision; implementation was
uncommitted during testing. No source/config hash changed during the accepted run.

## Checks actually run

| Check | Result / evidence |
| --- | --- |
| Focused model terrain tests, release CPU | [22 passed](checks/model-terrain-release-hole-guard-corrected.log), including existing strips, independent volumes, exact coverage, field preservation, strict represented displacement, and affected named-hole rejection |
| Document/native/schema tests, release CPU | [32 passed](checks/document-focused-release-frozen.log): f64 Scalar compilation, regeneration, replay, prefix migration, current-copy identity/allocator and request barriers |
| Actual GPU feature fixtures | [1 test / 4 fixtures passed](checks/gpu-site-release-final.log), Apple M5 Pro/Metal, grade + concave footing + rounded strip + Y junction; the final combined workflow below also uses the later named-hole rejection guard |
| CLI current-copy recovery, explicit reference | [1 passed](checks/cli-checkpoint-accepted.log), including a prepared edit remaining valid across save |
| Independent checker calibration | [7 passed](checks/courtyard-checker-tests-final.log), including interior ridge and equal-area shifted-outline failures |
| Standard quick runner | [Passed](checks/quick/summary.json): formatting, 219 Python tests, strict workspace Clippy, release CLI build and reference integration smoke |
| Combined courtyard | [Passed](workflow/summary.json): two cases on explicit CPU and actual Metal, four paired GLBs, exact mesh/ID/assembly/GLB equality |
| Focused runtime discovery | [Verified](checks/final-discovery.json): direct, named-selection, Scalar-program shapes and current-checkpoint report |

Rust release verification used `CARGO_PROFILE_RELEASE_LTO=off` with the pinned
Rust toolchain and unchanged Cargo.lock. The full workspace runtime suite was not
rerun. No performance or scaling claim is made. GPU work constructs position/UV
recipes; topology planning, clipping and publication validation remain CPU work.

## Frozen acceptance

The unchanged [controls](workflow/authored-controls.json) use a 20 × 20 terrain,
16 × 16 cells and explicit samples. The [baseline CPU report](workflow/reference/baseline/report.json)
and [changed CPU report](workflow/reference/changed/report.json) have matching
[baseline Metal](workflow/gpu/baseline/report.json) and [changed Metal](workflow/gpu/changed/report.json)
geometry metrics.

Both pads cover exactly 63 square units and preserve all 208 exterior original
grid vertices exactly. Maximum pad-plane error is about 1.2e-8. Displacements
remain inside the authored bound of 2 without adding tolerance to that bound.
All individual parts are connected, closed, oriented, Euler-2 and positive volume.
Foundation outlines are checked against authored edges/corners, with independent
area × 0.5 volume expectations: 20.23 baseline and 22.184375 changed. Network
volumes use independent horizontal-area × vertical-thickness expectations.
The approach uses all represented triangle-overlay corners; the Y profile uses
31 finite center/port/leaf witnesses plus topology and volume checks. These finite
profile witnesses do not establish continuous hydraulic or analytic-surface quality.

Saved current-state files are 6,650,115 and 6,955,835 bytes before lossless compression.
They retain revisions 1 and 4 and retire 1 and 2 request IDs respectively. Live
private preparation, commit, replay, undo and redo pass. Reopened snapshots preserve
exact meshes/IDs/revisions/assemblies and reject retired requests; they start without
old undo/redo history. No fresh-document reconstruction workaround is used.

The reviewer inspected final Metal isometric and top views: [isometric](changed-metal.png),
[top](changed-metal-top.png),
[open-door assembly](changed-metal-open.png). Visual review is supplementary to the geometry checks.
The path stops short of the entrance; walkable access is not an acceptance claim.

## Review fixes

Review replaced f32-coordinate welding with exact intersection identity and explicit
collapse rejection. Grading now preserves neighboring triangle attribute domains,
uses actual shared edges for conformance, and rejects affected holed neighbors to
avoid losing logical hole metadata. Source coordinates, frozen courtyard inputs,
coverage domains and acceptance bounds were not adjusted to accommodate rejection.
An earlier CPU baseline passed; that run was intentionally interrupted during the
changed case to include the final hole guard, then the full run was repeated.

Reproduce with the commands in the [workflow guide](../../docs/environment-courtyard.md).
Use a fresh ignored output directory; never overwrite this retained evidence.
