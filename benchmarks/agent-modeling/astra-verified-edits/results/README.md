# Paired authoring after the verification changes

**Both tools accepted all 48 revisions each.** Blender completed five of
six packs sooner overall. The kernel completed all six second rounds sooner.
The median paired total was 23.5% longer for the kernel.

[Protocol](../protocol.md) · [Drawings and driver](../paired.py) · [Author task](../../astra-repeat/task.txt) · [Scorecard](scorecard.json) · [Frozen inputs](freeze.json) · [Trial sources](design.json) · [Native files, SDK, scripts and clocks](submissions.tar.xz)

Six fresh Astra 6.3 medium authors per tool each reopened four meshes,
revised them, then received a second request after both first submissions
were sealed. They received no API hints. We alternated launch order, kept
the authors separate by instruction, and used the same 360-second budgets
and physical checks as the [first-edit comparison](../../astra-first-edit/results/README.md).
The reference executable and SDK Python sources matched the
[verified revision replay](../../edit-verification/README.md).

## Results

Times are seconds from disclosure to sealing, including all attempts and
script execution. No penalties were needed. Totals below sum author time
across packs. They exclude launch, waiting between rounds and grading.

| Tool | First edits | Follow-up edits | Total | Within scripts | Passed |
| --- | ---: | ---: | ---: | ---: | ---: |
| Kernel, CPU reference | 100.09 | 28.14 | 128.23 | 4.27 | 48/48 |
| Blender 5.1.1 | 71.11 | 39.65 | 110.76 | 10.13 | 48/48 |

The primary measure divides the kernel total by the matched Blender total
in each pack, then takes the median. That ratio was **1.235**. On the
first round it was **1.454**, on the second **0.839**. The difference
between the aggregate totals and the paired comparison reflects how the
measure weights the packs, particularly the Blender retry in Grove.

| Pack | Kernel first | Blender first | Kernel second | Blender second | Kernel total | Blender total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| [Courtyard](pack-1.json) | 16.24 | 11.38 | 4.90 | 5.82 | 21.15 | **17.20** |
| [Beacon](pack-2.json) | 16.93 | 11.44 | 4.48 | 5.81 | 21.41 | **17.26** |
| [Grove](pack-3.json) | 13.94 | 12.77 | 4.34 | 11.50 | **18.28** | 24.26 |
| [Relay](pack-4.json) | 16.39 | 10.84 | 4.62 | 5.00 | 21.01 | **15.83** |
| [Basin](pack-5.json) | 17.30 | 12.99 | 5.01 | 5.99 | 22.31 | **18.98** |
| [Landing](pack-6.json) | 19.28 | 11.70 | 4.78 | 5.53 | 24.06 | **17.23** |

Both tools had one extra run in Grove. The kernel author made two successful
first-round runs. The Blender author retried the second round after a failed
selection. Attempt logs preserve the timings and script digests. Only the
sealed script bodies are retained.

## What the scripts show

Five kernel authors used `mesh.edit_files` in both rounds. Basin used
`ProgramDocument` directly. All six combined exact coordinates with
`between` and an exact count of two. Beacon and Basin saved and reused a
vertex group. Grove used `describe_edits` and passed the inspection result
as a guard. Every second-round script opened the first-round files.

The kernel spent 2.45 seconds inside first-round scripts versus 4.39 for
Blender across the six packs. The rest of the clock includes reading,
reasoning, coding, tool scheduling and sealing. Those components cannot be
timed separately here. In post-run feedback, all six kernel authors reported
looking at the native JSON. Several wanted an example that listed controls
and bindings across files.

## Inspection after the trial

The [compact view](../../../../sdk/python/edit-files.md#find-the-controls-first)
and guide were added after timing. Their effect on authoring time is unknown.
On the 24 archived kernel inputs, [compact inspection](inspection.json)
returned 18,109 bytes versus 39,016 with full detail, including one newline
per pack. The controls and displayed effects matched the corresponding full
fields. All file guards, terrain levels and terrain selectors matched.

The replay below uses the current workspace SDK for the two inspection
sizes. The scores use the SDK frozen in the archive.

## Scope and reproduction

All 48 initial files and 48 positive targets passed. Each of the 48 stale
predecessors failed its next target. All 96 submitted files passed the
independent reopen, identity, connectivity, topology, geometry and silhouette
checks. Maximum sampled surface error was below 4.59 × 10⁻⁸ m. Minimum
silhouette overlap exceeded 99.27%. Regrading the archive reproduced all
six reports byte for byte.

Six paired observations on related tasks on a shared Mac cannot establish
general modeling superiority or isolate an SDK change across trials.
Model token counts and total tool calls were unavailable. Initial construction,
art direction and materials were outside scope.

Set `MESH_CLI` to the absolute path of the binary in [freeze.json](freeze.json).
Use the recorded Blender installation, NumPy and Pillow. Run from the
workspace root to reopen the files and reuse their recorded clocks.

```sh
(
  set -eu
  b=benchmarks/agent-modeling/astra-verified-edits
  mkdir -p artifacts/local
  d=$(mktemp -d "$PWD/artifacts/local/replay.XXXXXXXX")
  tar -xJf "$b/results/submissions.tar.xz" -C "$d"
  ln -s "${MESH_CLI:?Set MESH_CLI}" "$d/mesh-cli"
  for n in 1 2 3 4 5 6; do
    python3 -B "$b/paired.py" grade "$d" --group "$n" --out "$d/score-$n"
    cmp "$b/results/pack-$n.json" "$d/score-$n/score.json"
    for detail in full compact; do
      PYTHONPATH=sdk/python python3 -B -m mesh edit-info --source "$d/$n/a/base" \
        --limit 256 --reference --binary "$MESH_CLI" --detail "$detail" > "$d/$n-$detail.json"
      wc -c "$d/$n-$detail.json"
    done
  done
  python3 -B "$b/results/score.py" "$b/results" > "$d/scorecard.json"
  cmp "$b/results/scorecard.json" "$d/scorecard.json"
)
```
