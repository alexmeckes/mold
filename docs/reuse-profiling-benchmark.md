# Reusable execution and device profiling benchmark

`mesh-surface` adds `--gpu-execution fresh|reuse|both` (default both) and `--device-profile off|on` (default off). Fresh GPU calls allocate their candidate execution resources per call. Reuse GPU calls borrow a prepared workspace and overwrite/reset its input, status, geometry and scoring work before dispatch. Serial and parallel CPU controls remain in the same shuffled trial order. With `--score both`, every selected execution/score pair is interleaved within the trial. The objective, offset target, independent per-policy winner oracle, score tolerance, complete winner output and selected validation policy remain identical across conditions.

Workspace creation is reported separately from trial totals. Each grid/branch/score workspace persists across all its warmup and measured calls; both score variants may coexist. Reports must count their aggregate retained device bytes, not only the active workspace. Immutable engine base storage is counted once. Aggregate peak estimates add inactive retained workspaces to the active call's estimated peak; reuse subtracts its already-counted active workspace to avoid duplication. Host validation-cache payload estimates remain separate from GPU allocations and exclude container/allocator overhead. Fresh calls execute while the same reuse workspaces remain resident in a mixed run, which equalizes residence but can affect memory pressure. Setup work is completed before shuffled trials; setup failure remains visible and makes corresponding reuse trials ineligible rather than silently removing that condition.

Reuse timings include requests/target upload, candidate and scoring resets, geometry mutation, actual whole-surface scoring, selection, compact winner metadata readback, selected geometry assembly/readback, decoding and validation. Reusing a workspace does not reuse prior answers. Inputs and candidate locations remain the same within a fixture by design, but every execution recomputes its output. Counters should distinguish allocation, dispatch/pass and host submission costs where the implementation exposes them. Reuse setup costs should be amortized explicitly when drawing conclusions about a finite number of calls.

Use ordinary profiling-off runs for primary host-wall comparisons. Suggested matrix command: `cargo run --release -p mesh-prototype --bin mesh-surface -- --score both --gpu-execution both --device-profile off --output surface-reuse-normal.json`. For a focused repeat, add `--grids 128,256 --branches 1,8,32,128 --trials 10 --warmup 2`. Do not run performance jobs concurrently. Existing earlier raw artifacts remain unchanged and should not be used to claim a causal before/after effect across source versions.

A separate diagnostic can use the same command with `--device-profile on` and a distinct output file. Hardware timestamp support is optional and explicitly reported as available, unsupported or disabled. Unsupported timestamps must not be replaced with host timing and called device time. Timestamp query encoding, resolve/map/readback collection and allocation bytes are reported separately. `host_encode_ms` measures label/resolve/copy encoding calls only, and does not claim to measure all instrumentation overhead. GPU compute-pass duration sums omit clears, copies, scheduling gaps and host work, so must not be called whole-call GPU wall time. Collection introduces overhead and synchronization, so profiled host totals are diagnostic and must not be mixed with ordinary totals. Timestamp resource bytes omit backend-dependent query-set internals. Device phases measure GPU execution between the instrumented boundaries, not the whole host call.

Normal geometry readback can include pending assembly; `--timing separated` adds the existing diagnostic assembly fence. Device profiling and separated timing are distinct interventions. GPU score-selection includes its resident-compute subfield, while CPU parallel branch timings are aggregate worker milliseconds and cannot be added to wall stages. Parallel CPU still spawns/joins scoped threads inside the batch; a persistent pool, SIMD implementation or parallel target preparation may improve that control. GPU pipelines and immutable engine caches are prepared outside trial loops. Report these limits alongside any performance conclusion.

All rows retain exact winner/index/geometry comparisons, explicit score error/tolerance and runner-up margin, validation categories, worker counts, fixed winner readback budgets, warmup occurrence IDs, failures and source fingerprints. Eligibility is determined separately for each condition/score combination and includes warmup failures. No incremental dirty metadata from a producer is trusted by final changed-region validation. Discovery remains O(N), unsupported shapes fall back to the full validator, and no global geometric intersection guarantee is introduced.

