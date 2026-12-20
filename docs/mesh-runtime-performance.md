# Mesh runtime performance

The follow-up [incremental placement pass](incremental-placement.md) reuses
current-document preparation for edits that only change group instances.

This explicitly requested pass resumes optimization. It removes repeated work
within an operation while retaining the existing geometry, precision, validation
and resource policies. It changes CPU preparation used by the engine; it does not
change WGSL kernels or establish a GPU throughput advantage.

## Implementation

Successful local-asset preview resolves two complete hierarchies instead of six.
The candidate hierarchy already validated during execution is reused for its flat
assembly, structured change paths and candidate inspection. The current hierarchy
is resolved once. Reuse ends with the operation; snapshots and history gain no
persistent caches or extra retained mesh copies.

GLB export reuses same-call validation of immutable assembly parts. Mesh export
prepares triangle groups and split normals once, then runs MikkTSpace separately
for each material in its original triangle order. Material seam behavior, UV
fallbacks and normal-map rejection remain unchanged. Every public export entry
point validates arbitrary caller-owned input. Staged groups without leaf instances
still reject export under the original flat-assembly contract.

Spatial-index and quality preparation consume the triangulation already produced
by topology validation. Exact triangle contact prepares each plane normal,
projection and endpoint sign once per pair, reusing them for the original ordered
witness checks. Arithmetic remains exact BigInt over the represented binary32 or
binary64 coordinates. Broadphase ordering, budgets and contact classifications are
unchanged. A test-only copy of the previous predicate is the differential oracle.

## Measurement policy

The old and new release binaries run sequentially in persistent explicit CPU
reference sessions. Each asset pair loads the same baseline-created native file.
The asset fixtures reuse the accepted hatch source geometry with 3, 31 and 61
modules (31, 311 and 611 leaves); private resize previews produce 43, 435 and 855
leaves. Export fixtures use the same 64 quads divided among 1, 8 and 32 materials.
Processing cases retain their existing targets, defaults and limits.

One warmup precedes five measured asset repetitions or three processing repetitions,
with alternating executable order. Setup, request encoding and hashing are outside
the timer; transport, execution and JSON decoding are included. Save/export include
file I/O. No build or profiler runs concurrently with accepted timings. Complete
responses, exported GLB/native bytes and source immutability are checked. These are
fixture-specific local latencies, not general asymptotic scaling measurements.

Reproduce with preserved baseline and candidate binaries and fresh output paths:

```sh
python3 scripts/benchmark_asset_runtime.py --baseline OLD --candidate NEW \
  --out artifacts/local/fresh-runtime --repeats 5
python3 scripts/benchmark_mesh_processing.py --binary NEW --compare OLD \
  --out artifacts/local/fresh-processing --repeats 3
```

Build both revisions with the same pinned toolchain, lockfile and release settings.
This pass uses `CARGO_PROFILE_RELEASE_LTO=off`. Preserve recorded reports; never
rerun drivers into their evidence directories.

## Recorded measurements

The accepted report (`benchmarks/mesh-runtime-performance-2026-11-01.json`, archived) retains
every raw sample, request/result hash, binary hash and check outcome. The
compressed evidence (`benchmarks/mesh-runtime-performance-2026-11-01-evidence.tar.gz`, archived)
contains the before/after source files, fixtures, exported/native files, test logs,
profiling sample and benchmark drivers. No executables are retained in the archive.

These Apple M5 Pro CPU medians compare the combined patch against the immediately
preceding engine binary; individual change contributions were not isolated.

| Asset workload | Before | After | Speedup |
| --- | ---: | ---: | ---: |
| 3 modules: preview | 5037.5 ms | 1550.4 ms | 3.25× |
| 31 modules: preview | 4974.2 ms | 1554.5 ms | 3.20× |
| 61 modules: preview | 5260.1 ms | 1630.6 ms | 3.23× |
| 61 modules: export | 1208.5 ms | 446.1 ms | 2.71× |
| 1 materials: export (64 quads) | 89.3 ms | 32.1 ms | 2.79× |
| 8 materials: export (64 quads) | 345.2 ms | 27.0 ms | 12.77× |
| 32 materials: export (64 quads) | 1239.0 ms | 29.8 ms | 41.55× |

| Processing workload | Before | After | Speedup |
| --- | ---: | ---: | ---: |
| Quality, 16 × 16 grid | 17.9 ms | 12.0 ms | 1.49× |
| Quality, 40 × 40 grid | 119.4 ms | 77.1 ms | 1.55× |
| QEM, 80 → 72 triangles | 36.9 ms | 20.4 ms | 1.81× |
| QEM, 320 → 312 triangles | 125.5 ms | 69.0 ms | 1.82× |
| Quad-aware, 128 → 120 triangles | 67.0 ms | 49.1 ms | 1.37× |
| Quad-aware, 512 → 504 triangles | 312.0 ms | 234.8 ms | 1.33× |
| Remesh, 32 source triangles | 137.2 ms | 87.7 ms | 1.56× |
| Remesh, 128 source triangles | 521.7 ms | 369.4 ms | 1.41× |
| QEM, three independent levels | 301.4 ms | 188.4 ms | 1.60× |
| Quad-aware, three independent levels | 627.2 ms | 488.4 ms | 1.28× |

Complete responses match for all 21 asset operation cases and 10 processing cases.
GLB and native bytes match; private previews leave the original checkpoint exact.
LOD reports, meshes and attributes match, as do materialized remesh outputs. The
candidate reopens the baseline-created remesh checkpoint with exact mesh equality.
The few-millisecond plain asset inspector does not show a consistent improvement
(0.87×–1.56× across these fixtures); all samples remain in the report.

A separate sampled baseline remesh profile identifies exact contact validation in
hot stacks. It is exploratory evidence and was not recorded during accepted timing.
The speedups above do not depend on dropping validation or lowering quality targets.

## Verification scope

The final candidate passes 157 focused integration tests and 12 spatial unit tests.
The latter include the old-predicate oracle, shared-vertex contact certificates,
precise targets and binary64 subnormal gaps. Export regressions cover independent
material tangent domains, mirrored UVs, degenerate UV fallback, invalid public
assembly inputs and staged group-only export rejection. Preview candidate inspection
is compared in full with inspection after publication.

A 22-request smoke passes separately on explicit CPU reference and actual
Apple M5 Pro / Metal, with exact final mesh agreement. It checks discovery, replay,
stale revisions, private preview/discard, undo/redo and native reopening. This is
correctness coverage, not a GPU timing result. Full workspace tests and Clippy were
not run.

The combined library-test build could not compile `mesh-document` tests because
19 `json!` references lack a macro import in an unchanged pre-existing native test
file. The newly built model test executable ran the 12 selected spatial tests
directly; that successful focused run does not claim the document library suite
passes. Scoped rustfmt checks pass with existing module ordering preserved; the
default ordering check flags pre-existing module placement in `mesh-model/lib.rs`.

Review found and corrected the group-only export rejection before the final build;
the interrupted initial build log is retained. An exploratory baseline probe also
needed a corrected `set_material` request envelope. Its failure and correction are
retained separately from the completed paired timings. No precision, geometry,
policy or resource guard was relaxed to obtain a pass.
