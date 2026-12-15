# Reproduce the overnight engine comparison

Run these seven workloads with the pre-run and final release executables. The [recorded run](../reproduction.json) identifies both binaries by SHA-256 and gives their paths on the original host. The driver checks hashes for the public SDK, benchmark scripts and input fixtures. It extracts the 62-module hatch from the recorded archive and verifies the native document’s checksum before use. [Input manifest](manifest.json)

From the repository root, set `BASELINE_CLI` and `FINAL_CLI` to the two executable paths. Each run uses a fresh directory under `artifacts/local/`.

```sh
driver=benchmarks/overnight-modeling-2026-12-05/final-cumulative/reproduce/run.sh
bash "$driver" --verify-only
run_dir=$(mktemp -d artifacts/local/geometry-comparison-XXXXXX)
bash "$driver" "$BASELINE_CLI" "$FINAL_CLI" "$run_dir/results"
```

| Workload | Measured groups | Executed work |
| --- | ---: | --- |
| Four-hole mounting plate | 8 paired runs | Resize, check geometry and replay |
| Four modeling assets | 7 repetitions | Inspect mesh quality, check contacts, reload native history |
| Two precise archives | 7 paired runs | Load, save and replay the old solid and canopy |
| Precise shell | 7 paired runs | Make 12 edits per process |
| Modular hatch | 7 paired runs | Make 16 width edits per process |
| Published surface reads | 7 paired runs | Query the forearm and head and run a geometry measurement |
| Six-port flange | 7 paired runs | Construct and edit the capped sweep |

The output directory contains a linked index, a log and raw timing summary for each workload. `commands.json` gives the exact arguments. `reproduction.json` records both executable hashes and which suites completed. Independent suites continue after a failure, and the driver returns a nonzero exit status if any failed.

Run the six independent modeling checks with the final executable. Both the CPU reference and Metal executor are required. Each check compares the complete physical report with its recorded result, including signed zero in floating-point attributes.

```sh
python3 benchmarks/overnight-modeling-2026-12-05/final-cumulative/modeling/run.py \
  --binary "$FINAL_CLI" --out "$run_dir/modeling"
```

Generate the timing table after the seven workloads finish. The summary checks executable hashes, retained fixtures, sample counts and medians against the recorded rows.

```sh
python3 benchmarks/overnight-modeling-2026-12-05/final-cumulative/summarize.py \
  --run "$run_dir/results" --out "$run_dir/report" \
  --baseline-bin "$BASELINE_CLI" --final-bin "$FINAL_CLI"
```
