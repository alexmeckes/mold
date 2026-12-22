# Whole-surface brush scoring benchmark

This report records the original schema 1/2 experiment. The current runner also supports the [reuse and device profiling controls](reuse-profiling-benchmark.md); their results and changed defaults are documented separately.

`mesh-surface` is a separate benchmark; legacy `mesh-winner` and its raw reports remain unchanged. Defaults are grids 16,64,128,256; branches 1,8,32,128; five measured trials and one retained warmup; patch size 64; seed 17; brush scoring and changed-region validation. Conditions are serial CPU prepared overlays, parallel CPU prepared overlays, and GPU shared indexed resident batches. `--score latest|brush|both` adds the cheap latest-vertex control in the same executable; `both` shuffles all six condition/score pairs within each trial. `--validator changed-region|optimized` selects the same final winner validator for all conditions. Existing bounded grid/branch/trial/patch-size/seed/output and `--timing normal|separated` flags apply.

Example: `cargo run --release -p mesh-prototype --bin mesh-surface -- --score both --validator changed-region --output surface-normal.json`. A focused repeat can use `--grids 64,256 --branches 1,128 --trials 10 --warmup 2`. Use a distinct file for a separated diagnostic and avoid concurrent performance jobs.

Candidates use distinct surface edges spread by a coprime face-index stride of 7919, then a dependent second split. First split parameters are distinct exact dyadics `(branch_index+1)/256`; second parameters are 1/2. Schema 2 defaults to `--target offset`: the independently calculated middle anchor plus the exact dyadic offset `[grid/32,-3*grid/64,grid/64]`. Its nonzero out-of-plane component prevents a trivial target-equals-anchor zero-score shortcut. `--target centered` preserves the original centered control. The independent materialized oracle streams every candidate and independently selects each policy's winner; latest and brush may select different candidates. It records each objective, runner-up score and winner margin. The original schema 1 matrix is a centered diagnostic/control artifact.

Brush scoring fits a radial field centered at the candidate's latest appended vertex (anchor) to a field centered at target. For every current triangle, compute its f32 centroid `((p0+p1)+p2)*(1/3)`, radial weight `1/(1+inverse_radius_squared*distance_squared(centroid,center))`, then square the difference between anchor and target weights. The objective is the mean over all current faces. Radius scales with grid dimensions: `inverse_radius_squared=16/(grid*grid)`. The global anchor changes the contribution of unchanged triangles, so their objective cannot be removed as an invariant cached sum.

CPU and GPU retain immutable base centroids. Target weights are computed once per batch inside the timed winner operation; current/changed faces use the actual generated coordinates. Each CPU worker evaluates sparse overlays without materializing loser meshes, retaining only its current best overlay. GPU scores actual resident candidate geometry, uses 64-leaf zero-padded lower-plus-upper reduction trees (strides 32,16,8,4,2,1), then sums tile partials in ascending order and divides by actual face count. The CPU follows the same reduction order. The independent materialized face-oriented oracle implements this arithmetic without production scoring helpers. It reports all candidate scores outside timing. Selected index and complete winner geometry must match exactly. Score error must be finite and at most `1e-7 + 1e-5*abs(expected_score)`; actual error, tolerance and margin are reported. No arbitrary margin threshold excludes a fixture; exact winner mismatch still fails even within score tolerance. A one-candidate fixture has no runner-up/margin. Numeric agreement is limited to the tested adapter/domain; separate scoring tests exercise nonzero objectives and independent f64 arithmetic agreement.

Failed/empty/nonfinite-score candidates are ineligible; lower original index breaks ties. Nonfinite centroid, squared-distance or radial-denominator intermediates also exclude a candidate instead of silently saturating its field to zero. Only the selected winner is materialized/read back and validated once, without next-best fallback if rejected. All conditions use the same selected validator. GPU still downloads the whole selected output, with constant 16-byte selection metadata and a geometry budget independent of branch count. Changed-region discovery still scans O(N) output and checks complete affected neighborhoods; unsupported shapes fall back to a full validator. Exact original split/reference validation remains the independent oracle.

