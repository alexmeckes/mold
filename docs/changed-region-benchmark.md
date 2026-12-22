# Changed-region validation measurement

Schema 5 adds `--validator changed-region` and `--validator incremental-both`. The latter interleaves Optimized full validation and ChangedRegion validation across the same selected conditions within each trial. Existing `reference`, `optimized`, and `both` meanings are retained; default remains optimized. Default conditions remain CPU overlays, GPU shared indexed, GPU dense indexed and GPU shared FaceScan. Optional `--conditions cpu,indexed` runs the two primary conditions; tokens `dense` and `scan` select the other controls. Conditions must be unique. Reports fingerprint and list the actual subset.

The immutable `PreparedValidation` cache is built once per CPU preparation and once per GPU engine preparation, outside timed candidate loops. CPU and GPU therefore both carry cache setup cost even when running full-validator controls. GPU batches share the engine's host cache instead of cloning it. Setup wall time includes cache preparation; explicit cache memory estimates, when available, are reported separately from GPU buffer storage and must not be mistaken for process RSS or device allocation. Unmeasured allocator/validator peaks remain identified as such. These are prepared-base execution comparisons: the full control also pays for a cache it does not need, so this experiment does not establish a cold-start advantage or cache amortization break-even.

ChangedRegion validates the actual materialized output rather than trusting operation metadata. It scans the output and cached source to establish which source data is unchanged, discovers changed faces/vertices, and verifies affected faces, edge incidence and complete affected vertex fans against the validated immutable context. Unsupported output shapes use a full-validation fallback. Discovery remains O(N) in source/output size; this is not a constant-time validation claim. The independent original split oracle always uses the exact reference validator and remains outside timing.

Winner scoring, selection, no-fallback-on-rejected-winner policy and geometry readback are unchanged. The full selected geometry is still downloaded on GPU paths. Each completed selected validation is classified as either region or full; fallback is reported explicitly. Region discovery, local verification and full-fallback durations and affected counts are reported alongside the inclusive validation time. Their nonoverlapping sum must fit within the inclusive envelope. No eligible winner has zero materializations and validations. Output index, score, positions, topology and UVs must still match the independent oracle exactly. Per-condition/validator errors, warmups and measured rows remain retained, and any error makes that group ineligible.

For a bounded comparison, run `cargo run --release -p mesh-prototype --bin mesh-winner -- --grids 64,256 --branches 1,128 --conditions cpu,indexed --validator incremental-both --timing normal --trials 10 --warmup 2 --output changed-region-normal.json`. Repeat using `--timing separated` and a distinct filename to diagnose GPU assembly/readback attribution. Do not run these performance jobs concurrently. Keep baseline and changed runs as separate immutable artifacts. The report's `iteration` uniquely identifies all warmup/measured occurrences; `warmup_index` distinguishes warmups while measured `trial` retains its previous zero-based meaning.

Use normal totals for ordinary end-to-end conclusions. Separated timing adds a diagnostic GPU fence and can change scheduling. GPU score-selection includes the resident-compute subfield, so those two must not be summed. Reported timing distributions use the runner's nearest-rank convention, including its lower-middle p50 for even sample counts. Record desktop contention and variability; neither an isolated fast stage nor a noisy median establishes a general CPU/GPU speedup. The validation contract still excludes a global geometric self-intersection guarantee.

## Implementation and parent review

`PreparedValidation` owns its base mesh and caches canonical face keys, edge incidence and per-vertex face incidence. Preparation runs the retained exact reference validator once. The public context accepts an actual output mesh; there is no unchecked API for supplying a trusted dirty list or replacing the cached base.

The fast path requires unchanged original vertex position bits, no vertex/face shrinkage, matching triangle/UV lengths, at most 32 changed or appended faces, at most 128 appended vertices and at most 128 affected vertices. Any unsupported case uses optimized full validation of the actual output. Standalone `validate_mesh_with(..., ChangedRegion)` also uses full validation because it has no validated base context. Existing winner convenience methods remain optimized full validation by default; changed-region publication is opt-in.

The equivalence argument follows the original local/manifold contract:

