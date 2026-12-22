# Incremental prototype and socket bindings

Warm grouped assets can reuse validated source meshes when a parameter-only batch
changes `instance_translation`, `instance_rotation` or `socket_translation` bindings.
Dependent ordinary snaps, group snaps and shared group copies receive the updated
placements. Use the existing `asset_preview` / `asset_apply` requests with revision
guards; no schema, native capability or fast-mode switch was added.

## What is reused

The bounded parameter evaluator compares old and new consumer expression f64 bits,
including derived expressions and signed zero. Changed part-parameter bindings
or surface-socket controls require full regeneration. Changed prototype-pattern
controls use the [prototype-pattern path](incremental-patterns.md): linear, grid,
radial, path, closed-path and surface patterns retain unchanged member frames and
regenerate changed patterns through the existing generation helpers. Every count,
name and preflight check remains, followed by full hierarchy recomposition.
Mixed command batches, cold preparation and ungrouped assets use full regeneration.
Changes too small to affect represented f32 coordinates still receive the original
conversion and tolerance checks; classification does not round authored values.

For eligible binding changes, the existing binding implementation applies values
and synchronizes authored instances. An immutable `PreparedOutput` owns the validated
source meshes and pivots. Its replacement API accepts only complete socket maps
and ordinary instance definitions; callers cannot substitute arbitrary source meshes
under an existing proof. Socket metadata and every placement are checked again.

All ordinary prototypes and their ordered snap chains resolve again. The document
then rebuilds group definitions, group roots, ordered snap metadata and the complete
hierarchy. This route reuses source validation, not unchanged hierarchy subtrees.
The [group-pattern-only route](incremental-parameters.md) still supports affected-root
reuse when prototype bindings and pattern controls remain unchanged. Group-pattern,
prototype-pattern and binding parameter changes can be applied together; changed
bindings or prototype patterns select complete hierarchy recomposition. Bindings
retain their ordinary position after pattern expansion.

All topology, precision, resource, frame and placed-position checks retain their
existing policies. Source documents, mesh attributes and identities remain exact.
Socket metadata changes intentionally. A source-geometry parameter continues to
regenerate its source program through the full path.

During editing, only successful publication installs the refreshed preparation.
Subsequent parameter or direct group edits use its updated frames and sockets. Preview is private;
rejection is atomic. The cache remains current-only, absent from undo history and
native files. Undo/redo invalidate it. Native loading/replay fully validates, then
retains current grouped preparation for the first supported edit after load.
Ungrouped assets retain their full path. The
[deeper runtime guide](deep-runtime-performance.md) covers preparation lifetime,
indexed hierarchy/preview lookups and same-call assembly proof reuse.

## Reproduce the comparison

```sh
python3 scripts/benchmark_incremental_bindings.py \
  --baseline OLD --candidate NEW \
  --out artifacts/local/fresh-binding-benchmark --repeats 3
```

Both executables use the same baseline-created native inputs and unchanged policies.
The four-source hatch fixture has 60 grid modules plus a service module snapped to
a wall and a follower snapped to that service: 62 modules, 621 leaves, 745 hierarchy
nodes. Sequential edits move the wall socket, translate the seal prototype, and
rotate the plate prototype. The driver checks unchanged source meshes/attributes,
source identities, unrelated nodes, independent snap coordinates, exact complete
responses and native bytes. A later direct service move checks refreshed snap data,
then undo/redo and native reopening.

Warm medians use one warmup and three alternating paired samples in persistent CPU
reference sessions. Both binaries receive the same untimed preparation query after
reload. Timings include transport, execution and JSON decoding; setup, load,
inspection, hashing and recovery are outside warm timing. Load and first calls are
reported separately as individual observations. Build both binaries with the pinned
Rust toolchain, lockfile and identical release settings; this pass uses
`CARGO_PROFILE_RELEASE_LTO=off`.

The retained measurements and `cold_*` driver fields describe the recorded engine.
Current native loading retains validated grouped preparation, so a first call after
load is not necessarily cold. Historical measurements and driver fields remain
unchanged.

These are local CPU application-latency measurements, not GPU-kernel throughput,
peak-memory or general scaling claims. Placement work remains on the CPU even when
the source geometry was constructed with GPU execution.

## Recorded results

The recorded binding-only experiment predates prototype-pattern source reuse;
changed prototype-pattern controls used full regeneration in that experiment.

The accepted report (`benchmarks/mesh-incremental-bindings-2026-11-01.json`, archived)
contains raw samples and verification outcomes. The
evidence archive (`benchmarks/mesh-incremental-bindings-2026-11-01-evidence.tar.gz`, archived)
retains source snapshots, manifests, drivers, native inputs/outputs and logs,
excluding executables. Local Apple M5 Pro CPU medians:

| Edit | Warm operation | Before | After | Speedup |
| --- | --- | ---: | ---: | ---: |
| Socket | preview | 306.98 ms | 65.50 ms | 4.69× |
| Socket | apply | 255.00 ms | 5.16 ms | 49.38× |
| Translation | preview | 306.32 ms | 26.70 ms | 11.47× |
| Translation | apply | 268.50 ms | 6.02 ms | 44.63× |
| Rotation | preview | 300.05 ms | 31.82 ms | 9.43× |
| Rotation | apply | 257.86 ms | 3.97 ms | 64.95× |

The socket edit changes 25 hierarchy nodes and preserves 720. Translation and
rotation each change 62 prototype leaves and preserve 683 nodes. All source meshes,
attributes, identities and native source documents remain exact. Complete responses
and native bytes match the previous engine, including the final direct group move.

Unrelated workspace builds were active during measurement; process snapshots and
all samples are retained. Paired order alternates and policies/inputs match, but
these are contended-host observations rather than isolated performance estimates.
The socket preview samples in particular vary substantially. No task build, GPU
smoke or profiler ran concurrently with the timing run.

Cold behavior still uses full regeneration. Single observations, separate from
warm medians:

| Edit | Measurement | Before | After |
| --- | --- | ---: | ---: |
| Socket | Native load | 1758.9 ms | 1766.6 ms |
| Socket | Cold preview | 580.0 ms | 585.2 ms |
| Socket | Cold apply | 291.2 ms | 310.8 ms |
| Translation | Native load | 2094.7 ms | 2160.0 ms |
| Translation | Cold preview | 559.2 ms | 559.7 ms |
| Translation | Cold apply | 254.8 ms | 263.5 ms |
| Rotation | Native load | 2942.9 ms | 2856.7 ms |
| Rotation | Cold preview | 611.0 ms | 574.1 ms |
| Rotation | Cold apply | 286.0 ms | 272.8 ms |

## Verification and review

All 104 focused tests pass across 23 integration binaries, including 11 new tests.
The tests cover full-regeneration parity, immutable proof aliases, ordered source
and target socket chains, shared group copies, authored rotation bases, signed
zero and sub-f32 values, geometry/pattern/surface fallbacks, invalid inputs,
rejection atomicity and current-cache refresh after recovery and later edits.

A separate 22-request workflow passes on explicit CPU reference and actual Apple
M5 Pro / Metal. It checks analytic snap and rotation positions, private preview,
unchanged source geometry/identities, a subsequent direct group move, undo/redo and
native reopening. CPU/GPU observations match after normalizing only separately
created asset/document identities and backend fields.

Sol 6.1 agents implemented the model/document changes and regression tests; root
reviewed source changes, ran the checks and paired benchmark, and reviewed the
results. Production code remained frozen throughout validation. Scoped Rust
formatting, driver syntax and local documentation links pass. Full workspace tests
and Clippy were not run.
