# GPU incidence lookup experiment

This page records schema 2 measurements with the original full validator. The current runner also separates publication stages and supports original/optimized full-validation controls; see the [validation experiment](validation-benchmark.md). Historical reports below are unchanged.

The schema 2 `mesh-winner` runner compares four conditions: single-thread CPU prepared overlays (`cpu_overlay_sequential`), GPU shared patches with indexed incidence (`gpu_shared_indexed`), GPU dense copies with indexed incidence (`gpu_dense_indexed`), and GPU shared patches with explicit face scanning (`gpu_shared_face_scan`). This isolates the GPU lookup change with a shared-storage control while retaining the same CPU baseline and a dense-storage comparison. Schema 1 winner results and `winner-benchmark.md` remain historical artifacts.

Run `cargo run --release -p mesh-prototype --bin mesh-winner -- --output incidence.json`. Defaults are grids 16,64,128,256; branches 1,8,32,128; five measured trials and one retained warmup; patch size 64; seed 17. Flags `--grids`, `--branches`, `--trials`, `--warmup`, `--patch-size` (32/64/128), `--seed`, and `--output` permit bounded subsets and repetitions. Condition order is shuffled reproducibly within each trial. Missing GPU hardware fails; device capacity failures remain recorded and cause nonzero exit after report creation. No failed condition is eligible for performance comparison, including one that failed only during warmup.

All four conditions use an identical winner-only policy. Each candidate performs two dependent splits: first `(branch_index+1)/256`, then 1/2 along an edge involving the appended vertex. Scores are ordered f32 squared Euclidean distance from the latest appended vertex to a finite target. Target is independently calculated from the middle candidate, yielding an interior nonzero winner for multi-branch inputs. Lower original index breaks exact score ties. Failed operations, empty candidates and nonfinite scores are ineligible. Only the selected winner is materialized and independently fully validated once. A rejected winner ends the trial with no fallback; no eligible winner performs no geometry readback or full validation. GPU selection scores actual generated device geometry.

Immutable GPU setup constructs and uploads the sorted incidence index. Both GPU lookup modes retain the same engine and index; the FaceScan control therefore includes its resident memory overhead. `index_bytes` is a subset of `base_bytes`, and must not be added again when interpreting allocation totals. Reported setup timing includes construction/upload of this index alongside the other immutable engine work; it is excluded from warm trial totals. Shared indexed search uses the immutable incidence index plus bounded edited/appended face overlays. Explicit FaceScan searches source faces as a control. Dense indexed candidates still incur their dense private storage costs.

Timed totals include candidate construction, operations, scoring/selection, selected materialization/readback and the same final full validator. JSON serialization, immutable preparation, and the original face-oriented split oracle are outside these totals. The oracle streams all candidates, independently computes their scores and retains only its winner; selected index, score, topology, UVs and positions must match exactly. Actual materialization and validation counters must equal one on normal successful fixtures. GPU readback must be 16 bytes of compact winner metadata plus one fixed-capacity geometry output, independent of candidate count. Separate correctness tests cover ties, invalid candidates, absent winners and selected-winner rejection.

GPU stage times are synchronized host wall times, not shader timestamps. `score_selection_ms` includes `resident_compute_host_ms`; those fields overlap and must not be summed. `score_selection_ms + materialize_readback_validation_ms` approximates GPU execution time. CPU candidate scoring/selection and selected materialization/validation stage times are disjoint. Final validator cost remains part of every condition, so lookup improvements alone need not produce an end-to-end speedup. CPU uses one worker; GPU execution is device scheduled and an actual hardware worker count is unmeasured.

The report retains warmups, measured rows and failures; successful timing distributions accompany an eligibility flag. It records compiler/profile, dependency pin, adapter/limits, configuration and fingerprints for the runner, GPU engine/shader, CPU preparation, reference and validator. GPU memory figures describe explicit logical data and buffers, with index storage accounted for; estimated peaks exclude driver, allocator and validator memory. CPU allocation/validator peaks are unmeasured and explicitly null. The validator enforces the documented local/manifold mesh contract and does not establish absence of global geometric self-intersections.

