# Native loading, preview and JSON runtime costs

This performance pass reuses work already validated during the current operation,
indexes repeated hierarchy lookups and removes intermediate JSON/mesh copies.
Existing modeling commands, source coordinates, precision tolerances, resource
bounds, attributes and output roles remain unchanged.

## What changes

- **Native loading:** every embedded document, snapshot, command, recipe and history
  relationship is still validated. Only after all checks succeed does a grouped
  asset retain the preparation built for its current snapshot. Loading a checkpoint saved
  after undo retains preparation for its current snapshot, not the latest replayed
  state.
  Immutable shared document identity also avoids redundant serialization during
  equality checks; distinct documents keep the existing comparison.
- **Hierarchy preparation:** grouped prototype resolution wraps the result of full
  source and placement validation in an immutable proof, consumed in the same call.
  This avoids immediately repeating that source audit. There is no unchecked proof
  constructor and no serialized cache. Plain/empty staging retains its old path.
- **Preview:** an existing prepared hierarchy is borrowed, and name indexes replace
  repeated scans through flattened instances. The full preview remains available;
  geometry samples, equality rules and result ordering are unchanged.
- **JSON transport:** response payloads borrow meshes/assemblies and move existing
  normalized JSON values into envelopes. Normalization remains in place to preserve
  numeric-key ordering, f32 decimal representation, f64 values and lossless u64 IDs.

Undo/redo still invalidate preparation. Native load now retains validated current
preparation; a first request after load is consequently not necessarily cold.
Historical benchmark fields named `cold_*` still describe their recorded runs.
Source edits still regenerate geometry and pass normal validation.

For multiply invalid edits, the historical warm and full routes can report different
first errors. A loaded asset now uses warm-route priority where eligible. This is
not a promise of byte-identical diagnostics for every invalid request. The retained
load diagnostic oracle exercises a simultaneous root-budget/name-collision failure
and checks atomic rejection; complete successful-response equality is checked
separately by the benchmark.

## Reproduce

```sh
python3 scripts/benchmark_deep_runtime.py \
  --baseline OLD --candidate NEW \
  --out artifacts/local/fresh-deep-runtime --repeats 3
```

Use the pinned Rust toolchain and lockfile, with equivalent release settings
(`CARGO_PROFILE_RELEASE_LTO=off` for this run). The driver shares baseline-authored
native inputs between both binaries: a 62-module hatch with 621 visible leaves,
and a history checkpoint with 869 leaves saved after undoing a source-geometry edit.
The latter has current geometry distinct from the latest record.

One warmup is excluded, followed by three alternating paired samples. Measured
native load feeds first-after-load preview. An identical untimed hierarchy query
precedes warm preview. Separate reloads precede first-after-load apply; the initial
fixture also measures a warmed source-geometry edit that must regenerate sources.
Transport, execution and JSON decoding are timed. Request encoding, logging,
hashing, native saves and correctness checks are outside the timer.

Complete literal response bytes, native files, discovery/schema results, per-part
mesh output and assembled output are compared. Preview must leave native bytes
unchanged, placement must preserve source native documents, and undo/redo/reopening
must recover the same state. These are bounded CPU application-latency observations,
not GPU-throughput, peak-memory or general scaling claims.

## Recorded results

The accepted report (`benchmarks/mesh-deep-runtime-2026-11-01.json`, archived) retains
all samples and checks. Its evidence archive (`benchmarks/mesh-deep-runtime-2026-11-01-evidence.tar.gz`, archived)
contains source snapshots/hashes, drivers, literal response bodies, native files,
profiles and validation logs, excluding executables. Apple M5 Pro CPU medians:

| Fixture | Operation | Before | After | Ratio |
| --- | --- | ---: | ---: | ---: |
| initial | native-load | 1618.49 ms | 1514.65 ms | 1.07× |
| initial | first-after-load-preview | 577.64 ms | 35.73 ms | 16.17× |
| initial | warm-preview | 48.90 ms | 46.79 ms | 1.05× |
| initial | first-after-load-apply | 266.79 ms | 5.48 ms | 48.72× |
| initial | warm-source-geometry-apply | 1194.54 ms | 1052.98 ms | 1.13× |
| history | native-load | 4413.18 ms | 3637.21 ms | 1.21× |
| history | first-after-load-preview | 542.81 ms | 32.22 ms | 16.85× |
| history | warm-preview | 44.22 ms | 46.23 ms | 0.96× |
| history | first-after-load-apply | 257.74 ms | 7.00 ms | 36.84× |
| initial | load + first preview | 2218.34 ms | 1550.33 ms | 1.43× |
| history | load + first preview | 4950.12 ms | 3679.80 ms | 1.35× |

