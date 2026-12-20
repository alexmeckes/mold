# Triangular GPU baseline runner

This executable is the first triangular baseline, **not complete M0 or M1**. It compares GPU private-snapshot triangle edge splits with an independent CPU implementation. Patch storage, edge flips, polygon splits, production identity/history, GPU full validation, and certified exact GPU predicates are absent. No speedup is assumed.

This page describes the original runner. Shared-patch candidates, parallel scheduling, and static layout queries are now tested by the separate [scaling experiment](scaling-benchmark.md); the original timings below remain historical baseline evidence.

```sh
cargo run --release -p mesh-prototype -- --workload all --grid 32 --iterations 5 --warmup 1 --seed 42 --branches 1,8,32 --verify --output benchmark.json
cargo run --release -p mesh-prototype -- --workload local --grid 128 --iterations 10 --seed 42
cargo test -p mesh-prototype
```

`--grid` specifies cells per side (1–256); `--iterations` is 1–10000, `--warmup` is 0–10000, and branch counts are 1–32. Limits deliberately bound this baseline's host and device allocations. Device-specific allocation failures remain possible and are emitted as failed workload records, with a nonzero exit. Adapter startup failures go to stderr and exit nonzero. JSON is printed to stdout and optionally written to the exact output path; missing parent directories produce explicit errors.

Local splits one deterministic edge. Bulk greedily chooses at most 64 edges with disjoint incident faces. Branches hold 1/8/32 independent candidates live and perform two dependent resident edits per branch. The second request derives from the separately computed CPU expected topology, with no GPU geometry readback to choose it. All fixture selection is seeded and deterministic; seed zero is allowed. The full-copy baseline retains intermediate snapshots during each trial, so reported resident payload size is not peak process or GPU memory.

Each measured trial begins from the same uploaded immutable base. All declared warmups execute first and are discarded; every measured trial is retained in JSON, with nearest-rank median and p95. CPU splitting validates its inputs and outputs at each step. The GPU path runs provisional device checks at each step, then synchronized download and full CPU validation of the final result. These have different internal validation overhead and cannot establish a matched algorithm speedup. Branch times sum sequential execution; this is not concurrent GPU candidate scheduling. Upload/device setup, expected-result construction, and oracle/isolation checking are separate. Host wall times include waits; no timestamp-query device timing is claimed. CPU trials run before GPU trials and may affect cache conditions.

Every candidate is checked against deterministic CPU topology, positions, and corner UVs (absolute float tolerance 1e-6); the base arrays must remain exactly equal. Siblings are downloaded again after all branches complete to detect later corruption. `--verify` submits an invalid edge and checks rejection and exact base preservation. Correctness checks run during warmups too. Comparison/isolation timing includes extra validation and readback and is excluded from the reported split/download/validation timing.

Adapter metadata, relevant requested device limits, fixture/shader fingerprints, compiler version, and build profile are recorded. Transfer accounting and peak memory remain unmeasured and must not be inferred from resident payload bytes. Reports explicitly mark absent capabilities. Only the exercised adapter/backend is evidence of execution; other backends remain untested. These grid fixtures do not establish numerical robustness, resource exhaustion recovery, or production topology coverage.

Separate real-GPU integration tests cover interior UV seams, reversed non-dyadic split parameters, dependent edits, conflict rejection, unchanged signed-zero/subnormal data, and rounded-degenerate rejection. Review-added tests exercise every edge of a closed tetrahedron in both orientations and confirm a rejected edit leaves an existing branch usable. The numerical shader filter is provisional; full readback validation remains necessary. Global self-intersection checks are not implemented in this triangle prototype; the separate polygon modeling path does perform exact CPU surface-contact checks. Certified GPU predicates remain unimplemented.

## First reviewed run

Executed October 20, 2026 on Apple M5 Pro / Metal, macOS 26.6.2, Rust 1.98.1, wgpu 30.0.1, release profile. Each workload used seed 42, one warmup, five measured trials, and invalid-request verification. All six workload configurations passed reference comparison and base/branch preservation checks.

| Input triangles | Workload | Median GPU split host wall time | Median split + download + CPU validation |
| --- | --- | --- | --- |
| 2,048 | One local edit | 1.303 ms | 3.006 ms |
| 2,048 | 64-edge batch | 0.873 ms | 2.579 ms |
| 2,048 | One two-edit branch | 1.712 ms | 3.247 ms |
| 2,048 | Eight two-edit branches, sequential | 18.802 ms | 31.988 ms |
| 2,048 | 32 two-edit branches, sequential | 56.174 ms | 107.838 ms |
| 32,768 | One local edit | 10.282 ms | 30.341 ms |

Raw trials, p95, CPU reference timings, and manifest: grid 32 results (`benchmarks/apple-m5-pro-grid32.json`, archived), grid 128 local results (`benchmarks/apple-m5-pro-grid128-local.json`, archived). Timings exclude setup/upload, independent oracle comparisons, and the extra isolation downloads as described above. There is no native document or durable commit in this prototype. These are initial measurements, not a scaling or speedup gate: validation work differs between paths, only one adapter was tested, and no competing layout exists yet.

Review validation passed `cargo fmt --all --check`, strict workspace Clippy, and 16 workspace tests, including five real-GPU integration tests. Review fixes covered reversed-edge interpolation, bounded fixture/CLI inputs, empty-batch semantics, bit preservation outside edits, dispatch capacity checks, and explicit benchmark limitations.

**Decision:** retain this implementation as the correctness/measurement baseline; do not select a production topology layout yet. Next compare packed half-edges against patch connectivity, replace the serial scan and whole-mesh request matching in the experimental path, and measure shared-patch candidates with actual parallel scheduling. Certified numerical handling and equivalent validation coverage are required before claiming the M1 scaling gate.
