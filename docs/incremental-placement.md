# Incremental subassembly placement

Local assets reuse validated preparation when a batch contains only
`set_group_instances`. This is a bounded first increment of dependency-based
regeneration: it covers moving reusable modules and their dependent socket snaps.
Geometry edits, group definitions and pattern-definition changes still take the
complete regeneration path. The follow-up [parameter path](incremental-parameters.md)
also reuses preparation when only group-pattern consumer values change.
[Instance/socket parameter updates](incremental-bindings.md) reuse immutable source
meshes in warm grouped assets, revalidating placements and rebuilding the entire
hierarchy rather than reusing unchanged subtrees.
[Prototype-pattern parameter updates](incremental-patterns.md) cover linear, grid,
radial, path, closed-path and surface patterns in warm grouped parameter-only
batches. They retain the original count, name and preflight checks, regenerate
changed pattern frames and recompose the entire dependent hierarchy.

Use the existing revision-guarded `asset_preview` and `asset_apply` envelopes.
There is no new command, native capability or opt-in setting. A preview remains
private advice; apply repeats the request against the current published revision.
The [subassembly guide](subassemblies.md) describes placement and structured paths.

## What is reused

A current-document preparation holds immutable validated prototype meshes, group
definitions and the current resolved hierarchy. A placement-only batch cannot
change their source dependencies. Pure placement already preserved source programs;
this path additionally skips repeated source validation, surface attachment sampling
and prototype pattern evaluation. Every authored root placement still
resolves in order: moving a socket target also updates its transitive snap chain.

The model re-expands changed root subtrees. A subtree can reuse its previous nodes
and placed-geometry checks only when root path, source, frame and tolerance are
unchanged against the same immutable prepared sources. Floating values compare by
bits, preserving signed zero. Changing root count/order/path/source selects a full
hierarchy expansion over those prepared sources. Group topology, root/leaf/node
budgets and hierarchy correspondence checks remain enforced.

Changed placements retain the existing f64 composition, checked f32 conversion,
frame, socket and transformed-position guards. Public APIs that accept arbitrary
outputs still validate them fully. Empty staging and export rejection contracts
remain unchanged. This does not add assembly collision or mechanical-fit checking.

## Lifetime and cost boundaries

The preparation belongs only to the current `AssetDocument`, not its history
snapshots. A successful edit replaces it; undo/redo clear it. Rejected edits and
private candidates cannot replace the published preparation. Native loading and
replay keep their full untrusted-state checks, then retain the validated current
grouped preparation. This cache is not serialized.
Source and group changes use complete preparation before another placement-only
edit may reuse it. Supported [parameter edits](incremental-parameters.md), including
[instance/socket bindings](incremental-bindings.md) and
[prototype-pattern controls](incremental-patterns.md), refresh the current
preparation through their own guarded paths. Changed source or surface-socket
consumers, mixed batches, cold preparation and ungrouped assets retain full
regeneration.

The first supported placement edit after native load can reuse current preparation
without a preceding inspection. Undo/redo still clear it; a later hierarchy
inspection or successful grouped edit can prepare it again. Ungrouped assets do not
retain this cache. The [deeper runtime guide](deep-runtime-performance.md) covers
native-load retention, indexed hierarchy/preview lookups, normalized JSON value
moves and reuse of the immutable assembly proof from the same full resolution call.

This is not constant-time editing: output cloning, hierarchy scans and complete
JSON reports still scale with the result. The current prepared base and flattened
output each own a derived source-mesh copy under existing `Output` types. Their
lifetime is bounded to the current preparation and temporary candidates; they are
not retained once per undo record. Live RSS observations are not peak-memory or
allocation measurements.

## Reproduce

```sh
python3 scripts/benchmark_incremental_placement.py \
  --baseline OLD --candidate NEW \
  --out artifacts/local/fresh-incremental-placement --repeats 3
```

The driver uses shared baseline-created native files for 3 and 61 hatch modules.
It moves only the service module: all four source documents/meshes/attributes and
all unrelated hierarchy nodes must remain exact. Full responses and native bytes
are compared between executables. Eight subsequent moves check source preservation,
undo/redo and reopening; live process RSS is recorded separately. Warm apply samples
include an identical untimed hierarchy inspection for both executables after reload.
Cold apply and preview precede any such inspection and have separate measurements.

