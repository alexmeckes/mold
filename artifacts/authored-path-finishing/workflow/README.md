# Authored-path finishing workflow evidence

The paired [workflow summary](summary.json) passed on explicit CPU reference and Apple M5 Pro / Metal. [Exact comparison](comparison.json) covers all 20 complete meshes and GLB byte streams, including individual scalar controls, native-reopened derived finishes and fixed-region quality meshes. CPU topology/publication and represented-triangle intersection queries remain distinct from Metal recipe construction. Optimization remains paused.

The frozen CLI SHA-256 is `dc69f1cd424c909060bda385a60e48916e3462b8e6ff233fd5702038a0c2f903`. No executable is retained. The original command ran from `/Users/alexmeckes/Documents/ChatGPT/geometry`:

```sh
python3 scripts/verify_authored_path_finishing.py --mode both --binary artifacts/local/authored-finishing-cli-snapshot-20261025-d/mesh-cli --out artifacts/local/authored-finishing-final-both-1
```

The [full recipe](program.jsonl), [executed driver](driver-sources/verify_authored_path_finishing.py), imported driver sources, per-executor reports and protocols are retained. All original successful output files are copied losslessly. Detailed JSON files at least 256 KiB use deterministic gzip; the top-level summary remains readable JSON; [files.json](files.json) records every original and retained byte count and SHA-256. GLBs and HTML viewers are exact byte copies. Decompress native checkpoints into a fresh ignored directory before reopening; retain their full parameterized recipe when deriving shell and subdivision.

The early [focused downstream probe](focused-probe/summary.json) independently passed baseline and combined changed full recipes before the final acceptance reached recovery.

[Retention audit](retention.json) records native sizes, command, input hashes and adapter. See the parent verification report for independent quality interpretation and visual/export validation. Fixed physical regions retain all mean, RMS and worst errors, including regressions. These finite samples do not establish continuous extrema or a performance advantage.