## Reviewed results: Apple M5 Pro / Metal

October 20, 2026, release Rust 1.98.1 and wgpu 30.0.1, patch size 64. The full matrix (`benchmarks/incidence-m5-pro-p64.json`, archived) contains 384 attempts: five measured trials and one retained warmup per condition. All 96 CPU, 96 shared-indexed and 96 shared-scan attempts passed; dense-indexed passed 78 and hit 18 expected capacity failures. Every accepted row matched the independent reference winner, score and mesh, and reported exactly one materialization and full validation. All six source fingerprints were independently checked against the measured files.

Median total milliseconds:

| Base faces | Candidates | CPU overlays | GPU shared indexed | GPU shared scan | GPU dense indexed |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 512 | 1 | 0.247 | 1.289 | 1.409 | 1.335 |
| 512 | 8 | 0.236 | 1.184 | 1.345 | 1.069 |
| 512 | 32 | 0.242 | 1.266 | 1.206 | 1.135 |
| 512 | 128 | 0.257 | 1.842 | 2.207 | 1.482 |
| 8,192 | 1 | 4.296 | 5.835 | 5.948 | 5.637 |
| 8,192 | 8 | 4.348 | 6.431 | 6.849 | 6.094 |
| 8,192 | 32 | 4.456 | 6.552 | 7.623 | 6.306 |
| 8,192 | 128 | 4.098 | 5.333 | 7.431 | 6.196 |
| 32,768 | 1 | 17.333 | 19.405 | 19.850 | 19.088 |
| 32,768 | 8 | 17.711 | 19.385 | 21.085 | 19.315 |
| 32,768 | 32 | 17.330 | 19.860 | 25.306 | 20.477 |
| 32,768 | 128 | 24.900 | 26.540 | 50.048 | capacity |
| 131,072 | 1 | 89.155 | 97.147 | 94.378 | 94.731 |
| 131,072 | 8 | 95.771 | 98.307 | 103.302 | 106.880 |
| 131,072 | 32 | 103.515 | 110.991 | 120.222 | capacity |
| 131,072 | 128 | 74.207 | 76.436 | 94.282 | capacity |

Indexed lookup provides a clear GPU improvement on the large candidate workloads, but no GPU condition beats the CPU median in this matrix. At 131,072 faces / 128 candidates, indexed GPU is **1.23× faster than shared scan end-to-end** (18.9% less time), and **3.0% slower than CPU**. At 32,768 faces / 32 candidates, it reduces total time from 25.306 to 19.860 ms. Small workloads remain dominated by GPU overhead, and indexed mode is not faster than scan in every cell.

The large-mesh rows show substantial timing variation, particularly at 1/8/32 candidates. Condition order is shuffled within trials, but grid/branch order follows configuration. Desktop background activity, cache state and thermal state were not controlled. Five-trial p95 is the largest sample. Do not infer algorithmic improvements from nonmonotonic validation times or compare historical totals from different sessions as if they isolated the lookup change. The same-build scan control is the relevant comparison.

A repeat of the 131,072-face mesh (`benchmarks/incidence-m5-pro-large-repeat.json`, archived), with ten measured trials and two retained warmups per condition, confirms the improvement. All 84 runnable attempts passed; the 12 dense/128-candidate attempts retained the same capacity failure.

| Candidates | CPU median / p95 ms | GPU shared indexed median / p95 ms | GPU shared scan median / p95 ms | GPU dense indexed median / p95 ms |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 72.425 / 80.545 | 74.570 / 76.814 | 75.934 / 78.450 | 73.639 / 77.780 |
| 128 | 71.126 / 72.205 | 73.072 / 74.912 | 91.369 / 100.256 | capacity |

At 128 candidates the repeated indexed GPU total is **20.0% lower than scan** and **2.7% above CPU**. The indexed candidate/selection stage takes 1.049 ms versus 19.144 ms for scan (**18.24× faster**); selected materialization/readback/full validation takes 71.911 ms for indexed and 71.888 ms for scan. CPU candidate/selection takes 0.021 ms and selected materialization/validation 71.102 ms. The CPU source fingerprint is unchanged from the earlier winner-only experiment. The repository uses nearest-rank percentiles; for ten samples the median is the fifth sorted observation, not the average of the two central observations. All samples are retained.

