# Recorded finite end and shoulder quality

This preserves the successful 2026-10-24 run from
`artifacts/local/extended-end-quality-20261024-3`. The original `report.json`,
`kernel-tests.log`, and all sixteen cage/subdivision mesh snapshots are retained.
Large mesh JSON files use deterministic gzip (level 9, zero timestamp, empty
embedded filename). `retention.json` records the original and stored byte counts
and SHA256 hashes; decompression reproduces the original bytes exactly.

The recorded invocation was:

```sh
python3 scripts/verify_extended_end_quality.py --out artifacts/local/extended-end-quality-20261024-3
```

The driver ran `cargo test --locked --release -p mesh-model --test
extended_end_review -- --nocapture`, with `CARGO_PROFILE_RELEASE_LTO=off` and
`MESH_EXTENDED_REVIEW_OUT` set to that fresh directory. One kernel test passed.
Execution was explicitly the mesh-model CPU reference evaluator followed by one
actual kernel Catmull–Clark pass with unchanged f32 bounds. No GPU executor,
shell/bend composition, analytic limit surface, or performance was measured.
Recorded commands describe this historical run; a new attempt needs a fresh
ignored output directory.

The physical target is the same piecewise transverse profile multiplied by a
Hermite end fade: depth magnitude 0.25, floor/outer half-widths 0.25/0.3125,
wall knot (offset 0.03125, depth magnitude 0.1875), taper length 0.25, zero end
slopes, floor collar 0.09375 and shoulder collar 0.03125. Both positive ribs and
negative channels were measured. `baseline` is the old blended policy,
`extended` is the new aligned policy, `supported` adds a shoulder collar row,
and `pole` changes the pole control as specified by the retained test input.
All use zero cap inset rows.

**Correction to an unchanged raw label:** the report's `comparison` text says
“extended triangulated cap.” This aligned fixture actually retained the structured
grid cap. That historical label is stale; it does not describe the final fixture's
selected topology. The raw report and exact hashed driver are preserved unchanged.
This report does not measure the separate oblique six-quad cap.

For the positive rib's lower retained floor, baseline and aligned extended results
are identical: normal error RMS **5.442582959453764°**, maximum
**21.315562144089608°**, and height error RMS **0.010485597376718869**.
The corresponding mesh snapshot hashes also match. The pole variant changes
this region's RMS normal error to **5.488523263788758°**, while reducing the
maximum slightly to **21.281072075404186°**.

The added row improves the right straight shoulder's sampled mean errors but
worsens extrema and variation:

| Metric, positive rib | Baseline | Added shoulder row |
| --- | ---: | ---: |
| Height error RMS | 0.00681114415720173 | 0.0039241573751519045 |
| Maximum height error | 0.02197265625 | 0.016406258400004342 |
| Normal error RMS, degrees | 27.36619040738154 | 22.714722792680273 |
| Maximum normal error, degrees | 56.310070673448635 | 67.38018701804762 |
| Normal variation RMS, radians/unit | 47.533492525956625 | 58.43534376461485 |
| Maximum normal variation, radians/unit | 319.8263157114222 | 394.85332394714567 |

These are finite triangulated samples and physical normal stencils, not continuous
extrema or a guarantee of universal smoothing. The full report retains both signs,
all named regions, and the pole tradeoffs rather than selecting only improvements.

`inputs/` contains byte-exact, SHA256-checked available source/test/toolchain
snapshots. The original circuit source is represented by its recorded hash only:
current source acquired a later circuit output-role alias fix. This run therefore
records frozen geometry evidence before that fix; it does not certify the final
CLI's output-role publication. The separately recorded final workflow audit covers
that later CLI. The report's complete original source/input hash map remains
unchanged, and `retention.json` identifies the missing historical source snapshot.
