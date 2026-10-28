# Composable plants retained verification

The frozen connected-tree/shrub, shaped-leaf and grass/rosette workflow passed
both baseline and changed variants on the explicit CPU reference executor and
Apple M5 Pro / Metal. The [accepted summary](accepted/summary.json) records exact
source meshes, entity IDs, assemblies and paired full/plants GLB bytes across
executors, plus unchanged house content under replacement allocation IDs.
[Open the retained viewer](accepted/viewer.html) through a local HTTP server.

The [workflow guide](../../docs/environment-composable-plants.md) describes the
42-step, 18-part, 41-instance fixture and its independent geometry checks.
[Run metadata](accepted/run-metadata.json) freezes 931 source/configuration hashes
before the first native request, plus executable SHA-256
`86889730f0330022f4ecf16eb9d8345fa90864ed09cbf30c19770e970848071b`.
All 931 hashes were rechecked against the working tree when curating this record.
Authored controls and the 0.0002 position/UV and collar area/volume bounds were
preserved. CPU topology planning and publication validation surround recipe
execution; Metal success is actual GPU construction, not a reference fallback.
No portability or performance improvement is claimed. Optimization remains paused.

The per-case reports under [reference](accepted/reference/) and [GPU](accepted/gpu/)
retain analytic section, fork, root/collar, leaf, rosette and existing house checks;
private preview/commit isolation; replay and replacement-program regeneration;
live undo/redo and replay after saving; current-state checkpoint reopening and
retired-request rejection. Native checkpoints retain editable content; assembly
manifests remain external. Compressed protocol transcripts preserve exact requests
and responses. Only GPU full/plants viewers are retained; duplicate reference and
source viewers were omitted. Original local run directories were left untouched.

Focused checks actually run (Rust CPU checks use the pinned toolchain):

| Evidence | Executor and result |
| --- | --- |
| [Branch graph UV guard](integration/branch-graph-uv-guard.log) | CPU model, 6 passed |
| [Shaped leaf](shaped-leaf/model-final.log) | CPU model, 5 passed |
| [Rosette](integration/plant-rosette-model-attempt3.log) | CPU model, 5 passed |
| [Collar attributes](integration/plant-collar-model-attributes.log) | CPU model, 1 passed |
| [Document integration](integration/document-final.log) | Reference/document, 2 passed |
| [Collar composition](integration/document-collar-final.log) | Reference/document, 3 passed |
| [Native Scalars](integration/native-scalars-final.log), [prefixes](integration/native-prefixes.log), [ordering](integration/native-order.log) | CPU document, 3 + 1 + 1 passed |
| [GPU integration](integration/gpu-final.log) | Apple M5 Pro / Metal, 2 passed: six constructor cases and two collar radii |
| [Python](integration/python-final.log) | Python, 306 passed |
| [Quick integration](quick/summary.json) | Format, 306 Python runner tests, strict workspace Clippy, release CLI build, explicit-reference smoke passed |
| [Final Clippy](integration/clippy-final.log) | Strict workspace/all-targets check passed |

These are focused checks and quick integration, not a full workspace runtime test
run. Visual review was unavailable: opening the retained viewer was attempted,
but computer-use reported that local browser use is disabled in Work settings.
No screenshot or visual acceptance is claimed. The retained viewers and GLBs are
available for a subsequent visual review. Foliage remains separately instanced
open sheets, bases are embedded rather than terrain conforming, and dense canopy
quality and assembly-wide foliage collision freedom are outside this fixture.

The [first frozen workflow](failed-workflow/summary.json) rejected `tree_bridge`:
its named target resolved 16 faces where eight edges were required. Revision zero
remained unchanged. The accepted recipe uses the count-checked collar edge roles;
this is target selection recovery, not relaxed geometry bounds. Earlier failed
build/test logs are retained in `integration/` and `shaped-leaf/`, including the
GPU example's unknown `kind` wire field, native scalar JSON number representation
assertion, and intermediate compiler failures. Their successful successors are
listed above; failed attempts are not counted as passes. Independent checker
calibration fixtures and reports are also retained beside their logs.

[File hashes](retained-sha256.json) cover the copied evidence, byte-for-byte from
the local runs. Documentation files are excluded from that copied-file manifest.
