# Winner stage profiling and full-validation optimization

This records the full-validator optimization. The subsequent [changed-region experiment](changed-region-benchmark.md) retains these measurements and adds an opt-in cached-base validation policy on both backends.

`mesh-winner` separates publication phases for CPU prepared overlays, GPU shared indexed, GPU dense indexed, and GPU shared FaceScan. The initial schema 3 reports captured these phases before optimization, using the original exact validator. Current schema 4 additionally selects the original or optimized full validator, or interleaves both within one run. Winner scoring, eligibility, tie-breaking, validation coverage and readback policy are unchanged. Prior reports remain immutable.

Run `cargo run --release -p mesh-prototype --bin mesh-winner -- --validator both --timing normal --output benchmarks/validation-comparison.json`. Use `--timing separated` with a different output file for the fenced diagnostic; `--validator reference` or `optimized` selects a single implementation. Defaults remain grids 16,64,128,256; branches 1,8,32,128; five measured trials; one retained warmup; patch size 64; seed 17. Without flags the current runner uses normal timing and optimized validation. Flags support the same bounded subsets/repetitions and reproducibly shuffled trial order.

Normal timing measures the ordinary path without an additional assembly fence. GPU `geometry_readback_ms` therefore includes any pending winner assembly plus transfer/map/synchronization work performed by readback. It is not a pure transfer measurement. Separated timing explicitly waits for assembly completion before starting geometry readback. `materialize_wait_ms` captures this diagnostic fence and wait; the intervention can alter scheduling and total latency. Compare normal totals for ordinary end-to-end behavior, and use separated phases to investigate attribution. Neither mode supplies GPU shader timestamps.

GPU disjoint fields are `materialize_submit_ms` (winner output preparation and submission), `materialize_wait_ms` (extra diagnostic completion wait), `geometry_readback_ms`, `mesh_decode_ms`, and `validation_ms`. `materialize_fenced` records the intervention. Their sum must not exceed the inclusive `materialize_readback_validation_ms` except for a 0.001 ms rounding tolerance; uninstrumented bookkeeping can make the sum smaller. CPU disjoint fields are `winner_materialize_ms` and `winner_validation_ms`, bounded by inclusive `winner_materialize_validate_ms` with the same tolerance. Candidate scoring/selection remains separately reported. JSON construction occurs after the execution timer.

Existing GPU `score_selection_ms` includes `resident_compute_host_ms`; those two overlap and must not be summed. GPU score-selection plus inclusive materialization/readback/validation approximately describes execution time. Full trial totals also include candidate construction. Setup, the independent all-candidate streaming oracle, and output serialization remain outside timed totals. Final validation is still invoked exactly once for the selected winner, with no next-best fallback on rejection; a batch without an eligible winner performs neither materialization nor validation. Normal fixtures additionally require exact oracle winner/index/score/geometry matches and constant winner readback budgets.

Reports retain warmups, failures, capacity errors, source fingerprints, adapter/limits, configuration, index storage accounting and condition eligibility. Any failure, including during warmup, disqualifies that condition from comparison. The schema and manifest/config record timing mode so diagnostic and ordinary runs can be distinguished. CPU allocator/validator peak memory remains unmeasured; GPU estimated buffer peaks exclude validator and driver allocations. Validation coverage is the same documented local/manifold contract and does not guarantee global geometric non-intersection.

## Same-build validator controls

Schema 4 adds `--validator reference|optimized|both`, defaulting to `optimized`. `both` interleaves all eight condition/validator pairs within each trial using reproducibly shuffled order. Each pair uses the same winner policy and exact same source fixtures. The original split oracle runs once per grid/branch setting, outside timing, and is shared by both validator controls. This provides a same-run, same-binary comparison without duplicated slow oracle setup or separate desktop conditions. Single-mode options retain four conditions. Every row records its validator; summaries and eligibility group by grid, branches, condition and validator. The manifest/config record the requested option and selected mode list. Repeat `both` runs for ordinary and separated timing with distinct output files. Existing schema 3 baseline artifacts retain their original fingerprints and meaning.

The reference mode retains the original exact `validate_mesh` implementation. The optimized mode still fully validates the selected mesh: finite coordinates and UVs, array/index consistency, nondegenerate faces, duplicate faces, manifold edge incidence/orientation, connected vertex fans, and the same boundary/isolated-vertex contract. Sorted flat incidence records and connectivity structures change how these checks execute. Certified floating-point orientation filters may resolve a sign when their error bound proves it; uncertain cases fall back to exact arithmetic. This is a full-validation implementation comparison, with no incremental or reduced coverage policy. The independent original split oracle continues using the original exact validator regardless of the selected timed mode.

