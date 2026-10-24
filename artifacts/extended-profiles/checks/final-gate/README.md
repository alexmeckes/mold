# Final workspace gate

`summary.json` records the successful `python3 scripts/check.py gpu --out
artifacts/local/extended-profile-final-gate-20261024` invocation on 2026-10-24.
The pinned toolchain and unchanged Cargo.lock were used, with release LTO off.
Root executed this gate: formatting, all 54 Python tests, strict workspace Clippy,
release CLI build, all workspace Rust tests, reference protocol smoke and actual
Apple M5 Pro / Metal smoke with exact reference-mesh comparison passed.

`test-counts.json` sums the 385 test-batch result lines in `tests.log`: **1,707
passed, zero failed, one ignored**. The ignored test is the existing manual Metal
copy-before-compute timestamp diagnostic, unrelated to this modeling milestone.

The gate started after the geometry and API implementation were frozen. Its test
build preceded a discovery-only addition of `mouths` and `support_N` to documented
vertex/edge roles; the [final API audit](../final-api/README.md) executes the latest
CLI and checks those listings plus the complete example on reference and Metal.
The native workflow Python driver was also strengthened while this gate ran; all
54 Python tests were rerun after that driver froze, in
[final-python-tests.log](../final-python-tests.log). Native continuation has its
own separately recorded real-executor audit.

`retention.json` records exact original and stored hashes. Large JSON records are
losslessly gzip-compressed. No executable is checked in. Earlier partial gates
are not used as the final result. Optimization remains paused.
