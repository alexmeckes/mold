# Unprompted edits to saved game assets

All six authors using the new SDK found `edit_files` without an API hint.
They finished their first edits in **42.2% less time** than the previous SDK
at the paired median. Blender finished first in every initial round.
Over both rounds the new SDK and Blender each won three packs.

[Protocol](../protocol.md) · [Cases](../cases.py) · [Common task](../../astra-repeat/task.txt) · [Scorecard](scorecard.json) · [Inputs and executables](freeze.json) · [SDK comparison](comparison.json) · [Saved files, scripts and clocks](submissions.tar.xz)

## What was timed

Eighteen fresh Astra 6.3 medium authors each edited a box, a concave prism,
a loft and a terrain tile. A second request was revealed only after all
three authors in that pack sealed their outputs. Each author then reopened
their own saved files. A and B used byte-identical inputs and the same Rust
CPU reference executable. C used Blender 5.1.1 with matching geometry.
All arms received the same task text. The six launch orders were ABC, BCA,
CAB, ACB, CBA and BAC.

The table sums seconds across packs. Script execution includes interpreter
startup and file I/O and is a subset of the stage times. All submissions
passed, so the charged time equals elapsed author time.

| Tool | First edits | Second edits | Both | Inside scripts | Passed | Extra runs | Failed runs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| A · Previous SDK | 147.50 | 27.64 | 175.14 | 3.86 | 48/48 | 1 | 1 |
| B · Batch SDK | 90.66 | 30.92 | 121.58 | 10.77 | 48/48 | 2 | 0 |
| C · Blender | 79.47 | 38.20 | 117.67 | 20.44 | 48/48 | 1 | 0 |

The primary measurement is the median of six ratios of first-stage
times within matched packs. The table below uses the unrounded clocks
from each [individual report](pack-1.json). Values below 1 favor B.

| Ratio | First edits | Second edits | Both |
| --- | ---: | ---: | ---: |
| B / A | 0.578 | 1.117 | 0.658 |
| B / C | 1.127 | 0.770 | 1.031 |

B took 12.7% longer than C on first edits.
On second edits B took 23.0% less time than C and 11.7% more
than A. Over both rounds B took 3.1% longer than C at the paired median.

| Pack | A total (s) | B total (s) | C total (s) |
| --- | ---: | ---: | ---: |
| [Pier](pack-1.json) | 22.63 | **19.30** | 19.73 |
| [Greenhouse](pack-2.json) | 32.13 | 19.51 | **18.26** |
| [Gondola](pack-3.json) | 30.81 | 18.91 | **16.43** |
| [Foundry](pack-4.json) | 29.12 | 24.12 | **22.06** |
| [Depot](pack-5.json) | 30.68 | **19.87** | 20.02 |
| [Summit](pack-6.json) | 29.76 | **19.87** | 21.18 |

## What the authors did

All twelve B scripts used the batch API. All six first-round scripts
combined an exact row and height with an inclusive X range and a count
of two. Gondola and Depot saved and reused the selection as a group.
The other four repeated the spatial filter. The Pier scripts also passed
`describe_edits` results as inspection guards. Three A authors used
individual vertex edits and three used program source paths. All C scripts
opened the supplied files and saved the edited objects. The archive retains
sealed script bodies and hashes of each attempt. It cannot show every
discovery action. Total tool calls and model token counts were unavailable.

The batch helper performed a fresh native reopen and compared the retained
program, exported bytes and topology for every part. A's scripts used
lower-level load, edit and save calls. All arms were independently graded
by the same supervisor outside the author clock.

## Checks and limits

All 72 starting files passed. The 48 target controls passed and their
48 stale predecessors failed as expected. All 144 revisions passed identity,
connectivity, topology, geometry and silhouette checks. Worst sampled surface
error was below 5.22 × 10⁻⁸ m and minimum silhouette overlap exceeded 99.33%.
Regrading the archive reproduced all six reports byte for byte.

There are six paired timing observations per comparison. Packs share task
families and the authors ran concurrently on one Mac with instruction-based
isolation. First-stage time includes discovery, reasoning, writing, execution
and sealing. This trial does not measure building from scratch or artistic
quality. The archived SDK and binaries predate subsequent changes to the
verification path. These author clocks apply only to the frozen versions.
The [subsequent replay](../../edit-verification/README.md) measures verification
and execution separately from authoring.

## Replay

Use NumPy, Pillow, the recorded Blender executable and the exact reference
binary in [freeze.json](freeze.json). Set `MESH_CLI` to its absolute path.
Run from the workspace root. The grader reopens saved files and reuses the
recorded clocks without executing the author scripts.

```sh
(
  set -eu
  b=benchmarks/agent-modeling/astra-first-edit
  mkdir -p artifacts/local
  d=$(mktemp -d "$PWD/artifacts/local/replay.XXXXXXXX")
  tar -xJf "$b/results/submissions.tar.xz" -C "$d"
  ln -s "${MESH_CLI:?Set MESH_CLI}" "$d/mesh-cli"
  for n in 1 2 3 4 5 6; do
    python3 -B "$b/compare.py" grade "$d" --group "$n" --out "$d/score-$n"
    cmp "$b/results/pack-$n.json" "$d/score-$n/score.json"
  done
  python3 -B "$b/results/score.py" "$b/results" > "$d/scorecard.json"
  cmp "$b/results/scorecard.json" "$d/scorecard.json"
)
```
