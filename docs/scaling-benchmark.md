# Scaling benchmark continuation

The recorded results below predate indexed branch incidence. The current engine defaults to indexed lookup; the [incidence experiment](incidence-benchmark.md) retains an explicit same-build scan control and compares both against the winner-only CPU policy. Historical reports remain unchanged.

Run release mode (debug timings are ineligible):

```sh
cargo run --release -p mesh-prototype --bin mesh-scaling -- \
  --grids 16,64,128,256 --branches 1,8,32,128 --trials 5 --warmup 1 \
  --seed 17 --patch-size 64 --output benchmarks/scaling.json
```

Patch size is configurable as 32, 64, or 128; repeat the same matrix at each size for sensitivity. The bounded parser accepts subsets of those grid and branch sizes, up to 100 measured trials and 10 warmups. Start with a small subset on an unfamiliar adapter. GPU allocation limits may reject large conditions; failures remain in the trial records and make the condition ineligible. Do not discard them when reporting a favorable subset. Default is three trials; five or more is preferred. p95 uses nearest rank and is a coarse maximum at five samples.

Each candidate starts from the same immutable grid. Branches vary the interpolation parameter (.25, .5, .75) on one common edge, then split the child edge `[original_endpoint, first_new_vertex]` at .5. The second edit is dependent. Each branch owns its result; output equality against an independent face-oriented reference checks every position, triangle ordering and corner UV, including untouched geometry. This equality also checks sibling isolation. The driver records the extra oracle and crosscheck wall time outside the comparison totals.

Five conditions run in deterministically shuffled order for each trial: optimized CPU sequential, dense GPU batched, dense GPU sequential, shared-patch GPU batched, and shared-patch GPU sequential. Grid order is shuffled too. Warmup runs use the same paths and remain in the raw report with `phase: warmup`. Summaries use measured rows only, but any warmup failure also invalidates eligibility. A failing layout or branch trial does not stop the matrix; the program writes the report then returns a nonzero exit status if any trial failed. GPU sequential calls use the same engine, mode and requests, one branch at a time. Both GPU modes run the same shader algorithm. Dense mode copies face patches, while both modes reuse immutable base positions; this is not a claim of fully duplicated position storage.

`total_ms` spans required candidate allocations, execution, status synchronization, dense output materialization, geometry readback and full CPU validation of every final mesh. The CPU condition clones each candidate mesh, performs two edits via cached incidence plus a small changed-face set, and runs the same full final validator once. It does not run the reference API's full input/output validation at every edit. Immutable incidence is shared; no adjacency map is cloned per branch. This single-thread CPU baseline is independent of GPU output. A parallel CPU implementation has **not** been measured, so GPU/CPU ratios must explicitly name the optimized single-thread baseline.

Immutable CPU/GPU preparation and context creation appear separately. They are excluded from steady-state totals; for a cold workload add the appropriate setup cost. For N independent repetitions over one immutable source, amortized preparation is `setup_ms/N`; the JSON does not silently amortize it. GPU engine preparation includes cached pipeline creation; trial totals use those same cached pipelines for both batched and sequential conditions. Query-layout preparation is a separate experiment. `layout_common_setup_ms` reports shared source validation/incidence construction; each layout's `setup_ms` includes that common cost plus its own construction/upload/completion cost, representing standalone construction. Do not sum both standalone costs to estimate the joint comparison: the common work only occurred once; `layout_prepare_wall_ms` gives actual joint wall time.

The manifest captures the build profile, compiler version, wgpu dependency pin, device limits, trial configuration and compile-time shader source hashes. Hashes use explicitly labeled FNV-1a 64-bit for reproducibility, not cryptographic verification. JSON stage serialization occurs after the total timer stops.

Stage measurements are host wall-clock times, not shader timestamps. `resident_compute_host_ms` includes preparation/dispatch/status readback and cannot establish an end-to-end win. `materialize_readback_validation_ms` includes materialization and full validation. Buffer allocation sizes are measured from explicit API allocations; peak fields estimate simultaneously live application buffers and exclude driver allocations, GPU caches, CPU outputs and independent oracle storage. Readback and upload byte counts describe explicit transfers. Sequential stage records are per call: sum transfer/work times, but take the maximum live buffer footprint, rather than summing peak memory over calls.

The static layout comparison sends identical 1,024 deterministic edge queries through both actual layouts and compares canonical incident face IDs. Internal query order alternates across calls. Source construction/upload/completion costs and resident bytes appear separately, as does CPU key resolution. Query runs include query upload, GPU work, readback and synchronization. A query lookup win is not evidence of a mutation win.

A winning end-to-end claim requires every trial to pass, matched branch semantics and final validation, and improvement in total median/p95 across the specified workload. Report losing cases alongside winning ones. A favorable resident-buffer footprint or dispatch time supports only that narrower claim until a resident downstream workflow is implemented and measured. Report setup, capacities and sample count with ratios; conclusions from a single smoke trial are not scaling evidence.

## Reviewed results — October 20, 2026

**There is a measured memory advantage and a GPU batching advantage, but no end-to-end GPU win over the prepared single-thread CPU baseline in these runs.** Shared patches also do not consistently beat dense GPU storage in total latency. Full materialization and CPU validation dominate the larger workloads.