The retained measurements and `cold_*` driver fields describe the recorded engine.
Current native loading retains validated grouped preparation, so a first call after
load is not necessarily cold. Historical measurements and driver fields remain
unchanged.

Build both executables with the pinned toolchain, lockfile and identical release
settings. This pass uses `CARGO_PROFILE_RELEASE_LTO=off`. Timings cover explicit CPU
reference execution and JSONL transport/decoding, not GPU-kernel throughput.

## Recorded results

The accepted report (`benchmarks/mesh-incremental-placement-2026-11-01.json`, archived)
retains all timings, exact hashes and verification scope. The
evidence archive (`benchmarks/mesh-incremental-placement-2026-11-01-evidence.tar.gz`, archived)
contains before/after source, driver snapshots, native inputs/outputs and logs.
Executables are identified by hash but excluded from the retained archive.

Apple M5 Pro CPU reference medians, one warmup and three alternating paired samples:

| Assembly | Operation | Before | After | Speedup |
| --- | --- | ---: | ---: | ---: |
| 3 modules / 31 leaves | Warm preview | 863.51 ms | 5.99 ms | 144.21× |
| 3 modules / 31 leaves | Warm apply | 431.09 ms | 0.71 ms | 609.60× |
| 61 modules / 611 leaves | Warm preview | 859.06 ms | 28.81 ms | 29.82× |
| 61 modules / 611 leaves | Warm apply | 408.23 ms | 2.37 ms | 171.99× |

The 61-module case changes 12 hierarchy nodes in the service module and preserves
721 unrelated nodes exactly. All four source documents, meshes, corner attributes
and source identities remain unchanged. Complete preview/apply responses and native
bytes match the previous engine. Both fixtures pass nine committed moves, source
preservation, undo/redo and reopening with byte-identical native histories.

Recorded first-call costs were substantial. These are single observations, not medians:

| Assembly | Measurement | Before | After |
| --- | --- | ---: | ---: |
| 3 modules | Native load | 2335.9 ms | 2019.6 ms |
| 3 modules | Cold apply | 457.4 ms | 323.2 ms |
| 3 modules | Cold preview | 837.0 ms | 633.2 ms |
| 61 modules | Native load | 2244.7 ms | 1994.1 ms |
| 61 modules | Cold apply | 446.8 ms | 313.4 ms |
| 61 modules | Cold preview | 884.4 ms | 669.2 ms |

Warm results therefore describe reuse in an ongoing session, not an entire
load-edit-save cycle. Native save/replay and fixture setup are outside warm timings.
No source precision, tolerance or validation policy changed.

For the 61-module process, candidate RSS was 32,384 KiB after the first edit and
35,792 KiB after nine edits; baseline observations were 69,280 and 68,464 KiB.
These include allocator and ordinary history effects and do not establish a
peak-memory reduction or zero memory growth. Cache lifetime is enforced structurally
by storing the preparation only on the current document, not on history snapshots.

## Verification

All 98 focused integration tests and the two formerly uncompilable native unit
tests pass. The build fix adds the missing `serde_json::json` import; both affected
capability-guard tests now compile and run. Seven new model tests and five new
document tests cover exact full-regeneration parity, source identity, transitive
snaps, structural fallback, source/socket/group invalidation, precision, signed zero,
rejection atomicity, immutable proofs and staged empty-group export rejection.

A separate 17-request workflow passes on CPU reference and actual Apple M5 Pro /
Metal with exact hierarchy agreement. It constructs a box source, moves a group
and its dependent snap, preserves the source, and checks private preview, undo/redo
and native reopening. Group placement remains CPU work; this verifies the workflow
with GPU-constructed source geometry, not new GPU placement computation.

Changed-code formatting passes with existing module ordering preserved. Source
hashes remained frozen throughout testing and benchmarking. Full workspace tests
and Clippy were not run. The initial baseline-only probe passed; the final driver
adds separately measured cold calls and stricter complete-result hashing.