Combined rows sum the corresponding load and immediately following first-preview
sample before taking the median; they exclude the same intervening untimed driver
work. First-edit gains therefore do not merely move work into loading. Native
loading improves modestly, while already-warm preview remains effectively flat
(the two fixture medians move in opposite directions). The source-geometry edit's
observed median improves 1.13×, but its samples vary substantially.

A heavy unrelated simulation and other builds were active during measurement.
Process snapshots and all samples are retained. These three-pair observations are
not isolated estimates or evidence of a general warm-preview throughput gain.
No task build, smoke or profiler ran during the paired timing run. Retaining current
preparation after load keeps that cache alive; retained/peak memory was not measured.

## Verification

All 58 distinct focused tests pass: 33 CLI unit tests, three CLI subassembly tests,
seven document pattern tests, three native-load tests and twelve model preparation
tests. They cover normalized wire bytes (large u64 IDs, f32/f64, signed zero,
numeric-key ordering and escaping), immutable proof guards, current-after-undo
recovery, forged native records, and existing placement/precision/resource policies.

The initial tamper-test fixture replaced a native f64 frame with integer JSON
components, so its re-signed checksum differed after typed normalization. The fix
changes only the retained f64 translation, preserving the intended forged target.
No production guard was changed. Two obsolete private wrappers were removed after
the initial test build. The final CLI was rebuilt without those warnings; the native
and model tests were then run successfully. Initial/final logs and source snapshots
are retained. Full workspace tests and Clippy were not run.

The final binary passes the 24-request representative workflow on explicit CPU
reference and actual Apple M5 Pro / Metal, with exact normalized observations after
removing only backend and separately created asset/document identities. Independent
station/frame checks, unchanged source documents, private preview, later placement,
undo/redo and native reopening pass. The separate diagnostic oracle confirms the
existing warm/full error orders and the first-after-load priority change, with native
bytes unchanged after rejection. The paired CPU benchmark checks complete literal
successful responses and native bytes, discovery, source access, assembly and recovery.

Sol 6.1 agents implemented the changes and tests; root reviewed the source, ran the
checks and reviewed the paired evidence. Baseline and candidate profiles support
replacing repeated hierarchy scans, but still show required serialization, native
replay and geometry validation. Sample counts are not used as performance estimates.

## Reopening an asset with edit history

During a native asset load, embedded document checks, snapshot validation and
command replay can encounter the same triangle surface several times. The loader
now remembers successful exact intersection checks for the duration of that load.
Each mesh still passes structural validation, triangulation and spatial index
construction. Reuse requires the complete ordered triangle sequence to match,
including face IDs, vertex IDs and every represented f32 coordinate bit.
A changed triangle takes the ordinary contact check. The scope retains up to
64 surfaces, with a 2 MiB limit per key and 16 MiB total key payload per thread.
The outermost scope releases the stored keys when it exits.

Set `MESH_ASSET_LOAD_TIMING=1` to write stage durations to stderr during loading.
For the paired CPU comparison, use release binaries built with the pinned toolchain,
lockfile and the same LTO setting. The driver extracts the two original native
files and preview requests from the retained evidence archive.

```sh
python3 scripts/benchmark_native_reopen.py --baseline OLD --candidate NEW \
  --out artifacts/local/fresh-native-reopen
```

The paired report (`benchmarks/mesh-native-reopen-2026-11-04.json`, archived) records three alternating
CPU reference samples per fixture after one warmup. Each sample adds the timed
load and immediately following preview.

| Native checkpoint | Before | After | Speedup |
| --- | ---: | ---: | ---: |
| Initial | 1598 ms | 482 ms | 3.31× |
| History | 3959 ms | 1025 ms | 3.86× |

On the history checkpoint, loading alone fell from 3.92 s to 0.96 s. The first
preview alone rose from 36 ms to 51 ms in this three-pair run on a busy host.

