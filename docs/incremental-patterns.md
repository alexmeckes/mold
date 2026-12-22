# Incremental prototype-pattern parameters

Warm grouped assets can reuse validated source meshes when parameter-only edits
change ordinary prototype patterns. This covers linear/grid/radial controls,
open-path and closed-path distribution/offset controls, and surface-pattern
normal offset or roll. Use existing `asset_preview` and `asset_apply` requests;
there is no new wire field, native capability or fast-mode option.

## Reuse and fallback

The existing bounded evaluator compares consumer expression f64 bits, including
derived values and signed zero. Changed source-part parameter bindings or
surface-socket controls still select full regeneration. Mixed command batches,
cold preparation and ungrouped assets retain their full path. Source coordinates,
conversion tolerances and geometry guards are unchanged.

A supported edit restores authored instances and runs the ordinary pattern
preparation. Count, name, index and resource preflight checks run for every pattern
in their existing order. The shared expansion implementation generates frames for
dirty patterns and copies prior validated member frames for unchanged patterns.
Count/index preflight and inspection can still sample unchanged paths or surfaces;
this is not a cache of every sampling operation.

Ordinary instance/socket bindings are applied after expansion, preserving their
existing ordering and authored rotation bases. An immutable source proof retains
exact source meshes and pivots; socket metadata and every ordinary placement are
validated again. Group definitions, dependent snap data and the complete hierarchy
are rebuilt. Combined prototype-pattern, binding and group-pattern parameter edits
use this route when their source-geometry and surface-socket consumers are unchanged.

The successful candidate replaces current preparation; preview remains private and
rejection is atomic. Subsequent parameter and direct group edits use refreshed
members and snap data. Undo/redo invalidate the cache. Native loading/replay fully
validates, then retains current grouped preparation for the first supported edit
after load. Ungrouped assets retain their full path. No derived cache is serialized
or retained in history snapshots. See the [deeper runtime guide](deep-runtime-performance.md)
for preparation lifetime and indexed hierarchy/preview lookups.

Structured pattern paths retain their index identity when a count grows. Parent
indices and generated flat leaf handles may be renumbered; re-resolve revision-scoped
handles after every edit. Shrinking a pattern rejects if an authored snap still
references a removed member. Pattern count changes do not promise the same physical
position at an existing index: distributions may resample all stations.

## Reproduce the comparison

```sh
python3 scripts/benchmark_incremental_patterns.py \
  --baseline OLD --candidate NEW \
  --out artifacts/local/fresh-pattern-benchmark --repeats 3
```

The benchmark uses the same baseline-authored native inputs in both executables.
The hatch fixture contains 60 grid modules, a wall-mounted service module and a
follower snapped to it. Increasing clips from 8 to 12 changes 62 modules from 621
to 869 visible leaves; a second edit changes the closed-path offset from 0.1 to 0.2.
Source meshes, attributes and native source documents must remain exact. Stable
structured paths identify unchanged non-clip nodes, with parent and leaf handles
resolved to paths. Complete baseline/candidate responses and native bytes are also
compared without that normalization. A subsequent direct group move checks refreshed
prototypes, then undo/redo and native reopening check recovery.

Warm timings use one warmup and three alternating paired samples. Each apply starts
from the same checkpoint, with the same untimed hierarchy preparation query in both
executables. Transport, execution and JSON decoding are timed; setup, loading,
inspection, hashing and recovery are excluded. Cold calls and load are reported
separately as single observations. Use the pinned toolchain and lockfile with equal
release settings; this pass uses `CARGO_PROFILE_RELEASE_LTO=off`.

The retained measurements and `cold_*` driver fields describe the recorded engine.
Current native loading retains validated grouped preparation, so a first call after
load is not necessarily cold. Historical measurements and driver fields remain
unchanged.

These are CPU application-latency comparisons. GPU construction remains separate
from CPU placement and publication validation; no GPU-throughput, peak-memory or
general scaling claim follows from these measurements.

## Recorded results

The accepted report (`benchmarks/mesh-incremental-patterns-2026-11-01.json`, archived)
contains raw timing samples and verification outcomes. The
evidence archive (`benchmarks/mesh-incremental-patterns-2026-11-01-evidence.tar.gz`, archived)
retains source snapshots, manifests, drivers, exact response bodies, native files
and logs, excluding executables. Repeated protocol responses are stored once by
content hash. Local Apple M5 Pro CPU medians:

| Edit | Warm operation | Before | After | Speedup |
| --- | --- | ---: | ---: | ---: |
| Count | preview | 335.67 ms | 62.47 ms | 5.37× |
| Count | apply | 282.90 ms | 9.31 ms | 30.38× |
| Offset | preview | 367.94 ms | 67.82 ms | 5.42× |
| Offset | apply | 269.06 ms | 6.09 ms | 44.15× |

Count changes 434 existing clip nodes, adds 248 and preserves 311 semantic nodes.
Offset changes 744 clip nodes and preserves 249. All source meshes, attributes,
pivots, sockets and native source documents remain exact. Non-clip paths and
placements remain unchanged after positional handles are resolved to paths.
Complete responses and native bytes match the previous engine, including the
subsequent service/follower move and recovery.

Unrelated workspace builds were active during measurement. All samples and build
process snapshots are retained; paired order alternates and inputs/policies match,
but these are contended-host observations rather than isolated performance estimates.
No task build, GPU smoke or profiler ran concurrently with accepted timings.
Cold calls used full regeneration in that experiment; single observations are recorded separately:

| Edit | Measurement | Before | After |
| --- | --- | ---: | ---: |
| Count | Native load | 1306.2 ms | 1803.2 ms |
| Count | Cold preview | 602.2 ms | 621.3 ms |
| Count | Cold apply | 184.0 ms | 283.8 ms |
| Offset | Native load | 2249.0 ms | 2181.4 ms |
| Offset | Cold preview | 570.8 ms | 576.8 ms |
| Offset | Cold apply | 249.2 ms | 272.9 ms |

## Verification and review

All 29 focused tests pass across five integration binaries, including seven new
tests covering all six pattern kinds. They exercise source alias/native preservation,
unchanged patterns, count growth/zero, path/closed spacing, mixed bindings/group
controls, ordered snaps and removed targets, authored f64 values, precision and
resource/name failures, conservative source/surface-socket fallback, and recovery
followed by later parameter/direct group edits.

The 24-request representative workflow passes on explicit CPU reference and actual
Apple M5 Pro / Metal, with matching observations after normalizing only backend and
separately created asset/document identities. It checks independent closed-path
station distances and group origins, unchanged sources, private preview, direct
placement, undo/redo and native reopening.

Initial test failures exposed an untyped f64 literal, a helper looking up consumed
prototype names in flattened output, and sampled positive fixtures placed beyond
their authored precision budget. The fixes use explicit f64, resolve ordinary
prototype names, and place the sampled positive fixtures locally. Original samples,
controls and tolerances are unchanged; the original large-origin cases now have
explicit rejection coverage. Initial sources/logs are retained. Production code
remained frozen throughout checks and measurement.

Sol 6.1 agents implemented the changes, tests and drivers; root reviewed the code,
ran validation and reviewed the evidence. Scoped formatting, driver syntax and
local documentation links pass. Full workspace tests and Clippy were not run.
