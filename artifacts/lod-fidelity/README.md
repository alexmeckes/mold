# LOD fidelity controls — 2026-11-07

The opt-in Rust controls work, but these two recipes do not establish a default
reduction quality improvement. Legacy behavior remains the default. Full numeric
results, source/archive hashes, executable hashes, policies and exact-count
checks are in [comparison.json](comparison.json). See the
[contract](../../docs/lod-fidelity.md) for metric scope.

Both attempts use the same frozen source meshes, QEM/quad-aware methods,
displacement bounds, protected attributes, triangle counts and sampled quality
screen. Normal weight is 1; normal deviation limit is 45 degrees and UV stretch
limit is 2. Only the second attempt's UV ranking weight changes, from 1 to 0.01.
The legacy baseline enables report-only measurements, which do not change its
ranking or guards.

| Asset / metric | Legacy | UV weight 1 | UV weight 0.01 |
| --- | ---: | ---: | ---: |
| Pod triangles | 180 | 180 | 180 |
| Pod maximum surviving-triangle normal change | 19.891° | 18.951° | 9.888° |
| Pod maximum **finite** UV stretch | 4.397 | 1.220 | 1.897 |
| Pod unbounded UV charts | 2 | 0 | 0 |
| Pod maximum sampled surface distance | 0.045626 | 0.094936 | 0.054163 |
| Pod maximum sampled normal deviation | 40.886° | 36.508° | 38.259° |
| Pod existing quality screen | pass | fail: distance | fail: distance |
| Housing triangles | 324 | 324 | 324 |
| Housing maximum finite UV stretch | 1.503 | 1.000001 | 1.503 |
| Housing RMS log UV stretch | 0.065043 | 0.000000170 | 0.060531 |
| Housing existing quality screen | pass | fail: triangle shape | pass |

The distance limit remains 0.05 source units. The housing's sampled surface
distance stays at approximately 3.93e-8 in every run. Its source contains
rank-deficient UV charts: 108 survive the legacy and lower-weight reductions;
120 survive the weight-1 reduction. These are excluded from UV summaries and
counted explicitly. Deleted triangles are also outside the local correspondence
metrics. Thus neither a good finite UV summary nor a local normal limit certifies
whole-surface fidelity.

Every generated result is valid, reaches its exact target, passes the exact
protected-field audit and roundtrips through the native representation exactly
(f32 fields bit-exact; other fields type/value-exact). Sources remain unchanged.
No failed quality screen is promoted to acceptance.

## Verification

Sol 6.1 agents implemented the model, contract tests and comparison driver; the
parent reviewed the metric math and lineage and ran the checks on the CPU:

- Release CLI build with the pinned toolchain, `--locked` and
  `CARGO_PROFILE_RELEASE_LTO=off`: passed.
- `cargo test --locked --release -p mesh-model --test lod_fidelity --test lod_quality --test lod_diagnostics --test lod_assessment`: 32 passed.
- `cargo test --locked --release -p mesh-model --lib game::derived::quality::fidelity::tests`: 2 passed.
- Live `describe_command` and `schema`: all five new controls exposed.
- Both asset runs: explicit reference sessions, CPU asset derivation, fixed
  4096-sample/2,000,000-triangle-test budgets and the unchanged five-part screen.
- Scoped Rust formatting, Python syntax, documentation links and diff whitespace:
  passed. Full workspace tests, Clippy and GPU checks were not run.

Raw requests, meshes, checkpoints, attribute/quality reports and synchronized
source/legacy/candidate viewers are disposable local outputs:
`artifacts/local/lod-fidelity-w2i6k5nr` (1/1) and
`artifacts/local/lod-fidelity-dckp3nsb` (1/0.01). The retained summary is small;
the frozen source archive is reused rather than duplicated.

Visual review was **not run**: CUA reported that local browser use is disabled
in Work settings. No screenshots or visual acceptance are claimed. The next
quality gap is whole-surface distance and triangle-shape control during
reduction, since local normal/UV improvements alone can regress those metrics.
