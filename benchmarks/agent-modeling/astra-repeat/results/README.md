# Two rounds of edits on prebuilt game props

**Blender won all four packs overall.** On the second revision both kernel groups beat Blender in three of four packs each. The first revision accounted for the full aggregate time gap. A one-line discovery hint changed which API the agents used, and the agents who saw it finished earlier in every pack than those using the same SDK without it.

[Scorecard](scorecard.json) · [Protocol](../protocol.md) · [Author task](../task.txt) · [Drawings and changes](../cases.py) · [Frozen inputs](freeze.json) · [Native files, SDK, scripts and attempt logs](submissions.tar.gz)

## Timing

Each arm had four fresh Astra 6.3 medium authors. Each author reopened a box, prism, loft and terrain tile, edited them, then reopened their own saved results for another round. The supervisor withheld round two until every author in the pack sealed round one. The following times sum seconds across the four packs. Runner execution is included in the totals.

| Arm | First edits | Second edits | Total | Inside scripts | Passed | Extra runs | Failed runs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| A · SDK without hint | 94.47 | 22.25 | 116.72 | 1.56 | 32/32 | 2 | 2 |
| B · SDK with hint | 64.18 | 22.01 | 86.19 | 2.38 | 32/32 | 2 | 0 |
| C · Blender 5.1.1 | 44.73 | 23.33 | 68.05 | 6.04 | 32/32 | 0 | 0 |

The primary measure is the median of within-pack total time ratios, calculated before rounding. A took 32.5% longer than B and 63.2% longer than Blender. B took 23.2% longer than Blender. On second edits alone, A took 17.0% less time than Blender at the paired median and B took 22.3% less. The aggregate second-edit difference between A and B was only 0.23 seconds. The results do not establish a speed advantage from group reuse alone.

| Pack | A first / second | B first / second | C first / second |
| --- | ---: | ---: | ---: |
| [Harbor](pack-1.json) | 22.03 / 4.28 | 16.15 / 4.46 | 10.88 / 5.69 |
| [Orchard](pack-2.json) | 20.57 / 4.52 | 15.44 / 8.21 | 11.71 / 4.98 |
| [Market](pack-3.json) | 25.98 / 8.68 | 15.17 / 4.45 | 10.74 / 5.76 |
| [Quarry](pack-4.json) | 25.88 / 4.76 | 17.41 / 4.90 | 11.39 / 6.89 |

## What agents used

Both SDK groups received identical native files, SDK and CPU reference binary. Only B received this extra line.

> Tip for the kernel SDK: see mesh.help_surface() for discovery and doc.surface().vertices(..., remember=...) for reusable selections.

All eight kernel authors used named parameters for the three solids. For terrain, two unprompted authors used the new vertex selection and two patched source coordinates. None saved a new group. All four authors with the hint saved and reused a two-vertex group named `peaks`. I reviewed all 24 scripts to confirm the native input paths, revision methods and API choices. Blender authors reopened mesh objects and changed vertex coordinates in place.

After round one, two unrelated points shared the new peak height. In the Market pack, the unprompted author reported that the count guard caught four matching heights on their first attempt. The sealed retry specified the two individual position paths. The hinted author selected the same two points by name. The clock retained failed attempts and source hashes. Only final script bodies are archived.

## Scope and checks

All 48 starting native files passed the common grader. The 32 revision targets passed their positive checks and each preceding shape failed the next target. All 96 submitted revisions passed after reopening, including identity, connectivity, geometric and silhouette checks. The largest sampled surface error was below 4.54 × 10⁻⁸ m and the lowest silhouette intersection over union exceeded 99.71%. Extracting the archive and grading again reproduced all four reports byte for byte.

There are four independent timed packs per arm, with related task patterns and concurrent authors on a shared Mac. Isolation was by instruction. Agent token use and total tool calls were unavailable. Runner times include startup and file I/O. The clocks cannot separate discovery, reasoning, writing or scheduling time. This trial measures edits to prebuilt shapes. Initial modeling, aesthetics and materials were outside the test. The accompanying SDK source-edit and constructor guides received documentation clarifications after the freeze. The archive retains the tested versions.

## Replay the evidence

Use NumPy, Pillow, the recorded Blender executable and the frozen mesh-cli release. Set `MESH_CLI` to its absolute path. From the workspace root, the following reuses the original clocks and writes into fresh scratch space.

```sh
(
  set -eu
  b=benchmarks/agent-modeling/astra-repeat
  mkdir -p artifacts/local
  d=$(mktemp -d "$PWD/artifacts/local/replay.XXXXXXXX")
  tar -xzf "$b/results/submissions.tar.gz" -C "$d"
  ln -s "${MESH_CLI:?Set MESH_CLI}" "$d/mesh-cli"
  for n in 1 2 3 4; do
    python3 -B "$b/run.py" grade "$d" --group "$n" --out "$d/$n-score"
    cmp "$b/results/pack-$n.json" "$d/$n-score/score.json"
  done
  python3 -B "$b/results/score.py" "$b/results" > "$d/scorecard.json"
  cmp "$b/results/scorecard.json" "$d/scorecard.json"
)
```
