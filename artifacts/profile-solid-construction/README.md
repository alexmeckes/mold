# Profile solid construction evidence

The three modeling primitives are implemented and their bounded regression checks
pass. **Workflow acceptance is partial.** Drafted, stepped and original hollow
enclosure cases pass all frozen gates on CPU and Apple M5 Pro/Metal. Simultaneous
wall/height/draft regeneration on the additional enclosure misses its volume gate.

| Case | Baseline / regenerated volume target | Result on both executors |
| --- | --- | --- |
| Drafted extrusion | 348.375 / 451 | Passed |
| Stepped extrusion | 418.25 / 488.125 | Passed |
| Original hollow enclosure, wall edit | 134.84375 / 155.09375 | Passed |
| Hollow enclosure, combined controls | 134.84375 / 171.6875 | Regenerated volume fails |

The failing result measures 171.6874958566494: error about 4.14335e-6 against the
unchanged 2e-6 gate. Its maximum point error is 3.178914393942023e-7, within the
position gate. Topology, fields, charts and transaction recovery pass.
The [exact-arithmetic diagnostic](precision-diagnostic.json) confirms every output
point equals the nearest f32 representation of the independent original target.
Inputs and tolerances were not changed.

All eight baseline/regenerated meshes and four final GLB exports match exactly
between CPU and Metal. Equality does not turn the failed volume gate into acceptance.
See the [final workflow report](workflow/summary.json) and
[root verification](verification.md). The final driver exits nonzero and explicitly
records acceptance_complete=false.

Root checks pass **136 distinct focused Rust tests**, including actual GPU tests,
**179 Python tests**, formatting, strict workspace Clippy and reference smoke.
The complete workspace runtime suite was not rerun. Optimization remains paused.

Large JSON/protocol files are losslessly compressed; files.json maps original
paths to retained paths and records uncompressed hashes. No binary is committed.
Earlier milestones remain unchanged.
