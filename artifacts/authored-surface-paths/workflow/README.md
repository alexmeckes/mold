# Authored surface-path workflow evidence

Two complete frozen runs passed on explicit CPU reference and Apple M5 Pro / Metal.
[Independent comparison](comparison.json) verifies all eight complete meshes and eight GLB byte streams exactly,
identical input hashes, all five finite quality grids, and both successful run summaries.

The acceptance CLI SHA-256 is `3d208b4a28fc23d23685f34bc0ab31e9a294ab6d1af2f417aab6bd89733b8b0b`. The root verification report records its
metadata-only difference from the final discovery CLI. No executable is retained here.
CPU topology planning/publication and intersection queries remain distinct from Metal recipe construction.
These records establish bounded construction, with no optimization or general smoothness claim.

The original commands ran from `/Users/alexmeckes/Documents/ChatGPT/geometry`:

```sh
python3 scripts/verify_authored_surface_paths.py --mode reference --binary artifacts/local/authored-path-api-tuning-current-t_93uasz/mesh-cli --out artifacts/local/authored-path-reference-final-1
python3 scripts/verify_authored_surface_paths.py --mode gpu --binary artifacts/local/authored-path-api-tuning-current-t_93uasz/mesh-cli --out artifacts/local/authored-path-gpu-final-1
```

[Reference summary](reference-run/summary.json), [Metal summary](gpu-run/summary.json),
[full recipe](reference-run/program.jsonl), and [executed driver](reference-run/executed-driver.py)
retain the original inputs. Each run also contains its imported driver sources.
Choose a fresh ignored output directory for any rerun; historical absolute paths are evidence.

All original output files are preserved. JSON files at least 256 KiB are losslessly gzipped;
[files.json](files.json) records original/retained paths, byte counts and both SHA-256 values.
Decompress native files into a fresh `artifacts/local/` directory before loading them.
GLB files and standalone HTML viewers are byte-for-byte copies.

| Executor | Baseline authoring checkpoint bytes | Changed checkpoint bytes |
| --- | ---: | ---: |
| reference | 16,298,974 | 33,789,282 |
| gpu | 16,300,894 | 33,793,122 |

The authoring cage has 678 faces, its 0.0625-thickness directional shell 1,436,
and its finite subdivided finish 5,744. Both native cages reopen, restore their complete
parameter maps, and derive the full finish. All saved finishes pass represented-triangle intersections.
Finished shells/subdivision remain derived assets; the unchanged native limit is 64 MiB.

The five fixed 17-by-17 grids compare one actual open-cage subdivision with the same
represented authoring cage. The largest sampled deviations occur at the shared junction:
height 0.184719, normal 33.3176 degrees. Mean/RMS/worst values remain in the reports;
finite samples do not establish continuous extrema or an analytic smoothness guarantee.
