# Dimensional junction evidence

This bundle preserves bounded independent-Y construction/recovery evidence and
the separately mandatory original-panel probe. Start with the [review and final results](verification.md), then read `manifest.json`
and each run's `summary.json`. Full milestone acceptance remains partial.
Superseded attempt summaries retain their explicit failures. Optimization is paused.

Replay a portable fixture with an already built compatible CLI into a fresh directory:

```sh
python3 scripts/verify_dimensional_junction_workflow.py \
  --fixture artifacts/dimensional-junction-modeling/fixtures/baseline/fixture.json \
  --binary target/release/mesh-cli --mode both --out artifacts/local/my-dimensional-replay
```

The driver decompresses the source into its new output directory and snapshots
the executable before running it. Gzip is evidence transport only; native format,
serialization and the 64 MiB native bound are unchanged. No executable is retained.
Target coordinates/heights are frozen for all eleven meaningful variants.
Generated IDs in source witnesses belong to that exact native revision; program
dependencies use count-checked semantic targets.
