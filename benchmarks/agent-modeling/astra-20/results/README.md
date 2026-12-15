# Astra 6.3 game modeling trial

Both tools delivered **20 accepted builds and 20 accepted revisions**. The Blender authors finished all four five-asset packs faster. The median of the four paired kernel-to-Blender time ratios was 1.394, or 39.4% longer for the kernel. Each pack had one fresh Astra 6.3 medium author per tool. These four pairs measure authoring from dimensioned drawings. The earlier six-pair confirmation criteria use a different design.

[Revised meshes side by side](gallery.png) · [Scorecard](scorecard.json) · [Trial protocol](../protocol.md) · [SDK and supervisor hashes](freeze.json) · [Native submissions, source and attempt logs](submissions.tar.gz)

| Five-asset pack | Kernel build | Kernel edit | Blender build | Blender edit |
| --- | ---: | ---: | ---: | ---: |
| [Courtyard, beacon, bearing, bank and tray](group-1.json) | 35.18 s | 15.70 s | 20.75 s | 9.69 s |
| [Dock, lantern, funnel, pavement and bezel](group-2.json) | 30.34 s | 17.91 s | 24.20 s | 9.81 s |
| [Marker, spire, vent, quarry and planter](group-3.json) | 29.49 s | 22.39 s | 25.76 s | 12.11 s |
| [Gantry, bollard, turbine, dune and pan](group-4.json) | 28.08 s | 10.96 s | 26.26 s | 11.12 s |
| **Total** | **123.09 s** | **66.95 s** | **96.97 s** | **42.73 s** |

## Where time went

The eight measured stages per arm took 190.04 seconds for the kernel and 139.70 seconds for Blender. Summing the intervals between runner launch and exit events gives **2.53 seconds for kernel scripts and 5.90 seconds for Blender scripts**. Those intervals include startup, modeling, author checks and saving. The clock outside the scripts includes discovery, model deliberation, commands, scheduling, script writing and sealing. The log cannot apportion that time more finely.

The kernel arm made nine model-script invocations including one failed edit attempt in pack three. Blender made eight and had zero retries. The final scripts contained 11,296 versus 19,645 bytes and 3,579 versus 7,303 Python lexical tokens. These are code size measures. The agent interface did not supply model token usage or a count of all assistant tool calls. The scorecard leaves both fields null.

All four kernel authors used indexed geometry. Three changed retained program positions through program replacement. The second author used parameter edits for four models and a guarded source edit for the bezel. No author used the new housing builder or visual review. The comparison describes the available SDK as the agents actually used it. The later optional bevel refinement was added after the SDK freeze.

## What passed

Both initial submissions in each pack were sealed before the revised drawings were released. The supervisor checked all 80 native file hashes, reopened the actual geometry and checked manifold topology, bounds, volume, bidirectional sampled surface distances and silhouettes. The largest sampled distance across both arms was 5.23 × 10⁻⁸ m. The worst four-view silhouette intersection over union was 99.87% for the kernel and 99.95% for Blender. The [gallery](gallery.png) uses common clay shading on the reopened triangles. Projected coverage measures shape fidelity. Materials, texture quality and creative appeal remain unscored.

The frozen kernel release used CPU reference execution. Blender 5.1.1 ran headless with script auto-execution disabled. Isolation was by instruction on a shared Mac. Authors received the five initial specifications together and could reuse code within the pack. These timings give four independent author pairs. The case descriptions and revisions are now public.

## Replay the grading

Regrading the archived native files reproduced all four score reports byte for byte. This reuses the recorded timings. It does not rerun the authors. The archive includes the frozen SDK and omits the executables. From the workspace root, set `MESH_CLI` to the absolute path of the frozen release. The grader checks both executable hashes against the manifest.

```sh
(
  set -eu
  trial=benchmarks/agent-modeling/astra-20
  mkdir -p artifacts/local
  run=$(mktemp -d "$PWD/artifacts/local/astra-replay.XXXXXXXX")
  tar -xzf "$trial/results/submissions.tar.gz" -C "$run"
  ln -s "${MESH_CLI:?Set MESH_CLI to the frozen executable}" "$run/mesh-cli"
  for n in 1 2 3 4; do
    python3 -B "$trial/trial.py" grade "$run" --group "$n" --out "$run/score-$n"
    cmp "$run/score-$n/score.json" "$trial/results/group-$n.json"
  done
)
```

## Separate housing workflow

A rounded open-bottom enclosure with eight through holes exercised the new helpers directly. Geometry trials rejected overlapping holes and a margin that would reverse rows. At the same 1% silhouette limit, increasing width from 120 to 140 changed the worst view by 17.73% and was discarded. Increasing bore diameter from 6 to 7 changed it by 0.86% and the reviewed candidate was committed. The reference and Apple M5 Pro Metal sessions produced identical full mesh hashes before and after the edit and after another resize in the opposite executor. The paired review images also matched byte for byte.

[Rejected width preview](housing/visual-review.png) · [Accepted bore preview](housing/bore-review.png) · [Cross-executor checks](housing/proof.json) · [Reproducible SDK test](../../../../scripts/test_agent_feedback.py)