The saved history fixture has a current state distinct from its latest edit.
Both binaries produced identical compared response bytes and native files.
Redo, undo, reopening, re-signed history rejection and contact diagnostics passed.

## Live source geometry edits

Widening the grouped hatch rebuilds the seal and inset plate and moves their clips.
When a live batch of shared parameter changes expands to a source edit on a prepared
assembly, preview and apply now each collect successful contact checks during
candidate construction. They use the same ordered triangle identities and limits as
native loading. Structural, attribute and placement validation still run for every
candidate. The scope ends before publishing an edit or returning its preview.

Set `MESH_STAGE_TIMING=1` before launching the CLI for nested asset edit timings
on stderr. Part rebuild, intersection checking, placements, hierarchy construction
and preview reporting have separate markers. Durations include their child stages.

| Width 2.4 → 2.7 | Before | After | Speedup |
| --- | ---: | ---: | ---: |
| Preview | 1033.1 ms | 316.4 ms | 3.26× |
| Apply | 1007.2 ms | 284.9 ms | 3.54× |

The paired CPU report (`benchmarks/mesh-live-shape-edit-2026-11-04.json`, archived) records all samples, separate
instrumented observations and the host load. Each measured edit starts from the
same reloaded and warmed revision. Complete responses, applied meshes, saved bytes
and reopened assemblies matched across binaries. Independent geometry checks cover
the panel outline, four seal corners at each of 32 stations, and clip positions and
tangents for eight clips in each of 62 modules. The same width workflow passed on
Apple M5 Pro / Metal. The wall and clip source identities and meshes were preserved
in the CPU workflow.

To reproduce, supply the previous and candidate release executables built with
the pinned toolchain, lockfile and `CARGO_PROFILE_RELEASE_LTO=off`.

```sh
work=$(mktemp -d artifacts/local/live-width-XXXXXX)
tar -xOf benchmarks/mesh-deep-runtime-2026-11-01-evidence.tar.gz paired/initial.native.json > "$work/initial.native.json"
env -u MESH_STAGE_TIMING -u MESH_ASSET_LOAD_TIMING python3 scripts/benchmark_live_shape_edit.py \
  --baseline OLD --candidate NEW --fixture "$work/initial.native.json" --out "$work/results"
```

## Publishing an inspected asset edit

The prepared-edit API keeps the validated candidate so commit can publish it
without executing geometry again. Both routes were measured on the same pinned
release executable. Each route widened the original 62-module hatch from 2.4 to
2.7 after loading the same checkpoint and inspecting the hierarchy.

| CPU reference route | Median total request time |
| --- | ---: |
| `asset_preview` + `asset_apply` | 601.6 ms |
| `asset_prepare` + `asset_commit` | 320.2 ms |

The 1.88× speedup is the ratio of median paired-route totals across three
alternating pairs after one warmup pair. Times include JSONL transport, execution
and decoding for the two requests. Median commit time was 3.56 ms. The checkpoint,
physical checks and time a caller might spend reviewing the candidate are outside
the measured requests. These samples cover this workflow on a busy host.

On both CPU reference and Apple M5 Pro / Metal, the two routes produced identical
preview payloads, commit receipts, part meshes, assemblies and native bytes,
including after reopening. The independent physical checks covered the panel
outline, 32 seal sections and 496 clip positions and tangents. The Metal run
checked correctness only. See the samples, executor identities and hashes (`benchmarks/mesh-asset-prepare-2026-11-04.json`, archived)
with the request logs and focused checks (`benchmarks/mesh-asset-prepare-2026-11-04-evidence.tar.gz`, archived).
The [API contract](local-parts.md#prepare-and-commit-an-edit) covers token recovery.

To reproduce with the pinned release executable built with
`CARGO_PROFILE_RELEASE_LTO=off`, run from the workspace root.

```sh
work=$(mktemp -d artifacts/local/asset-prepare-XXXXXX)
tar -xOf benchmarks/mesh-deep-runtime-2026-11-01-evidence.tar.gz paired/initial.native.json > "$work/initial.native.json"
python3 scripts/benchmark_asset_prepare.py --candidate target/release/mesh-cli \
  --fixture "$work/initial.native.json" --out "$work/reference"
python3 scripts/benchmark_asset_prepare.py --candidate target/release/mesh-cli \
  --fixture "$work/initial.native.json" --out "$work/metal" --metal-correctness
```