- Unchanged face indices, position bits and corner UV bits inherit their validated domain and geometry checks. Appended positions and changed faces receive the same finite/index/degeneracy checks.
- A newly introduced duplicate must involve a changed face. Its canonical key is checked against both other changed faces and unchanged cached faces.
- Every edge whose incidence could change belongs to an old or new changed face. Its complete current incidence combines unchanged cached faces with actual changed faces and receives the original count/orientation checks.
- A vertex whose fan or usage can change appears in an old or new changed face, or is newly appended. All of its current incident faces are checked, including unchanged neighbors. This catches both isolation and disconnected fans; unaffected vertex fans retain their certificates.

The local fan traversal has no fixed valence cap. A three-vertex affected set can still require visiting hundreds of incident faces. Source comparison remains a full scan, including UV bits. No geometrically distinct old-position mutation can bypass checks by claiming to be outside the changed region.

Parent review checked this argument, ownership, unsupported-case fallback, CPU/GPU mode routing, rejection policy and phase accounting. Verification passed all 57 workspace tests on Metal, formatting, and strict Clippy. New tests include 3,000 small-mesh output corruptions and 2,048 independent larger-grid mutations compared with the retained exact validator; immutable-base ownership; duplicates against distant unchanged faces; disconnected fans on a globally connected surface; valid disconnected components; 256-face incident fans; and full fallback above the changed-face bound. GPU tests cover boundary and UV-seam splits, dependent edits, rounded-degenerate selected winners and no-winner counters. Testing is finite and this remains an experimental implementation, with no global self-intersection guarantee.

## Apple M5 Pro / Metal results

Release build, Rust 1.98.1, wgpu 30.0.1; patch size 64 and seed 17. Each normal iteration shuffles the four pairs of CPU/shared-indexed GPU and optimized-full/changed-region validation. All reports retain ten measured trials and two warmups per pair. The source cache and independent exact oracle are outside repeated execution; construction, scoring, winner materialization, readback where applicable and validation remain inside it.

The normal matrix (`benchmarks/changed-region-m5-pro-normal.json`, archived) contains 384 accepted attempts, zero failures and zero region fallbacks. Selected nearest-rank p50 totals in milliseconds:

| Faces / candidates | CPU full | CPU region | GPU full | GPU region |
|---|---:|---:|---:|---:|
| 512 / 128 | 0.053 | 0.029 | 1.648 | 1.713 |
| 8,192 / 128 | 0.640 | 0.046 | 1.605 | 0.925 |
| 32,768 / 128 | 2.834 | 0.114 | 4.729 | 2.003 |
| 131,072 / 1 | 12.261 | 0.761 | 15.401 | 3.770 |
| 131,072 / 128 | 12.502 | 0.773 | 15.782 | 3.936 |

Small-mesh GPU total is dominated by other costs and does not improve consistently. The large-case improvement survives the independent repeat (`benchmarks/changed-region-m5-pro-repeat.json`, archived), which contains 96 accepted attempts and zero failures/fallbacks:

| Faces / candidates | Backend | Full p50 / p95 | Region p50 / p95 | Full / region p50 |
|---|---|---:|---:|---:|
| 131,072 / 1 | CPU | 13.888 / 14.393 | 0.859 / 1.384 | 16.17× |
| 131,072 / 1 | Shared indexed GPU | 17.275 / 17.763 | 4.254 / 4.720 | 4.06× |
| 131,072 / 128 | CPU | 13.823 / 14.689 | 0.861 / 1.136 | 16.06× |
| 131,072 / 128 | Shared indexed GPU | 17.235 / 18.184 | 4.074 / 5.019 | 4.23× |

For B128, same-run GPU validation p50 falls from 13.560 ms to 0.193 ms; CPU validation falls from 13.352 ms to 0.366 ms. Both run the same algorithm and check the same six changed faces and six affected vertices, although allocation/cache history differs. CPU region discovery is 0.348 ms and its local checks 0.018 ms; GPU discovery is 0.176 ms and local checks 0.018 ms. The changed-region API measures actual output comparisons in the validation envelope; these scans are not hidden in setup or the oracle.

