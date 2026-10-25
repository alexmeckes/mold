# Final GPU gate

The full gate passed on the frozen final source with `CARGO_PROFILE_RELEASE_LTO=off`: formatting, Python runner tests, strict workspace all-target Clippy, release build, workspace tests, reference smoke and actual GPU smoke.

- Rust: **1,744 passed, 0 failed, 1 ignored** across 390 suite result lines. The ignored case is the manual Metal copy-before-compute timestamp diagnostic.
- This gate's Python step: **66 passed**. The later, separately retained [final Python run](../final-python/summary.json) passed **67** after workflow scripts settled. Counts come from their respective raw logs.
- Reference smoke: `explicit-reference`, 22 requests. GPU smoke: **Apple M5 Pro / Metal**, 22 requests; complete mesh equality with reference. GPU construction retains CPU logical planning/publication validation.
- Final CLI SHA-256: `653b35830a7854406a5c7f86460ef59b874cc19d85d98db5eb3d0cad820c9a72`. Crate and runner input manifests were unchanged during this gate.

See [machine-readable counts and executors](run-summary.json), [runner summary](check/summary.json), [commands](command.json), [raw workspace log](check/tests.log) and [raw runner log](runner.log). The Python unit log's printed smoke labels come from mocked runner tests; actual GPU evidence is [the GPU smoke report](check/gpu-smoke/report.json) and the [focused GPU log](../focused/gpu/tests.log).

Large JSON evidence is losslessly gzip-compressed. The [retention index](../retention-index.json) records original and retained sizes/hashes. Logs retain actual machine paths and commands. No executable is included. The metadata-only acceptance/final binary distinction is documented in [build manifests](../build-manifests/README.md). These checks record correctness and recovery; optimization remains paused.