Totals include candidate construction, target-field preparation, candidate operations/scoring/selection, selected materialization/readback and final validation. Immutable centroid/incidence/validation cache setup and oracle calculation remain outside totals and are separately reported. Cold setup includes retained scoring caches even for cheap-score controls. Host cache estimates are logical payload, excluding container/allocator/peak memory; GPU centroid bytes are already included in base bytes, and scoring work bytes in work/peak buffers. GPU stage times are synchronized host wall times; score-selection includes its resident-compute subfield. Separated timing adds a diagnostic assembly fence and can change scheduling. No shader-only throughput claim follows.

Warmups, failures, unique iteration IDs, source fingerprints, adapter limits, actual scoring modes, validation categories, buffer/readback costs and condition eligibility remain in the report. Any unexpected failure causes nonzero exit after output is written. Summary p50 uses the existing nearest-rank/lower-middle convention. `--cpu-workers` defaults to available hardware parallelism; actual parallel workers are bounded by branch count and reported from the CPU implementation. Parallel CPU prepares target weights once, partitions branches between workers, and spawns/joins scoped threads inside the measured batch (one worker uses the serial path). Branch build and surface scoring durations are aggregate worker milliseconds, so they must not be added or compared directly against wall-time envelopes. CPU final materialization/validation is performed once after global selection. This is a parallel CPU comparison with explicit thread lifecycle costs; a persistent pool could improve it. GPU hardware execution count is unmeasured. Record desktop contention and variability alongside any conclusions.

## Implementation and review

`ScorePolicy::BrushField` is opt-in; existing winner APIs retain latest-vertex distance scoring. Both CPU implementations share cached centroids and a forward merge of sparse changed-face overrides. The target field is prepared once per timed batch, not once per candidate. Parallel workers reduce their local best candidates by score and original index, then the caller materializes and validates only the global winner.

The GPU prepares target weights, scores face tiles, sums partials independently per branch, and finally selects the best branch. Review replaced a serial loop over all branch partials with parallel per-branch sums. A second review moved immutable branch metadata and anchor loads to one lane per workgroup and replaced per-face changed-ID scans with two 32-bit dirty-face masks. All lanes reach the added barrier, including failed/empty branches. Mask tests cover both halves and adjacent tiles. The floating-point expression order remains the same; workgroup storage can still affect compiler rounding/contraction. A centered control produced a residual around 1.1e-17 after this change, so tests use a small score tolerance while retaining exact winner and geometry checks. There is no claim of bitwise scoring portability.

Parent review also replaced the primary centered fixture: if a candidate anchor exactly equals the target, zero is an obvious lower bound and a full-surface score is unnecessary to establish that match. The offset fixture avoids that shortcut. It remains a specific synthetic brush-placement objective on grid meshes, not a general mesh-quality objective or an implemented brush deformation operation. Uniform face weighting is tessellation-dependent; this is not an area integral. Branch-and-bound scoring, analytic bounds, specialized CPU SIMD tuning and persistent worker pools are not benchmarked.

All 70 workspace tests pass on Metal, along with formatting and strict Clippy. Added coverage includes CPU serial/parallel agreement, ties and no-winner behavior, overflowed intermediates and prepared centroids, rounded-degenerate winner rejection, changed-face masks across tile boundaries, nonzero GPU scores and an independent f64 objective audit on a curved mesh. The audit checks every candidate separately as well as the selected winner, so a zero-score-only implementation would fail.

## Measurements on Apple M5 Pro / Metal

Release build, Rust 1.98.1, wgpu 30.0.1, 18 available CPU cores/threads. All conditions use changed-region validation, the same target and scoring arithmetic, and a complete host winner mesh. No tests, builds or other agent performance jobs overlapped the benchmark runs. This is an ordinary desktop measurement; GPU latency varies considerably.

The retained centered schema 1 matrix (`benchmarks/surface-m5-pro-matrix.json`, archived) has 576 successful attempts. It predates the shared-metadata shader change and is a diagnostic control, not the primary scaling evidence: its exact target match admits a shortcut. Do not attribute differences between that report and the following reports solely to the shader change.

