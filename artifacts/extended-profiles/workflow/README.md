# Recorded panel geometry and bounded native persistence

This retains the completed geometry stages from
`artifacts/local/extended-profiles-final-20261024`, run on the frozen CLI
`2c80aca9af837e7da590d026d8ec53f91aef446d51b00a47817e1ba1dd51bfe7`.
The original driver is `executed-driver.py`, and `program.jsonl` is its exact input.
Both explicit-reference and actual Apple M5 Pro / Metal executors built source,
closed border, variable oblique reinforcement, boundary outlet, directional shell
and smooth finite-subdivision stages. The final surface has 7,720 quads.

Root independently compared **nine complete mesh pairs** (six baselines plus
three Y edit/native states) and **seven GLB pairs** byte for byte. All matched.
`retention.json` lists these comparisons and every retained original file/hash.
The fourteen GLBs separately pass Khronos validation with zero errors/warnings.
The Y stage completed ID-independent pole/depth changes, exact regenerated depth,
preview/discard, replay, full native-payload rollback, undo/redo and continuation.

**This original driver run did not pass its final persistence step.** Saving the
subdivided document and its retained history rejected with
`checkpoint exceeds 64 MiB bound`. The final native file was not written. This is
a persistence/resource limit, not a geometry or GPU failure. The separate recovery
audit tests an editable lower-resolution authoring checkpoint and derives the
finished asset after reopening; consult the parent verification report for that
result. No storage bound or geometry tolerance was raised.

Large JSON files are deterministic gzip; other files are copied byte-exact.
Decompression yields the original hashes in `retention.json`. Historical protocol
paths name their original output locations and are evidence, not rerunnable scripts.
The checked-in current driver describes the supported authoring/derived-asset flow.
New runs must use fresh ignored output directories.
