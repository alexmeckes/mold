# Reusable curves and profiles verification

The [frozen workflow](workflow/summary.json) passes baseline and changed variants
on explicit CPU reference and actual Apple M5 Pro / Metal. Source meshes, entity
IDs, resolved assemblies and GLB bytes agree exactly across executors. The
[viewer](viewer.html) retains both GPU scenes; serve this directory over HTTP.
[Feature guide](../../docs/reusable-curves-profiles.md).

Two cubic paths share one rectangular hollow profile; another solid profile uses
the first path. A fourth consumer uses only the other path and solid profile.
Editing shared section width from 1 to 1.25 and the first path's terminal Z from
3 to 4 changes exactly the three dependent geometric volumes. The unrelated
consumer's coordinates, connectivity and attributes remain exact under the
replacement program's uniform allocation-ID offset of 632. Allocator high-water
state is excluded from this content comparison; references remain revision scoped.

Independent checks evaluate every authored section ring and straight-path frame,
closed connected edge incidence, and hollow/solid volumes. Maximum section
position error is **6.181222467205316e-8**, below the unchanged 0.0002 position
bound. The volume bound is also 0.0002. Expected baseline volumes are
2.25, 2.25, 1.125 and 1.125; changed volumes are 4, 3, 1.5 and 1.125.
A copied mesh with one vertex displaced by 0.01 must fail the section oracle;
all eight per-case negative calibrations per executor reject. No authored controls were rounded,
no geometry guard was relaxed, and no controls were fitted to the output.

Read-only CPU diagnostics retain exact f64 Bernstein samples, unit tangents and
sampled lengths in [reference](workflow/reference-diagnostic/report.json) and
[GPU-session](workflow/gpu-diagnostic/report.json) records. These diagnostics do
not execute GPU recipes or publish document changes. Exact diagnostic comparison
preserves the documented f64 operation order; the independent geometric oracle
uses the fixed metric bound. The [metadata](workflow/run-metadata.json) freezes
936 source/configuration hashes and the release executable hash before the first
request and rechecks them after all runs. Controls and generated programs are
retained beside it.

Per-case reports retain private preview isolation, commit/replay, replacement
regeneration, live undo/redo and replay after saving, current-state checkpoint
reopening, retired-request rejection, GLB structural checks and exact mesh/ID
recovery. Editable native files and compressed request/response transcripts remain
available. Assembly manifests are external to native document checkpoints.

| Check | Executor and actual result |
| --- | --- |
| [Curve math](checks/model.log) | CPU model, 4 passed |
| [Resource programs](document/completed-run.log) | Explicit CPU reference/document, 5 passed |
| [Native resources](checks/native.log) | CPU document, 2 passed |
| [Native prefix](checks/native-prefix.log), [ordering](checks/native-order.log) | CPU document, 1 + 1 passed |
| [CLI diagnostic/discovery](checks/cli.log) | CLI CPU diagnostic, 1 passed |
| [Focused GPU](gpu-focused/gpu.log) | Actual Apple M5 Pro / Metal, 2 passed: shared parameter edit and a nonplanar cubic shared by hollow/solid consumers |
| [Quick integration](quick/summary.json) | Format, 306 Python tests, strict workspace/all-targets Clippy, release CLI build and explicit-reference smoke passed |
| [Final Clippy](checks/clippy-3.log) | Strict workspace/all-targets Clippy passed |
| [Frozen final workflow](workflow/summary.json) | Two variants each on explicit reference and actual Metal, passed |

The focused GPU log precedes the final curve-diagnostic norm implementation change;
the frozen final workflow covers the final source on actual Metal. These are
focused tests and quick integration; the full workspace runtime suite was not
rerun. CPU topology planning and validation surround real GPU construction.
No performance or backend portability claim is made. Optimization remains paused.

The [initial GPU attempt](gpu-attempt-1/gpu.log) rejected intersecting geometry:
the first consumer still occupied the construction origin when the next was
created. The corrected fixture immediately stages every consumer through named,
count-checked vertex transforms, leaving the origin clear before the next step.
This preserves the path/section controls and intersection guards. Earlier Clippy
failures are retained in `checks/`; final `clippy-3.log` and quick integration pass.

Visual review was unavailable because local browser use is disabled in Work
settings. No screenshots or visual acceptance are claimed. The retained GLBs and
two viewer pages support a later review. Sampling remains bounded; the straight
analytic fixture and focused nonplanar case do not prove continuous regularity,
adaptive tessellation, collision freedom or general sweep validity.

[SHA-256 manifest](retained-sha256.json) covers copied evidence and the generated
viewer launcher; this README is excluded. Original local evidence was untouched.
Duplicate reference/source viewer pages were omitted.