Schema 4 adds `--gpu-schedule fixed|active|both`, default both. Fresh execution remains a fixed-four-round control. Reuse fixed and reuse active are separately shuffled conditions, sharing the same physical score workspace exclusively. Active scheduling dispatches only the maximum submitted program length (two dependent edits in these fixtures); fixed dispatches four mutation rounds. Each round has three compute passes, plus initialization, scoring/selection and winner assembly. For accepted fixtures this gives 18 brush/15 latest passes with fixed scheduling and 12 brush/9 latest with two active rounds. Actual schedule, rounds, dispatch and pass counters are reported and checked; score arithmetic, candidate programs, validation and readback budgets are unchanged. Both scores with all controls produce ten condition/score pairs per trial.

Use `--gpu-execution both --gpu-schedule both --device-profile off` for the full same-build execution/schedule comparison. A focused diagnostic can add `--grids 256 --branches 128 --score brush --trials 5 --warmup 1 --device-profile on` and a distinct output path. All reuse schedule variants still share one retained workspace per score; aggregate memory counts it once.

The initial `surface-reuse-m5-pro-initial-{normal,profile}.json` files are provisional diagnostic artifacts from the fixed-four implementation. Some initial Metal assembly timestamp samples were zero/zero despite independently verified output. Such raw samples must not be interpreted as zero assembly cost or used for device-phase speedup claims. Reports now retain raw start/end ticks for audit; validity and backend timing limitations must accompany any phase interpretation. Ordinary profiling-off host totals remain the primary end-to-end measurement.

Final schema 4 phase records include raw ticks, a validity flag and an optional duration/reason. Invalid zero/zero or otherwise rejected samples have null milliseconds. Reports provide a valid-only partial sum and missing-phase count; the complete sum is null whenever data is incomplete. These are compute-pass sums and remain distinct from GPU wall time. Invalid timestamps do not invalidate independently checked geometry, but disqualify the missing phase from timing claims.

Initial schema 3 diagnostic serialization treated missing zero timestamps as zero durations; its partial device-phase interpretations are superseded by explicit schema 4 missing-data records. The profiling-off host results retain their original meaning. Schema 4 additionally reports valid/missing phase counts and a completeness flag.

Reused query sets can also retain old nonzero samples. The profiler keeps the largest valid endpoint from each completed collection and rejects later-cycle samples whose start precedes that endpoint or whose end does not exceed it. Those records retain their raw ticks and a stale-sample reason, with no duration. Counter wrap is rejected rather than guessed. A valid-only sum is a partial measurement, not an estimate of missing work. The underlying Metal sampling issue has not been conclusively localized.

## Implementation review and verification

The workspace owns eight execution/readback buffers and two bind groups; timestamp-enabled workspaces additionally retain two timestamp buffers and a query set. A completed normal fresh call creates nine GPU buffers and two bind groups; a reuse call creates none. Both still record four command encoders and make four submissions. No command-buffer replay or pass fusion is claimed. `ActiveSteps` separately removes idle search/build/advance rounds; it does not change the WGSL source or scoring arithmetic.

Exclusive workspace borrowing prevents an outstanding batch from escaping while its resources are reused. Context and engine identity, scoring variant and capacity are checked. Invalid host requests remain recoverable. An operational error poisons the workspace and requires recreation; no-winner and validation-rejected outcomes complete normally and permit another call. Root review added this distinction to prevent stale query state after an error.

All **77 workspace tests**, formatting and strict Clippy pass on the final source, including real Metal execution. Reuse tests cover changing batch sizes, zero through four dependent steps, storage/lookup/scoring variants, failed branches, ties, no winner, rounded-degenerate rejection followed by successful reuse, and context/engine isolation. The independent curved-surface f64 audit changes target, radius and batch size across reuse calls. Profiling tests check actual shader output, query lifecycle and missing/stale/backward sample handling; a detailed manual Metal sampling reproduction remains an explicitly ignored diagnostic.

All final reports fingerprint twelve source files. The CPU implementation, WGSL shader, score contract, reference geometry and validators are byte-identical to the preceding whole-surface experiment. This comparison changes GPU resource lifetime and dispatch scheduling while retaining the parallel CPU and full winner-publication policy.

## Measurements: Apple M5 Pro / Metal

Release Rust 1.98.1, wgpu 30.0.1, 18 available CPU workers. All measured conditions return a complete host mesh and use changed-region validation, with no fallback in these fixtures. Performance jobs ran sequentially without concurrent builds or agent tests. Ordinary desktop contention and GPU latency variation remain substantial; these are prepared-base measurements, not a controlled hardware-laboratory result.

