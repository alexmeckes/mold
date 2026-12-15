# Native bulk edit development

Four scripted diagnostic edits reopen the **original** confirmation sources, edit
their vertices in one ordinary transaction and re-export the native mesh.
The three previously timed-out revisions and the conduit all pass the original
geometry grader on independent reopen. The comparison suite and its failed
stage scores remain frozen.

| Source | Existing vertices | Reference edit, seconds |
| --- | ---: | ---: |
| Conduit | 2,400 | 7.26 |
| Terrain | 5,551 | 14.30 |
| Creature hood | 4,609 | 10.47 |
| Cloth | 3,201 | 7.31 |

Each time covers the source inspection and edit call on the shared development
machine. It excludes editing-script authorship, native save, export and grading.
Run the diagnostic from the workspace root with a fresh output directory:

```sh
python3 benchmarks/agent-modeling/bulk-edit-development/replay.py --binary target/release/mesh-cli --out artifacts/local/bulk-replay-new
```

[Per-case hashes, reopens, distances and timing](replay-2026-11-05.json) ·
[Metal/reference equivalence smoke](gpu-check-2026-11-05.json) ·
[Fresh-agent development retest plan](retest-2026-11-05/plan.json)

## Fresh-agent development retest

The first two cases with missed revisions in the frozen order were repeated
with fresh Sol 6.1 medium contestants, the new authoring SDK and the same native
Blender route. All eight stages and their independent native re-exports passed.

| Case | Kernel build + edit (seconds) | Blender build + edit (seconds) |
| --- | ---: | ---: |
| Cloth | 114.6 + 75.8 | 52.3 + 47.9 |
| Terrain | 157.2 + 94.9 | 57.1 + 50.1 |

The new native edit recovered both missed revisions. Blender remained faster
on each matched pair. These previously disclosed briefs are development evidence.
Other work, including compilation, ran on the shared machine.
[Timings](retest-2026-11-05/scorecard.json) · [Artifacts](retest-2026-11-05/)

## Reference validation time

On a 25 × 25 wavy grid, median time to import, map vertices and export fell
from 1.501 s to 0.248 s. On a warped 32 × 16 torus it fell from 1.416 s to
0.251 s. The candidate can prove that some pairs of adjacent ordinary faces
touch only at their shared vertex or edge before running the full contact test.
Each case used three runs per binary with alternating order on a shared machine.
OBJ bytes agreed in every run. All nine quality controls agreed. The candidate
also includes the modeling interface additions. These timings measure the two
kernel snapshots and exclude agent time and Blender.
[Raw times](contact-retest/all-results.json) ·
[Results and binary hashes](contact-retest/comparison-summary.json) ·
[Control and response comparisons](contact-retest/response-comparison.json)

## Editable formula development retest

With the curved surface and its dimensions saved in the native program, a fresh
kernel agent built and revised the cloth in **130.7 s** (66.5 + 64.2). A fresh
Blender agent took **103.5 s** (54.6 + 48.9). Both tools passed independent
geometry grading and native reopening for both stages. The kernel edit changed
only the stored wave amplitude, from 0.09 to 0.14 m. It regenerated the mesh
from the same native program and base. The agent explicitly retired undo history
in the saved copy after the default full-history save exceeded 64 MiB.

This reused the previously disclosed cloth brief once per tool, on the shared
machine during compilation. The earlier bulk-edit times on the same brief were
190.4 s and 100.3 s. The latest kernel run still took 26% longer than Blender.
[Plan](formula-retest/plan.json) · [Scorecard](formula-retest/scorecard.json) ·
[Native edit review and geometry](formula-retest/c06-kernel.json)

The subsequent full-history checkpoint writer stored the **same** initial
document, history and receipts in 11,628,297 bytes versus 40,512,761 bytes
with indentation. After the wave edit, the compact full-history file was
25,083,213 bytes and passed the existing 64 MiB limit. Three independent
native reloads verified request replay, undo and redo. The revised OBJ
was byte-identical to the earlier accepted revision. This scripted check is
separate from timed agent work.
[File hashes and replay evidence](formula-retest/compact-history-replay.json)
