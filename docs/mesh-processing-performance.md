# Mesh-processing performance

The subsequent [mesh runtime pass](mesh-runtime-performance.md) measures exact
contact-plane and triangulation reuse alongside preview and export improvements.

For deeper reductions on curved and hard-surface game assets, see the
[bounded LOD diagnostic](deep-lod-assets.md). It records target reachability and
sampled quality alongside latency, without claiming an additional speedup.

Remeshing prepares the explicitly selected immutable reference once per operation
and reuses its triangulation, normals and spatial index. Projection and placement
audits share one hit query. The moving candidate
still passes its existing topology, orientation, precision and intersection guards.
Caches never cross operations or document revisions. Requests, output fields,
native capabilities and quality policies are unchanged.

## Remeshing measurements

The accepted report (`benchmarks/mesh-remesh-reference-reuse-2026-10-31.json`, archived)
records the final executable hashes, all samples, exact semantic hashes, native
replay and verification. Measurements are local Apple M5 Pro CPU JSONL latency;
GPU kernel speed was not measured.

| Triangulated source | Before median | After median | Speedup |
| --- | ---: | ---: | ---: |
| 4 × 4 grid | 1.677 s | 141.4 ms | 11.86× |
| 8 × 8 grid | 25.137 s | 686.4 ms | 36.62× |

The grids contain 32 and 128 source triangles respectively. Both use one iteration,
four topology edits at most, relaxation 0.2, flips enabled and frozen-reference
curvature sizing. Each old/new pair receives identical source geometry, parameters,
reference data and resource bounds. Complete report hashes and materialized mesh
hashes match exactly. These fixture results do not establish a universal speedup.

Each binary runs in a persistent explicit-reference session. One warmup precedes
three measured repetitions per fixture; old/new execution order alternates.
Startup, fixture creation and request encoding are excluded. Transport, engine
execution and response decoding are included. All raw timings remain in the report;
local scheduling and system load affect latency.

## Earlier experiments and verification

A separate exploratory run (`benchmarks/mesh-processing-exploration-2026-10-31.json`, archived)
measured prepared nearest-triangle data and allocation/adjacency changes in QEM and
quad-aware reduction. Their end-to-end gains were inconsistent, so those changes
were reverted. That pass left those implementations unchanged; the subsequent
reduction pass below targets the measured validation cost.

Validation passed 46 focused model tests and one reference CLI integration test.
The final executable reopens an old-executable remesh checkpoint and reconstructs
the identical mesh. A separate two-triangle workflow produces exact reference/Metal
mesh agreement. Full workspace tests and strict workspace Clippy were not run.

## Reduction contact reuse

Stage profiling of the QEM sphere and quad-aware grid found candidate validation
accounted for roughly 60–69% of model time. Scoring and candidate construction were
small; source setup accounted for much of the remainder. Instrumented stage times
are diagnostic evidence, separate from paired executable latency measurements.

The first contact-reuse pass made QEM and quad-aware reduction retain a private
contact certificate from the last accepted candidate. It records physical triangles by face ID and per-face triangle
ordinal, with ordered vertex IDs and exact f32 coordinate bits. A pair of unchanged
triangles has the same exact contact result as on the previously validated surface.
An empty certificate proves nothing; this pass started with one, so its first
candidate received full checks. The preparation pass below seeds it from validated
source geometry instead.

Every candidate still constructs the complete spatial index and passes all existing
attribute, topology, precision and resource checks. Every overlapping pair still
counts toward the same broadphase budget in the same traversal order. Changed pairs
use the original exact predicate; diagnostic ordering and caps remain unchanged.
The certificate advances only after orientation and triangle-count acceptance.
It is local to one reduction call, and neither scoring nor collapse order changes.
The public full validator and legacy midpoint reduction remain unchanged.

The accepted reduction report (`benchmarks/mesh-reduction-contact-reuse-2026-10-31.json`, archived)
retains source/binary hashes, raw stage and latency samples, full-result hashes and
verification commands. Apple M5 Pro CPU JSONL medians were:

| Workload | Before | After | Speedup |
| --- | ---: | ---: | ---: |
| QEM sphere, 320 → 312 triangles | 443.5 ms | 246.2 ms | 1.80× |
| Quad-aware grid, 512 → 504 triangles | 938.5 ms | 522.8 ms | 1.80× |

Each case uses one warmup and three alternating paired repetitions with identical
inputs, defaults and limits. Both perform four accepted collapses. Complete LOD
meshes, corner attributes, reports and attempt counts match exactly, and the source
mesh remains unchanged. These are bounded workload results, not a general scaling
or GPU-kernel claim. Initial source setup remains a substantial cost.

All 18 focused CPU tests passed: four certificate parity tests, seven LOD tests,
six spatial tests and one read-only CLI workflow. The parity tests compare exact
rejection diagnostics for changed coordinates, vertex IDs and quad diagonals, plus
attribute/topology rejection and failed-candidate isolation. Formatting and driver
syntax checks passed. Full workspace tests, GPU checks and native replay were not
run for this CPU-only read-only derivation change.

## Shared reduction preparation

QEM and quad-aware reduction now call shared source-preparation helpers directly,
instead of invoking the legacy midpoint simplifier with an unreachable target.
Full source validation creates a contact certificate. The triangular copy then
receives all structural and resource checks, while exact physical triangles can
reuse the source's contact results despite receiving new face IDs. Matching
consumes identities one-for-one, so a duplicate cannot inherit the same proof
twice. The complete broadphase traversal and pair budget remain unchanged.