The final matrix (`benchmarks/surface-reuse-m5-pro-matrix.json`, archived) covers 512–131,072 faces and 1/8/32/128 candidates, both scores, five conditions, five measured trials and one retained warmup: 960 accepted attempts. The repeat (`benchmarks/surface-reuse-m5-pro-repeat.json`, archived) covers 32,768/131,072 faces and 32/128 candidates, ten trials and two warmups: 480 accepted attempts. A further confirmation (`benchmarks/surface-reuse-m5-pro-confirmation.json`, archived) repeats the largest case for twenty trials and two warmups: 220 accepted attempts. The separate device diagnostic (`benchmarks/surface-reuse-m5-pro-profile.json`, archived) has 120 accepted attempts.

All **1,780 final attempts pass**, including retained warmups. Parent and independent agent audits agree on the twelve source hashes, complete condition groups, per-policy oracle winners, score errors, worker counts, one materialization/validation, readback and allocation accounting, phase envelopes and aggregate retained memory. Maximum brush-score error is 4.66e-10; every expected brush winner score is positive. The initial schema 3 reports remain separate historical diagnostics and are not included in this count.

### Largest case: 131,072 faces × 128 candidates, brush scoring

Normal p50 totals, milliseconds:

| Backend | Matrix, 5 trials | Repeat, 10 trials | Confirmation, 20 trials |
|---|---:|---:|---:|
| CPU, 1 worker | 36.912 | 33.142 | 33.680 |
| CPU, 18 workers | 5.874 | 5.475 | **4.883** |
| GPU fresh, fixed four rounds | 5.400 | 6.360 | 5.617 |
| GPU reuse, fixed four rounds | 5.167 | 4.876 | 6.129 |
| GPU reuse, active rounds | **4.512** | **4.804** | 5.148 |

The first two runs show a median GPU crossover, but the confirmation does not sustain it. Active reuse wins against parallel CPU in only 3/5, 6/10 and 7/20 paired trials, respectively. Trial pairs share inputs and shuffled controls, not simultaneous execution. The confirmation's active-reuse GPU median is 5.4% slower than parallel CPU, although 8.3% faster than fresh GPU. Its median is 6.54× faster than serial CPU, a separate and weaker comparison.

Confirmation latency tails also favor parallel CPU:

| Backend | p50 ms | p95 ms |
|---|---:|---:|
| CPU, 18 workers | **4.883** | **5.753** |
| GPU fresh | 5.617 | 8.680 |
| GPU reuse, fixed | 6.129 | 11.165 |
| GPU reuse, active | 5.148 | 8.141 |

There is **no reliable end-to-end GPU advantage over the tested parallel CPU**. Reuse plus active scheduling narrows the gap in the largest case, but reuse alone is not a universal latency improvement: fixed reuse regresses against fresh allocation in the confirmation. Active versus fixed reuse wins 4/5, 3/10 and 16/20 paired trials across the three runs, so the evidence also does not justify a general speedup claim for shortening the schedule.

Smaller cases continue to favor CPU. In the ten-trial repeat:

| Faces | Candidates | CPU parallel p50 | GPU fresh p50 | GPU reuse fixed p50 | GPU reuse active p50 |
|---|---:|---:|---:|---:|---:|
| 32,768 | 32 | **0.565** | 1.397 | 1.262 | 1.238 |
| 32,768 | 128 | **1.398** | 2.154 | 1.785 | 1.886 |
| 131,072 | 32 | **2.133** | 4.462 | 3.265 | 5.921 |

Do not choose only the best run or pool the runs to hide different desktop conditions. Nearest-rank p50 uses the lower middle observation for even sample counts; twenty-trial p95 is the nineteenth sorted observation. The raw reports retain all samples.

### What the profiling resolves

In the final diagnostic, all measured brush **candidate-compute** phases have valid timestamp samples. Across ten measured calls, per-call tile scoring accounts for a median 78–79% of the instrumented candidate compute-pass sum. It remains the dominant measured device computation. Selected phase medians, milliseconds:

| Device phase | Fresh fixed | Reuse fixed | Reuse active |
|---|---:|---:|---:|
| Candidate build passes, summed per call | 0.203 | 0.236 | 0.237 |
| Target field | 0.011 | 0.012 | 0.012 |
| Surface score tiles | 1.771 | 2.076 | 2.214 |
| Ordered branch reduction | 0.165 | 0.215 | 0.198 |
| Final argmin | 0.062 | 0.080 | 0.076 |

