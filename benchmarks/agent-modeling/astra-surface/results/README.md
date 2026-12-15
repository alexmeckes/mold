# Blind Astra 6.3 comparison after indexed surface edits

Blender finished first in all four packs. The current SDK finished ahead of the archived SDK in three. All three tools passed 20 initial builds and 20 revisions each, with no time penalties.

[Revised models side by side](gallery.png) · [Scorecard](scorecard.json) · [Protocol](../protocol.md) · [Author instructions](task.txt) · [Sealed native submissions, source and logs](submissions.tar.gz)

## Author time

Each of 12 fresh Astra 6.3 medium authors received five drawings and one assigned tool. All three authors in each pack sealed the original native files before the supervisor released the five revised drawings. The authors could choose any documented editing route. They worked concurrently on one Mac with separation by instruction. All times are seconds summed over individual stages. Execution intervals are included in the author totals.

| Tool | Build | Revise | Total | Inside scripts | Retries | Python source tokens |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Blender 5.1.1 | 82.10 | 28.98 | 111.07 | 4.21 | 0 | 4,393 |
| Current SDK | 97.48 | 50.60 | 148.07 | 4.00 | 0 | 3,326 |
| Archived SDK | 121.41 | 59.71 | 181.12 | 2.68 | 2 | 3,285 |

The primary measure is the median of the four paired total time ratios. The current SDK took **34.7% longer than Blender** and **21.0% less time than the archived SDK**. Individual stage medians show the current SDK taking 17.2% longer to build and 63.3% longer to revise than Blender. Against the archived SDK it took 20.0% less time to build and 30.0% less time to revise. Ratios are computed before rounding. Summing seconds and dividing totals gives a different statistic.

| Pack | Current SDK | Blender | Archived SDK | Current author's revision method |
| --- | ---: | ---: | ---: | --- |
| [1](red-1.json) · [archive](blue-1.json) | 35.72 | 27.81 | 43.27 | Existing region moves and transform |
| [2](red-2.json) · [archive](blue-2.json) | 36.26 | 29.76 | 34.60 | New live `doc.surface()` |
| [3](red-3.json) · [archive](blue-3.json) | 38.48 | 27.31 | 53.43 | Guarded source field patches |
| [4](red-4.json) · [archive](blue-4.json) | 37.62 | 26.20 | 49.82 | New file helper `revise_surface` |

## What the scripts show

Review of all 12 edit scripts confirmed that each author reopened the sealed originals, directly or through an SDK helper. Two of four current SDK authors used the new surface API for all five edits in their pack. They used existing vertex groups and exact coordinate selectors. No author used `remember` to create a new group during revision. Each model had only one revision, which gave authors little reason to reuse a group later.

In pack 2 the archived SDK author had already parameterized the affected coordinates and completed all five edits in 5.95 seconds. Current SDK edits took 13.88 seconds and Blender took 8.26 seconds. The other three archived authors used guarded patches. Both archived retries occurred during builds. Blender authors edited mesh coordinates directly, often by local index.

Revisions account for 21.62 seconds of the current SDK's 37.00 seconds of extra total time relative to Blender. The runner measured 1.56 seconds executing current SDK revision scripts and 1.76 seconds executing Blender revision scripts. The remaining time includes discovery, writing, reasoning, scheduling, checks and sealing. The clocks cannot separate those costs. The interface did not supply model tokens or all tool calls. Python lexical token counts measure final code size only.

These are four matched groups with different authors. The two SDK snapshots also differ in documentation and advice helpers. The trial cannot attribute the observed difference to a specific API. The [earlier trial](../../astra-20/results/README.md) used different drawings and authors. Its timing is historical context. For the next diagnostic, give agents identical prebuilt assets and two successive hidden edits, then compare a brief that points to the surface API with an unprompted brief.

## Geometry and evidence

Both SDKs used the same CPU reference Rust binary. Headless Blender ran with automatic script execution disabled. The shared grader checked native identity and revision or stable Blender object and mesh names and connectivity, manifold topology, orientation, volume, bounds, triangle budget, bidirectional sampled surface error and four silhouettes. The largest sampled error was 4.95 × 10⁻⁸ m or less. Worst silhouette IoU was 99.50% for both SDKs and 99.46% for Blender. The common clay gallery compares reopened current SDK and Blender geometry. The grader does not score materials, aesthetics or original artistic design.

All 40 positive controls passed and all 20 stale originals failed against the revised targets before launch. The archive was extracted separately and all 120 submissions regraded. All eight reports and the scorecard matched byte for byte. The [design hashes](design.json), [current manifest](red-freeze.json) and [archived manifest](blue-freeze.json) identify the inputs. Executables are excluded.

## Regrade without rerunning authors

Run from the workspace root with NumPy, Pillow, the recorded Blender executable and `MESH_CLI` set to the absolute path of the frozen release. These commands reuse the sealed clocks, verify native file hashes and write into a new ignored directory.

```sh
(
  set -eu
  b=benchmarks/agent-modeling/astra-surface
  mkdir -p artifacts/local
  d=$(mktemp -d "$PWD/artifacts/local/surface-regrade.XXXXXXXX")
  tar -xzf "$b/results/submissions.tar.gz" -C "$d"
  for arm in red blue; do ln -s "${MESH_CLI:?Set MESH_CLI}" "$d/$arm/mesh-cli"; done
  for n in 1 2 3 4; do
    python3 -B "$b/compare.py" grade "$d" --group "$n" --out "$d"
    for arm in red blue; do cmp "$d/$arm-$n/score.json" "$b/results/$arm-$n.json"; done
  done
  python3 -B "$b/results/score.py" "$d" "$d" > "$d/scorecard.json"
  cmp "$d/scorecard.json" "$b/results/scorecard.json"
)
```