The primary offset matrix (`benchmarks/surface-m5-pro-offset-matrix.json`, archived) covers 512–131,072 faces, 1–128 candidates, both score policies and all three backends, with five measured trials and one warmup: **576 accepted attempts, no failures**. The offset repeat (`benchmarks/surface-m5-pro-offset-repeat.json`, archived) covers 32,768 and 131,072 faces across all four batch sizes, ten measured trials and two warmups: **576 accepted attempts, no failures**. Selected brush-score p50 totals:

| Faces | Candidates | Matrix CPU 1 | Matrix CPU parallel | Matrix GPU | Repeat CPU 1 | Repeat CPU parallel | Repeat GPU |
|---|---:|---:|---:|---:|---:|---:|---:|
| 32,768 | 1 | 0.189 | 0.175 | 2.613 | 0.155 | 0.155 | 1.279 |
| 32,768 | 8 | 0.613 | 0.341 | 2.873 | 0.590 | 0.336 | 1.179 |
| 32,768 | 32 | 2.125 | 0.563 | 1.834 | 2.091 | 0.552 | 1.812 |
| 32,768 | 128 | 8.223 | 1.317 | 2.754 | 8.094 | 1.305 | 2.724 |
| 131,072 | 1 | 0.998 | 0.927 | 2.897 | 0.931 | 0.913 | 3.543 |
| 131,072 | 8 | 2.676 | 1.355 | 3.600 | 2.644 | 1.265 | 3.877 |
| 131,072 | 32 | 8.724 | 2.116 | 6.904 | 8.735 | 2.025 | 5.255 |
| 131,072 | 128 | 33.990 | 4.622 | 6.350 | 34.407 | 4.610 | 7.236 |

All times are milliseconds. Parallel CPU uses `min(candidates, 18)` workers, with no thread creation for the one-worker case. Small workloads favor serial CPU because thread and device overhead dominate. The matrix's 8,192-face / 128-candidate case is 2.173 ms CPU serial, 0.582 ms CPU parallel and 3.258 ms GPU.

For 131,072 faces / 128 candidates in the repeat:

| Backend | Total p50 | Total p95 |
|---|---:|---:|
| CPU, 1 worker | 34.407 | 34.725 |
| CPU, 18 workers | 4.610 | 5.182 |
| GPU, indexed shared candidates | 7.236 | 11.948 |

GPU is **4.75× faster than serial CPU** here, but **57.0% slower than parallel CPU**. The primary matrix gives the same ordering, with GPU 37.4% slower than parallel CPU. At 32,768 faces / 128 candidates, the repeat GPU is 2.97× faster than serial CPU but 2.09× the parallel CPU latency. Thus larger global work produces a genuine advantage over one CPU thread, while neither run demonstrates an end-to-end advantage over the tested parallel CPU implementation.

The numeric comparisons are not driven by a zero-score winner. In the matrix, every brush winner has a positive expected score; maximum brush-score error is 4.66e-10 against the materialized f32 oracle, and the smallest brush winner margin is 6.15e-5. Exact winner indices and geometry match. At 131,072 faces / 32 candidates, the latest-distance policy chooses candidate 31 while brush-field fitting chooses candidate 16, demonstrating that the measured objective is not just a renamed nearest-anchor query. One latest-distance fixture has an exact tie, resolved by original index as specified.

### Where the time goes

At 131,072 faces / 128 candidates, normal-repeat p50 stage measurements are:

| Backend / phase | Milliseconds |
|---|---:|
| CPU serial target-field preparation | 0.051 |
| CPU serial candidate operations/scoring/selection, inclusive | 33.534 |
| CPU serial surface scoring only | 33.362 |
| CPU parallel target-field preparation | 0.050 |
| CPU parallel candidate operations/scoring/selection, inclusive wall time | 3.858 |
| GPU candidate operations/target/scoring/selection/synchronization, inclusive | 5.196 |
| GPU assembly submission | 0.070 |
| GPU readback, including pending assembly in normal timing | 1.276 |
| GPU decoding | 0.410 |
| GPU changed-region validation | 0.203 |