Hardware: Apple M5 Pro / Metal, macOS 26.6.2; Rust 1.98.1, wgpu 30.0.1, release builds. All cases use seed 17, one retained warmup and five measured trials per condition, with condition order shuffled. Tests and other GPU benchmarks were not run concurrently with these measurements. This is one development machine, not a controlled cross-device study; five-sample p95 is only the maximum observed sample.

Median total milliseconds, including final materialization, readback, and the same full CPU validator once per candidate:

| Source triangles | Branches, two edits each | Prepared CPU, single thread | Dense GPU, batched | Shared GPU, batched | Shared GPU, sequential |
| --- | --- | --- | --- | --- | --- |
| 512 | 32 | 7.32 | 8.12 | 8.86 | 32.87 |
| 8,192 | 32 | 131.59 | 135.23 | 137.93 | 178.16 |
| 32,768 | 32 | 546.99 | 563.26 | 566.88 | 625.08 |
| 8,192 | 128 | 515.43 | 525.73 | 534.88 | 689.10 |
| 131,072 | 8 | 560.73 | 570.69 | 568.65 | 589.62 |
| 131,072 | 32 | 2,259.66 | Capacity rejection | Capacity rejection | 2,396.74 |

The small 32-branch workload gains **3.71×** from batched versus sequential shared-GPU scheduling, including all required final validation. That gain shrinks to **1.10×** at 32,768 triangles because validation and materialization grow with total output size. The batched GPU still loses to the CPU baseline: for example, shared GPU is about 3.6% slower at 32,768 triangles × 32 branches. Its p95 is also worse there: 588.15 ms versus CPU 550.82 ms. A parallel CPU baseline remains unmeasured.

### Memory and capacity

At 32,768 triangles × 32 branches, 64-face patches:

- Dense private candidate buffers: **37,825,024 bytes**.
- Shared private candidate buffers: **601,600 bytes**, a **62.9× reduction**.
- Estimated application-buffer peak including shared base, output and staging: **127,506,348 → 90,282,924 bytes**, only **1.41× lower**.

At 131,072 triangles × eight branches the private-buffer reduction reaches **251×**. This is a useful storage scaling result: private shared-candidate capacity is bounded by the touched patch allowance rather than the whole source mesh. Materializing every candidate reintroduces storage proportional to source size times branch count.

The 131,072-triangle × 32-branch batched cases are deliberately retained as failures. Dense private storage needs a 151,267,840-byte binding; shared mode reaches a 176,368,512-byte materialized-output binding. Both exceed the configured **134,217,728-byte storage-buffer binding limit**. All six attempts per failed condition, including warmup, reject before publication. Sequential execution succeeds. The current API checks the full-output capacity during evaluation, so small shared candidate storage does not yet unlock these larger batched outputs. Chunked materialization or explicitly requesting larger supported limits is needed; the adapter's hardware maximum was not measured. The separate 512 MiB application-buffer budget also remains in force. A memory advantage must not be reported as successful capacity scaling beyond the tested configuration.

### Connectivity layout and patch size

The static query experiment does **not** establish a consistently faster layout. Upload/dispatch/readback latency dominates 1,024-edge query batches, with mixed medians and tails. At 32,768 triangles, the packed half-edge connectivity occupies **1,837,072 bytes** versus **2,648,068 bytes** for 64-face patch connectivity with local maps and halos—about 44% more for the patch representation. These counts exclude common positions and UVs.

This query representation is separate from the copy-on-write candidate experiment. Cheap patch copies do not prove that patch-local incidence should replace packed half-edges everywhere.

The 8,192-triangle × 32-branch sensitivity runs at patch sizes 32 and 128 both pass, and neither beats its CPU baseline. Shared private allocation is 306,688 / 601,600 / 1,191,424 bytes for patch sizes 32 / 64 / 128. Across separate runs, total shared-GPU medians are 135.41 / 137.93 / 134.13 ms; the small timing differences and differing tails do not justify selecting a production patch size.

### Evidence and decision

Raw manifests, all warmup/measured trials, stage timings, p95, failures, and source fingerprints:

- Main 16/64/128 grid matrix, patch size 64 (`benchmarks/scaling-m5-pro-p64.json`, archived).
- 128-branch run (`benchmarks/scaling-m5-pro-128branches.json`, archived).
- Large mesh and capacity failures (`benchmarks/scaling-m5-pro-large-capacity.json`, archived).
- Patch size 32 (`benchmarks/scaling-m5-pro-p32.json`, archived) and patch size 128 (`benchmarks/scaling-m5-pro-p128.json`, archived).

Review removed artificially slow dense lookup/copying, moved pipeline construction into setup, fixed upload completion accounting, removed report serialization from timed regions, corrected peak estimates, and preserved failed warmups. Independent tests cover all eight private patch slots, four dependent steps, mixed valid/invalid branches, seams, unchanged bits, and repeated downloads. No production topology layout is selected, and the full M1 scaling gate is not achieved.

Final validation: 27 workspace tests pass, including real Metal integration tests; workspace formatting, strict Clippy, documentation links, and saved-report integrity checks pass.

Keep the shared candidate storage and batched scheduler. Next measure a resident selection workflow that scores candidates, materializes only the selected result, and validates it before acceptance. Compare against a CPU implementation with the same selection and validation policy, not the current validate-every-candidate baseline. Also add chunked output and certified incremental validation; reducing the duplicated full-mesh work is more promising than choosing a layout from these noisy static-query timings.
