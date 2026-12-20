# Incremental group-pattern parameters

An asset batch containing only `set_asset_parameters` can reuse current preparation
when its only changed consumers are group patterns. Linear/grid/radial count,
spacing, angle, translation and rotation controls use their existing expressions
and guards. This extends [direct group placement](incremental-placement.md) to
parameter-driven root placement; it is not general incremental mesh regeneration.
The follow-up [instance/socket binding path](incremental-bindings.md) also reuses
immutable sources for ordinary translation, rotation and socket parameter edits
in warm grouped assets, with full hierarchy recomposition.
The [prototype-pattern path](incremental-patterns.md) extends that source reuse to
linear, grid, radial, path, closed-path and surface pattern controls. It retains
all count, name and preflight checks, regenerates changed pattern frames and
recomposes the full dependent hierarchy.

Use the existing `asset_preview` and `asset_apply` envelopes and revision guards.
No wire fields, native capabilities or explicit fast-mode options were added.
[Shared parameters](parametric-assets.md) and [subassemblies](subassemblies.md)
remain the request/semantics references.

## Dependency proof and fallback

The existing bounded evaluator validates the candidate parameter map and evaluates
all derived expressions in its original lexical order. Classification compares
every consumer expression's old and new f64 bits. This follows derived dependencies
and distinguishes signed zero; it does not round values to f32 or infer equality
from the final represented placement.

A changed ordinary instance or socket binding leaves this group-only path and may
use the [binding path](incremental-bindings.md). Changed prototype-pattern controls
use the [prototype-pattern path](incremental-patterns.md), including batches that
also change group-pattern or ordinary binding values. Changed part-parameter
bindings and surface-socket controls select full regeneration.
Mixed command batches, missing preparation, ungrouped assets and uncertain cases
also use the full path. Geometry-changing parameters continue to regenerate their
affected source programs; those sources are not reused under the placement proof.

When only group-pattern consumers change, the candidate retains its source
documents, prototypes, sockets and group definitions exactly. It reevaluates only
dirty group patterns, preserving authored pattern order and empty pattern entries.
Unused or canceling parameter edits still retain their authored parameter values
and transaction records, even if every consumer result is unchanged.

Every authored group instance still resolves its ordered socket snaps. Spacing or
frame edits use the existing affected-root expansion. Count changes use the model's
complete hierarchy expansion over prepared sources when root structure changes.
All root/leaf/node budgets, name collisions, transform/precision guards and
hierarchy correspondence checks remain enforced. The previous direct-placement
collision-before-budget diagnostic ordering is preserved.

The refreshed pattern roots replace the current preparation only after successful
publication. A later direct group move uses those new roots. Preview remains
private; rejected edits retain the published state. The preparation remains
current-only, absent from undo snapshots and native files. Undo/redo invalidate it.
Native loading/replay retains full validation, then retains current grouped
preparation, allowing the first supported edit after load to reuse it. Ungrouped
assets retain their full path. See the [deeper runtime guide](deep-runtime-performance.md)
for preparation lifetime and same-call validation reuse.

## Measurement policy

```sh
python3 scripts/benchmark_incremental_parameters.py \
  --baseline OLD --candidate NEW \
  --out artifacts/local/fresh-parameter-benchmark --repeats 3
```

The driver loads identical baseline-created native inputs into persistent explicit
CPU reference sessions. The shared hatch fixture starts with a 6 × 10 module grid
plus an independent service module: 61 modules, 611 visible leaves and four source
meshes. A derived spacing control changes from 4 to 4.5; row count then changes from
6 to 7, yielding 71 modules and 711 leaves. Independent checks verify root origins,
unchanged source identities/meshes/attributes, and unrelated service/wall nodes.

Each stage records load and cold preview/apply separately, then one warmup and
three alternating paired samples. Warm apply uses the same untimed hierarchy
inspection after reload in both executables. Transport, execution and JSON decode
are timed; setup, load, inspection, hashing and native save/recovery are outside
warm timings. First-call measurements are individual observations, not medians.

The retained measurements and `cold_*` driver fields describe the recorded engine.
Current native loading retains validated grouped preparation, so a first call after
load is not necessarily cold. Historical measurements and driver fields remain
unchanged.

Complete responses and native bytes must match. Private previews leave their input
checkpoint exact. A subsequent service move checks refreshed pattern roots, source
preservation, undo/redo and native reopening. These are bounded local CPU timings,
not GPU throughput, peak-memory or general scaling claims. Build both binaries with
the pinned toolchain, lockfile and identical release settings; this pass uses
`CARGO_PROFILE_RELEASE_LTO=off`.

## Recorded results

The accepted report (`benchmarks/mesh-incremental-parameters-2026-11-01.json`, archived)
contains every timing sample, input/result hash and verification outcome. The
evidence archive (`benchmarks/mesh-incremental-parameters-2026-11-01-evidence.tar.gz`, archived)
retains before/after source, drivers, actual fixture/native files and logs, excluding
executables. Local Apple M5 Pro CPU medians are:

| Edit | Warm operation | Before | After | Speedup |
| --- | --- | ---: | ---: | ---: |
| Spacing | preview | 282.54 ms | 44.90 ms | 6.29× |
| Spacing | apply | 245.15 ms | 1.98 ms | 123.61× |
| Count | preview | 279.46 ms | 29.79 ms | 9.38× |
| Count | apply | 233.26 ms | 3.83 ms | 60.84× |

Spacing changes 600 existing nodes and preserves 133 nodes exactly. Increasing
count preserves all 733 existing nodes and adds 120 nodes. All four source
documents, meshes, attributes and identities remain exact; the independent service
module and wall stay unchanged. Complete old/new responses, intermediate checkpoints
and final native histories match. Subsequent direct placement uses the updated
pattern roots, and undo/redo/native reopening pass.

Cold behavior was essentially unchanged in that experiment. Single observations, separate from
the warm medians:

| Stage | Measurement | Before | After |
| --- | --- | ---: | ---: |
| Spacing | Native load | 1522.1 ms | 1526.0 ms |
| Spacing | Cold preview | 534.4 ms | 539.9 ms |
| Spacing | Cold apply | 269.0 ms | 256.8 ms |
| Count | Native load | 2027.0 ms | 1983.9 ms |
| Count | Cold preview | 511.8 ms | 512.8 ms |
| Count | Cold apply | 236.5 ms | 240.5 ms |

## Verification and review

All 79 focused integration tests pass, including seven new parameter regressions.
They compare serialized results with full regeneration, preserve source pointers
and native state, exercise derived/canceling/signed-zero values, count and zero-count
changes, geometry/prototype/instance/socket fallback, rejection atomicity, recovery,
and subsequent direct moves. The representative spacing/count workflow also passes
on explicit CPU reference and actual Apple M5 Pro / Metal with exact hierarchy
agreement: 22 requests per executor, independently checked row origins, private
preview, source preservation and native recovery. Placement remains CPU work over
GPU-constructed source geometry; no new GPU computation is claimed.

Cross-review restored the legacy warm placement collision-before-budget check
before compilation. One new test initially assumed warm and complete regeneration
had identical error precedence. A separate old/new executable oracle confirmed the
legacy distinction: warm placement reports the pattern-name collision first, while
complete regeneration reports the earlier root-budget error. Only that test
expectation was corrected; both policies remain unchanged. Initial logs and the
oracle are retained. Production code stayed frozen during checks and benchmarks.

Scoped formatting and driver syntax checks pass. Full workspace tests and Clippy
were not run. No task build or profiler ran concurrently with accepted timings.