### Where time went

Median stages at 131,072 faces / 128 candidates:

| Condition | Candidate execution, scoring and selection ms | Selected materialization/readback/full validation ms |
| --- | ---: | ---: |
| CPU overlays | 0.023 | 74.181 |
| GPU shared indexed | 1.273 | 75.412 |
| GPU shared scan | 19.346 | 74.393 |

The synchronized GPU candidate/selection stage is **15.19× faster** with indexed lookup. This includes command handling and compact readback; it is not an isolated shader speedup. Stage medians need not sum to total medians. The remaining cost is overwhelmingly selected-mesh materialization and full validation, with GPU submission/synchronization overhead still greater than the CPU's tiny local candidate work. This objective scores one generated vertex; it does not exercise a large parallel scoring workload.

### Index costs and capacity

The 131,072-face grid has 197,120 immutable edge records, occupying **3,153,920 bytes (3.01 MiB)**. At 128 candidates, each branch's new changed-face list adds 36 private bytes, for 4,608 total bytes. Shared private allocation is 2,411,008 bytes; estimated peak GPU buffers are **22,116,672 bytes (21.09 MiB)**, including the index and winner output/staging. Readback remains 16 selection bytes plus 5,511,516 geometry bytes. The CPU peak is unmeasured.

At 32,768 faces / 32 candidates, shared private storage is 602,752 bytes versus dense 37,826,176 bytes (62.8× smaller). Shared/dense estimated peaks are 5,536,448 / 42,759,872 bytes (7.72× smaller). Both lookup policies retain the same immutable index and overlay accounting; the scan control is a same-build algorithm comparison, not an index-free memory baseline.

Dense-indexed failures, six attempts per cell including warmup:

| Grid / candidates | Requested private bytes |
| --- | ---: |
| 128 / 128 | 151,304,704 |
| 256 / 32 | 151,268,992 |
| 256 / 128 | 605,075,968 |

These exceed the configured 134,217,728-byte storage-binding limit; the largest also exceeds the 268,435,456-byte buffer limit. They are configured limits, not physical device maxima. Reports retain failures and exit nonzero afterward. Shared indexed and shared scan succeed in every matrix cell.

Context creation took 17.170 ms. At grid 256, CPU preparation was 135.116 ms and GPU preparation 184.231 ms, including source validation, index construction/upload, and pipeline setup. The first small GPU engine took 92.683 ms; later engines may benefit from shader/driver caches. Per-grid setup is retained separately. For a cold request, include the applicable setup cost rather than citing warm totals alone.

### Review and decision

Three GPT-6.1 Sol agents implemented the resident index, independent adjacency tests, and benchmark changes. Parent review checked sorted-table search, filtering of stale original incidences, deduplication before counting incident faces, recording changed faces in both storage modes, canonical face ordering, bounded dispatch sizes, and inclusion of index/overlay allocations in budgets.

All **38 workspace tests** pass on real Metal, with formatting and strict Clippy checks passing. New differential tests cover each intermediate dependent edit, new edges, retired edges, changed and appended neighbors, repeatedly changed source faces, all eight changed-face slots, empty meshes, table boundary/missing keys, corner seams, mixed 128-candidate ties/failures, no winner, and rejection without fallback. The CPU implementation and publication policy are unchanged.

Keep indexed incidence as the default and retain the explicit scan control. The candidate lookup bottleneck has been substantially reduced; the overall GPU-over-CPU performance gate remains open. Next, distinguish selected-mesh materialization from validator cost before changing publication policy. Any incremental validator must prove the same coverage against the full reference and apply equally to CPU and GPU benchmarks. A useful whole-surface objective is a separate workload, not a way to relabel this local-score result as a GPU win. The index and eight-face overlay remain a bounded four-edit prototype, not general persistent connectivity.