The CPU serial scoring and target rows are included in its candidate total, and the parallel target row is included in its total; do not add them twice. Parallel surface-scoring worker time sums to 42.045 ms but is **not elapsed time**. GPU candidate timing also includes allocations, queue work and synchronization; it is not shader-only scoring time. Separate medians need not sum to the median total. The same repeat's cheap latest-distance GPU candidate stage is 1.599 ms, but subtraction of independent medians is not a device timing measurement.

Both scoring and publication matter: even before output materialization, the measured GPU candidate stage exceeds parallel CPU in this repeat. Removing readback alone is therefore not evidence that GPU will beat an equally resident CPU implementation.

The final separated diagnostic (`benchmarks/surface-m5-pro-offset-separated.json`, archived) uses the same source, target, 131,072-face base and 128 candidates, with ten measured trials and two warmups. All 36 attempts pass. It adds a completion fence between assembly and readback:

| GPU phase | p50 milliseconds |
|---|---:|
| Candidate operations/target/scoring/selection, inclusive | 4.011 |
| Assembly submission | 0.061 |
| Assembly completion wait | 0.567 |
| Geometry readback after assembly fence | 1.089 |
| Mesh decoding | 0.389 |
| Changed-region validation | 0.201 |

Diagnostic total p50/p95 is 6.610/12.193 ms GPU, 4.473/5.344 ms parallel CPU and 34.102/34.738 ms serial CPU. Separate medians do not add to the total median. The extra fence changes scheduling, so the normal repeat remains the primary latency result; the diagnostic distinguishes publication costs without treating a readback timer as pure transfer bandwidth.

### Reproduction and report audit

Run sequentially after `cargo build --release -p mesh-prototype --bin mesh-surface`:

```sh
target/release/mesh-surface --score both --target offset --trials 5 --warmup 1 --cpu-workers 18 --output benchmarks/surface-m5-pro-offset-matrix.json
target/release/mesh-surface --grids 128,256 --branches 1,8,32,128 --score both --target offset --trials 10 --warmup 2 --cpu-workers 18 --output benchmarks/surface-m5-pro-offset-repeat.json
target/release/mesh-surface --grids 256 --branches 128 --score brush --target offset --trials 10 --warmup 2 --cpu-workers 18 --timing separated --output benchmarks/surface-m5-pro-offset-separated.json
```

Choose new output paths to preserve the checked-in evidence. The final report audit covers **1,188 accepted attempts, including retained warmups, with zero failures** across the three offset reports. All ten source fingerprints match the final implementation. Condition groups, per-policy oracle winners, score errors and margins, actual CPU worker counts, timing envelopes, scoring scratch/dispatch capacities, readback sizes and cache accounting agree with their contracts. Every attempt materializes and validates one winner with changed-region validation and no full fallback. Every brush winner has a positive expected score. The largest brush-score error across these reports is 4.66e-10.

### Memory, setup and limits

At the largest case, immutable centroid payload is 1,572,864 bytes for each backend. GPU scoring scratch holds one target field, tile partials and per-branch totals: `4*(F + B*ceil((F+8)/64) + B)` bytes, or 1,573,888 bytes at F=131,072 and B=128. The score buffer remains resident. Only the 16-byte winner metadata and the 5,511,516-byte full geometry capacity buffer are read back. Scoring dispatch lanes include padded and ineligible lanes; reported face capacity is an upper bound, not a measured count of useful evaluations.

The repeat records 113.306 ms CPU preparation and 123.572 ms GPU preparation for the large base. Each prepared validation context also has 16,001,036 bytes of logical host cache payload, excluding container/allocator overhead; CPU scoring centroids are additional host storage, while GPU centroid bytes are already in GPU base storage. These are prepared-base comparisons, not cold-start or process-memory claims.

No persistent CPU pool, within-candidate CPU parallelism, score pruning, hand-tuned SIMD, multi-step resident publication, or second GPU/backend was measured. Those omissions limit broad hardware conclusions; in particular, improving CPU thread lifecycle costs would strengthen the CPU baseline. The current evidence supports whole-surface GPU scoring as a useful capability and a speedup over serial CPU at sufficient work, while the broader GPU-over-CPU M1 gate stays open.