The GPU total still takes about **4.73× the CPU total** at B128. Removing shared validation overhead exposes the dispatch/synchronization and output costs that the very cheap CPU candidate computation avoids. This experiment improves both paths; it does not demonstrate a GPU scaling win. Small differences between matrix/repeat and normal/separated runs are retained, not filtered. This is a desktop measurement on one adapter, not an isolated hardware ceiling or portability result.

### Separated publication costs

The fenced diagnostic (`benchmarks/changed-region-m5-pro-separated.json`, archived) has 24 accepted attempts, zero failures and zero fallbacks, at 131,072 faces / 128 candidates with changed-region validation. Phase p50s in milliseconds:

| GPU phase | Milliseconds |
|---|---:|
| Candidate evaluation, scoring and selection synchronization | 1.168 |
| Winner assembly preparation/submission | 0.055 |
| Explicit assembly completion wait | 0.656 |
| Geometry readback, mapping and host copy after fence | 0.731 |
| Host mesh decoding | 0.380 |
| Changed-region validation, inclusive | 0.186 |
| ↳ Actual-output change discovery | 0.173 |
| ↳ Local validation | 0.011 |
| Total with diagnostic fence | 3.538 |

The two indented validation components are included in the validation row, not additional work. Separate phase medians need not sum to the median total. Submission/wait includes host and queue behavior, not an isolated shader duration. CPU in the same diagnostic measured total 0.677 ms, materialization 0.365 ms and validation 0.288 ms. Use ordinary same-run totals above for performance conclusions; the diagnostic run changes synchronization.

The full GPU winner still reads back 5,511,516 bytes plus 16 selection bytes, with 2,411,008 candidate-private bytes and 22,116,672 estimated GPU buffer peak at B128. Those device figures exclude the new host validation cache. Each large prepared context reports **16,001,036 bytes of logical cache payload**, excluding container headers, hash bucket storage, spare capacity and allocator overhead. CPU and GPU each own a separate context in this benchmark. Actual cache/process memory is larger and peak RSS is unmeasured.

The normal matrix recorded large-base CPU/GPU preparation of 120.075/126.769 ms; the repeat recorded 128.958/146.700 ms. Preparation includes exact base validation and incidence/cache construction, with GPU upload/pipeline setup in its total. These costs must be paid for a new base and are not negligible. Both controls use the prepared implementation; this report makes no cold-start speedup or minimal-full-path setup claim.

### Reproduction and decision

The stored reports were produced sequentially with the same release binary:

```sh
cargo build --release -p mesh-prototype --bin mesh-winner
target/release/mesh-winner --grids 16,64,128,256 --branches 1,128 --conditions cpu,indexed --validator incremental-both --timing normal --trials 10 --warmup 2 --output benchmarks/changed-region-m5-pro-normal.json
target/release/mesh-winner --grids 256 --branches 1,128 --conditions cpu,indexed --validator incremental-both --timing normal --trials 10 --warmup 2 --output benchmarks/changed-region-m5-pro-repeat.json
target/release/mesh-winner --grids 256 --branches 128 --conditions cpu,indexed --validator changed-region --timing separated --trials 10 --warmup 2 --output benchmarks/changed-region-m5-pro-separated.json
```

No agent tests, builds or other benchmark jobs overlapped these runs. All nine implementation fingerprints match across reports. Every accepted row matches the independent exact winner index, score, positions, topology and corner UVs; has one materialization/validation decision; and satisfies mode, readback, nonnegative phase timing and inclusive-envelope checks. The 264 changed-region attempts all use the local path without fallback. Neither dense storage nor FaceScan was selected in these reports; their previous capacity/search conclusions are separate controls, not new measurements here.

Keep this as an opt-in prepared-base experiment and preserve optimized full validation as the default. Validation is no longer the largest GPU stage on this fixture. Next evaluate a useful whole-surface scoring objective or an explicitly device-resident output contract, reporting host export separately and using a matching CPU policy. Reducing winner readback or moving validation onto the GPU changes the current publication contract and requires a separate correctness and performance gate. The GPU-over-CPU M1 gate remains open.
