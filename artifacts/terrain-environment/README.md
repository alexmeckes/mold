# Terrain and environment modeling evidence

**Passed on explicit reference and Apple M5 Pro / Metal. Optimization remains paused.**

- [Interactive preview](workflow/viewer.html), [baseline image](baseline-preview.png), [changed-terrain image](changed-preview.png).
- [Exact workflow report](workflow/summary.json), [verification details](verification.md).
- [Terrain API guide](../../docs/terrain-modeling.md), [workflow guide](../../docs/environment-hillside.md), [tree controls](../../docs/tree-controls.md).

Both frozen terrain cases preserve a level cottage floor while rebuilding the
foundation underside, entry steps, terrain-following strip and rigid tree placements.
Source meshes, resolved assemblies and four paired closed/open GLB exports agree
exactly between CPU and Metal. Topology planning and validation remain CPU work;
support and clearance inspection remain CPU diagnostics.

| Case | Parts | Instances | Max path vertex/centroid error | Max sampled root gap | Metal checkpoint bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| baseline | 55 | 117 | 1.06e-07 m | 0.080599 m | 60,954,877 |
| changed | 56 | 118 | 1.65e-07 m | 0.082495 m | 61,647,944 |

Native files and full JSONL exchanges are retained as `.gz`; decompress native files
before loading them. Redundant pretty-printed protocol arrays are omitted from the
artifact copy; [recording layout and hashes](workflow/recording-layout.json) identify
the equivalent retained JSONL. Original local outputs were not modified.

The accumulated replacement history exceeds the unchanged **64 MiB checkpoint
limit**. Single-case checkpoints fit; live undo/redo is verified before loading a
fresh equivalent changed-scene checkpoint. This is not history pruning or a larger
storage budget. Baseline evidence is reused with exact recipe/binary checks and
[file hashes](workflow/gpu/baseline/baseline-reuse.json).