The appropriate source or triangular-copy certificate seeds the first collapse.
The initial triangle count comes from the fully validated triangular copy instead
of triangulating again. Collapse scoring, ordering, attempts, error bounds and
attribute transfer remain unchanged. Preparation is local to each reduction call;
LOD targets still reduce independently from the immutable source.

The triangular copy is retained even in quad-aware mode: its face/edge allocation,
ID-exhaustion and validation failures are observable behavior. Dropping that work
would change rejection semantics. Legacy midpoint reduction uses the extracted
parameter/copy helpers but retains its full validation and reduction algorithm.

The accepted preparation report (`benchmarks/mesh-reduction-source-preparation-2026-10-31.json`, archived)
compares against the already optimized contact-reuse executable, remeasured in this
run. Apple M5 Pro CPU JSONL medians were:

| Workload | Before | After | Additional speedup |
| --- | ---: | ---: | ---: |
| QEM sphere, 320 → 312 triangles | 300.1 ms | 136.9 ms | 2.19× |
| Quad-aware grid, 512 → 504 triangles | 609.4 ms | 253.7 ms | 2.40× |

The same source geometry, requests, policies and limits were used with one warmup
and three alternating paired repetitions. Complete LOD geometry, attributes,
reports and attempt counts match exactly, and source meshes remain unchanged.
These results apply to these two bounded CPU workloads. Compare timings within
each paired run; historical absolute times come from separate runs.

All 35 focused CPU tests passed: six contact-certificate tests, ten LOD tests,
six spatial tests, twelve model game-asset tests and one read-only CLI workflow.
The three new preparation regressions also passed against the pre-change model
before rebuilding. They cover validation/ID-exhaustion ordering, folded quads with
corner fields and metadata, and holed-profile triangulation. Full workspace tests,
GPU checks and native replay were not run; no public API or native format changed.

## LOD-chain preparation reuse

QEM and quad-aware chains now prepare their immutable source geometry, contact
certificate, quadrics, source samples and triangle count once per chain call.
Each level receives an owned copy of that baseline and starts fresh collapse
counters and quad-ordering state. Levels remain independent reductions of the
original source, with their existing per-level work budgets and quality limits.
No preparation is retained across API calls or document revisions.

Single-level requests consume preparation directly. A multi-level chain clones the
baseline for preceding levels and consumes it for the final level. Midpoint chains
retain their existing route. Validation order, including later zero targets and
source-copy ID exhaustion, remains unchanged.

The accepted chain report (`benchmarks/mesh-lod-chain-reuse-2026-10-31.json`, archived)
compares the same multi-level requests against the source-preparation executable.
Apple M5 Pro CPU JSONL medians for a complete three-level chain were:

| Workload | Before | After | Speedup |
| --- | ---: | ---: | ---: |
| QEM, 320 source triangles → 312 / 304 / 296 | 504.2 ms | 345.7 ms | 1.46× |
| Quad-aware, 512 source triangles → 504 / 496 / 488 | 1139.7 ms | 726.8 ms | 1.57× |

Each case uses one warmup and three alternating paired repetitions. All levels'
complete meshes, attributes, reports and counters match exactly; source meshes
remain unchanged. These bounded, shallow three-level workloads do not establish
performance for deep reductions, other assets or GPU execution. Raw samples and
per-level evidence remain in the report; local load affects absolute latency.

All 26 focused CPU tests passed: six contact-certificate tests, thirteen LOD tests,
six spatial tests and one read-only CLI workflow. The three new chain regressions
also passed against the pre-change model. They compare complete attributed chains
with independent standalone levels, check output/source isolation and preserve
validation/rejection order. Formatting and driver syntax/mock checks passed.
Full workspace tests, GPU checks and native replay were not run for this pass.

## Reproduce

Preserve the old executable before rebuilding, reuse the workspace target directory,
and write each run to a fresh ignored directory. The standard-library driver
rejects existing output directories and fails on semantic or mesh hash differences:

```sh
python3 scripts/benchmark_mesh_processing.py \
  --binary /path/to/new/mesh-cli --compare /path/to/old/mesh-cli \
  --out artifacts/local/fresh-remesh-perf --case remesh_4 --case remesh_8
```

Omit `--case` to explore all eight quality, reduction and remesh fixtures. This can
be considerably slower on the old executable. Benchmark executables and disposable
logs belong under `artifacts/local/`; retained reports above are small JSON files.

For the reduction comparison, select only its two fixtures:

```sh
python3 scripts/benchmark_mesh_processing.py \
  --binary /path/to/new/mesh-cli --compare /path/to/old/mesh-cli \
  --out artifacts/local/fresh-reduction-perf --case qem_2 --case quad_aware_16
```

Reduction runs retain complete LOD JSON locally, separate mesh/report/attribute
hashes, and a source-immutability check outside the timing interval.

Three-level chain cases are opt-in; the default eight cases remain unchanged:

```sh
python3 scripts/benchmark_mesh_processing.py \
  --binary /path/to/new/mesh-cli --compare /path/to/old/mesh-cli \
  --out artifacts/local/fresh-lod-chain-perf \
  --case qem_chain_2 --case quad_aware_chain_16
```