The manifest fingerprints the optimized validation and predicate modules as well as the retained core/reference implementations. Every recorded phase must be finite and nonnegative, and disjoint timing sums remain bounded by their inclusive envelope. Results should distinguish ordinary end-to-end behavior, diagnostic phase attribution, and same-build reference-versus-optimized validation costs; none alone establishes broad performance outside the measured fixtures.

## Implementation and review

The original `validate_mesh` and BigInt `orient2d` remain the reference. `validate_mesh_with` selects `Reference` or `Optimized`; CPU and GPU winner APIs accept the same mode. Default winner publication uses the optimized implementation. Setup validation, the original split oracle, and the older validate-all API retain the exact reference path.

The optimized validator sorts contiguous face and edge records instead of building a tree node and small allocation for each incidence. A disjoint-set structure operates on face corners, not whole faces: each interior edge connects matching endpoint corners of its two incident faces. Components for each vertex therefore match the original validator's graph of incident faces connected through interior edges. Requiring one component per used vertex preserves the original fan-connectivity check, including bow ties on otherwise globally connected surfaces. Disconnected surface components remain valid. All original checks still run; the first reported error may differ when an input violates several checks.

For orientation, the scalar CPU fast path uses the first-stage error bound from [Shewchuk's robust predicates](https://www.cs.cmu.edu/~quake/robust.html), with strict comparison and the unchanged BigInt routine for uncertain signs, including zero. The proof assumes ordinary binary64 round-to-nearest arithmetic without fast-math reassociation. Our finite binary32 inputs convert exactly; their differences and products stay within normal binary64 range, avoiding underflow and overflow in the filter. This is a CPU predicate optimization and does not establish a certified WGSL/GPU validator. Near-degenerate inputs can still take the slower exact path.

Parent review checked the error bound and arithmetic range, corner connectivity equivalence, all rejection checks, both validator-mode routes, timing boundaries and accounting. Verification includes 20,000 finite-bit predicate comparisons with the independent BigInt oracle, nonzero cancellation requiring fallback, subnormals and extreme scales, 512 topology mutations, high-valence fans, disconnected fans, malformed domains, and original GPU/reference regressions. Parent-added cases distinguish disconnected fans on a globally connected surface from valid disconnected surface components. All 49 workspace tests passed on actual Metal; formatting and strict Clippy passed.

## Measurements on Apple M5 Pro / Metal

Release build, Rust 1.98.1, wgpu 30.0.1, patch size 64, seed 17. Timings below are host wall milliseconds. Reported p50 and p95 use the runner's nearest-rank convention; with ten observations, p50 is the lower middle observation and p95 is the maximum. These are distributions of a small number of trials, not confidence bounds. Both validators and all four backends are shuffled within each measured trial. Setup and the independent oracle are excluded; candidate construction, scoring, winner assembly, GPU readback/decoding and full winner validation are included where applicable.

### Diagnosis before optimization

The original normal timing baseline (`benchmarks/validation-before-normal.json`, archived) at 131,072 faces / 128 candidates measured CPU total p50 84.321 ms and shared indexed GPU 92.483 ms. GPU validation alone was 82.768 ms. The separated baseline (`benchmarks/validation-before-separated.json`, archived) exposed assembly submission 0.213 ms, completion wait 0.658 ms, readback 2.092 ms and decoding 0.937 ms; validation was 116.928 ms. CPU validation also rose from 83.556 to 116.875 ms between those runs, so the total increase cannot be attributed to the extra GPU fence.

The original validator profile (`benchmarks/validation-profile-before.txt`, archived) identified face geometry/incidence construction as its largest phase. A separate exact geometry sweep took about 32 ms; it overlaps the work represented by that phase and is not another additive stage. This motivated both contiguous incidence/connectivity storage and the exact-fallback orientation filter. The standalone follow-up (`benchmarks/validation-profile-after.txt`, archived) measured full validation around 84.095 ms reference versus 12.737 ms optimized, but uses a fixed order. The interleaved measurements below are the primary comparison.

### Ordinary execution with both validators

The complete matrix (`benchmarks/validation-m5-pro-both-p64.json`, archived) covers 512–131,072 faces and 1–128 candidates, five measured trials and one warmup per pair. It retains 768 attempts: 732 passed every oracle and accounting check; 36 were expected dense-storage capacity errors. Selected p50 results:

| Faces / candidates | CPU reference | CPU optimized | Shared indexed GPU reference | Shared indexed GPU optimized |
|---|---:|---:|---:|---:|
| 512 / 128 | 0.312 | 0.069 | 2.138 | 1.863 |
| 8,192 / 128 | 4.455 | 0.750 | 5.365 | 2.273 |
| 32,768 / 128 | 33.163 | 5.030 | 35.979 | 7.686 |
| 131,072 / 1 | 118.869 | 21.229 | 121.040 | 24.453 |
| 131,072 / 128 | 236.686 | 35.802 | 265.686 | 44.997 |

Other CPU and GPU workloads were observed on the desktop, and the last matrix case had substantial variance. The matrix is retained without removing slower trials. A large-case repeat (`benchmarks/validation-m5-pro-large-repeat.json`, archived), with ten measured trials and two warmups, gives:

| Faces / candidates | Backend | Reference p50 / p95 | Optimized p50 / p95 | Reference / optimized p50 |
|---|---|---:|---:|---:|
| 131,072 / 1 | CPU | 74.571 / 80.563 | 13.954 / 16.357 | 5.34× |
| 131,072 / 1 | Shared indexed GPU | 79.537 / 87.776 | 16.465 / 18.102 | 4.83× |
| 131,072 / 128 | CPU | 85.299 / 118.417 | 16.301 / 21.517 | 5.23× |
| 131,072 / 128 | Shared indexed GPU | 86.250 / 123.352 | 18.523 / 24.138 | 4.66× |
| 131,072 / 128 | Shared FaceScan GPU | 110.739 / 143.727 | 35.496 / 49.822 | 3.12× |

The repeat retains 192 attempts: 168 accepted and 24 dense B128 capacity errors, with no correctness failures. Measured trials have eight unique condition/validator pairs each. Both warmup occurrences are labeled `trial: 0` in this runner; use `phase` and occurrence order to distinguish them from each other and from measured trial zero.

At B128 the optimized shared indexed GPU takes 13.6% longer than the optimized CPU by reported p50, despite improving 4.66× against its own original-validator control. Conventional midpoint medians also show a 13.6% GPU penalty. Indexed lookup still cuts optimized GPU total by about 48% against FaceScan. The shared path fits this case; dense mode requires a 605,075,968-byte private buffer and exceeds the requested 128 MiB storage-binding limit. Capacity failures are retained and disqualify dense comparison; benchmark commands return nonzero after saving these reports.

The matrix and repeat disagree substantially in absolute latency, and B128 repeat timings still drift. Within-run controls consistently support the validator improvement and CPU lead. These desktop measurements do not establish an isolated hardware limit, universal speedup, or a GPU end-to-end scaling advantage. The CPU baseline is single-threaded.

### Separated costs after optimization

The optimized fenced diagnostic (`benchmarks/validation-m5-pro-optimized-separated.json`, archived) uses 131,072 faces / 128 candidates, five measured trials and one warmup. All 18 runnable attempts passed; six dense capacity errors were retained. Shared indexed GPU phase p50s:

| Phase | Milliseconds |
|---|---:|
| Candidate evaluation, scoring and selection | 0.994 |
| Winner output preparation and submission | 0.105 |
| Explicit assembly completion wait | 0.519 |
| Geometry readback, mapping and synchronization after fence | 1.364 |
| Host mesh decoding | 0.386 |
| Full optimized validation | 13.554 |
| Inclusive ordinary-work total with diagnostic fence | 16.883 |

Separate phase medians need not add to the median total. The fence exposes a completion wait, not pure shader execution time; readback includes staging/map/host-copy work. CPU in this diagnostic measured candidate scoring 0.021 ms, materialization 0.529 ms and full validation 13.666 ms, with total p50 14.460 ms. This separate run is for attribution, not a substitute for the ordinary comparison above.

Geometry readback remains one 5,511,516-byte winner plus 16 compact selection bytes. Shared B128 candidate-private storage remains 2,411,008 bytes, with estimated GPU buffer peak 22,116,672 bytes; there is no per-loser geometry materialization or validation. All three current schema 4 reports match all eight recorded source fingerprints, and their accepted rows satisfy finite/nonnegative timing and inclusive-envelope checks.

## Next bottleneck and decision

Keep the optimized full validator for both winner paths and retain the exact reference control. Full winner validation remains approximately four-fifths of the separated GPU total. The next experiment should validate only changed faces, edges and vertex fans against a previously validated immutable base, while proving equivalence against full validation on accepted and rejected edits. Both CPU and GPU must receive the same validation policy; any stale-base, boundary, duplicate-face or fan-connectivity uncertainty must retain a full check until resolved.

Readback is the next visible publication cost, but removing it changes the current host-mesh output contract. A future device-resident commit benchmark should separately report host export and use an equivalent CPU output contract. Useful whole-surface candidate scoring is another distinct workload to measure; the current two-split candidate score is very cheap on CPU. The M1 GPU-over-CPU performance gate remains open.