These diagnostic medians are not normal-run latency and do not establish a shader-throughput benefit from allocation reuse. Assembly timestamp coverage is inadequate: only 6 of 72 GPU diagnostic profiles, including both scores and warmups, are complete. The other 66 contain a missing or stale assembly sample, explicitly null. No full-device sum or assembly-device speedup is claimed. Host timestamp collection p50 is about 0.004–0.005 ms for the brush conditions; this excludes other instrumentation effects and cannot be subtracted to reconstruct uninstrumented latency.

The twenty-trial normal confirmation records the following host stage medians:

| Phase | CPU parallel | GPU fresh | GPU reuse fixed | GPU reuse active |
|---|---:|---:|---:|---:|
| Candidate operations/scoring/selection, inclusive | 4.061 | 3.525 | 3.879 | 3.407 |
| Assembly submission | — | 0.089 | 0.073 | 0.063 |
| Geometry readback, including pending assembly | — | 1.273 | 0.877 | 0.579 |
| Host mesh decode | — | 0.389 | 0.385 | 0.387 |
| Winner validation | 0.365 | 0.201 | 0.199 | 0.200 |

CPU winner materialization is another 0.451 ms. Separate stage medians do not sum to median total. Normal readback includes assembly completion, so its reduction is not a measurement of pure transfer bandwidth. The GPU candidate stage can be competitive while the complete host-publication contract still loses. Removing publication would create a different contract requiring an equivalent CPU comparison.

### Retained memory and setup

At the largest normal case, the brush workspace owns 15,018,784 bytes and the latest-distance workspace 13,444,900 bytes. Fixed and active schedules share those physical workspaces. Their combined retained buffers plus the 10,237,964-byte engine base total 38,701,648 bytes. Active-call peak is 25,256,748 bytes for brush reuse; fresh brush peak is 25,263,440 bytes before accounting for the inactive retained pool. With that pool included, fresh-call aggregate peak is 53,727,124 bytes. These are application buffer estimates, not process RSS or driver allocation measurements.

Normal calls still transfer 16 bytes of winner metadata and 5,511,516 bytes of geometry capacity. Available profiling adds 1,024 bytes per workspace/batch for timestamp buffers, with query-set internals unmeasured. The prepared host validation caches and centroid accounting are unchanged from the previous experiment.

The confirmation records 110.399 ms CPU preparation and 139.602 ms GPU engine preparation. Workspace setup wall time is 2.464 ms for latest and 0.078 ms for brush in that run; the ten-trial repeat records 0.192 and 0.081 ms respectively. These samples do not establish a stable cold-start cost. Setup and retained first-call warmups must be included when evaluating a finite number of uses; warm medians alone do not establish a cold-call benefit.

### Reproduce and continue

Build once, then run sequentially with new output paths if preserving the existing artifacts:

```sh
cargo build --release -p mesh-prototype --bin mesh-surface
target/release/mesh-surface --score both --gpu-execution both --gpu-schedule both --device-profile off --trials 5 --warmup 1 --cpu-workers 18 --output benchmarks/surface-reuse-m5-pro-matrix.json
target/release/mesh-surface --grids 128,256 --branches 32,128 --score both --gpu-execution both --gpu-schedule both --device-profile off --trials 10 --warmup 2 --cpu-workers 18 --output benchmarks/surface-reuse-m5-pro-repeat.json
target/release/mesh-surface --grids 256 --branches 128 --score both --gpu-execution both --gpu-schedule both --device-profile on --trials 10 --warmup 2 --cpu-workers 18 --output benchmarks/surface-reuse-m5-pro-profile.json
target/release/mesh-surface --grids 256 --branches 128 --score both --gpu-execution both --gpu-schedule both --device-profile off --trials 20 --warmup 2 --cpu-workers 18 --output benchmarks/surface-reuse-m5-pro-confirmation.json
```

Keep both reuse schedules opt-in and retain the fresh control. The next fairness check is a persistent CPU worker pool: the present parallel CPU still starts and joins up to eighteen threads per batch, while GPU execution resources are retained. Then investigate tile scoring and repeated synchronization/publication, with controlled variants and unchanged scoring/validation requirements. Resolve Metal timestamp reliability before using assembly-device measurements to choose an optimization. Flat-grid performance, one GPU/backend, no explicit CPU SIMD tuning and noisy desktop tails limit broader claims. The M1 GPU performance gate remains open.
