# Paired surface topology workflow

Start with [summary.json](summary.json), [comparison.json](comparison.json),
[retention.json](retention.json) and [the verification report](../verification.md).
The final run uses exact compact original-source references and the final CLI;
all CPU/Metal geometry/export pairs agree. Quality is measured with regressions,
separately from structural acceptance.

`focused-probe/` preserves the preceding completed full-reference CPU probe.
`compact-reference-initial/` preserves the baseline proof and the allocation-only
changed-probe mismatch; `compact-reference-checkpoint/` is the accepted replay
with literal baseline/changed equality and both native saves. These are explicitly
separate from the successful final paired run.

Large JSON files are losslessly gzip-compressed; HTML and GLB bytes are unchanged.
`files.json` maps retained paths and hashes to original files. To inspect a JSON
archive, decompress a copy into a fresh ignored `artifacts/local/` directory.
Do not run recorded drivers over this retained directory. Re-run the current
`scripts/verify_surface_topology_transitions.py` into a fresh local output path.
The retained driver sources, enriched recipe and binary/source hashes identify
the original execution; the binaries themselves are not checked in.
