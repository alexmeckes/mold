# Local quad detail verification

Source commit `66c08ff3f6ccd185e0a034914ff58d28d34cd796`. Optimization remains paused.
The pinned Rust toolchain, committed Cargo.lock and `CARGO_PROFILE_RELEASE_LTO=off`
were used. Geometry tolerances and runtime profiles were unchanged.
See the [source manifest](source-manifest.json).

## Workspace checks

The parent executed the [full GPU-mode check](checks/summary.json) on this Mac:
**1,341 Rust tests passed, zero failures, one existing ignored manual diagnostic**,
formatting, strict workspace/all-target Clippy, release build, 24 Python runner
tests, explicit-reference smoke and actual Metal smoke. The smoke meshes match
exactly. See [Rust output](checks/tests.log) and [Python output](checks/runner.log).
Agent-local focused tests preceded integration; they are not represented as GPU runs.

## Implemented and reviewed

- `solved_partial_quad_strip_insert`: a short two-quad patch becomes four quads,
  adding two solved interior vertices while all source positions stay exact.
- `partial_quad_strip_insert`: authored denser quad-disk replacement with an open
  row, paired core faces and two validated endpoint disks.
- `solved_partial_quad_strip_remove`: generated connectivity for a matching 5×4
  source grid; twenty faces become eighteen, with six harmonic transition points
  and four retained core corners.
- `quad_pole_relocate`: a supported one-step diagonal rotation moves a 3/5 pole
  pair while keeping all vertex positions and element counts fixed.

Three GPT-6.1 Sol agents implemented the operations; the parent reviewed and
integrated them, audited candidate-scale placement precision, reconciled native
migration fixtures and added actual GPU comparisons. The interfaces cover direct
Rust, named selections, scalar construction programs and JSONL discovery. Native
capability guards cover current programs, history and replay receipts.

These are bounded templates or authored edits, not arbitrary-length strip insertion,
anatomy inference or general automatic retopology. See the
[feature guide](../../docs/local-quad-detail.md) for exact contracts.

## Runnable API examples

All [27 responses](examples/summary.json) passed under explicit CPU reference
execution: twelve for insertion, nine for generated removal and six for pole
relocation. The examples exercise discovery, named output resolution and, where
applicable, editable scalar programs.

## Connected workflow

The [driver](../../scripts/verify_local_quad_detail.py) builds one closed face cage,
relocates mouth-corner poles, generates a cheek strip termination and inserts a
short support row above the right eye. It adds eye and mouth contours, sockets,
a nose and mouth cavity, then saves/reopens the cage and checks neutral, partial
blink and smile poses with one subdivision level each.

| Independent check | Result |
| --- | --- |
| Pole relocation | Old 3/5 poles become regular; new pair becomes 3/5; all 866 source positions fixed |
| Cheek termination | 20 → 18 faces; four row vertices retired; eighteen boundary vertices fixed |
| Eyelid insertion | 2 → 4 faces; all 864 source positions fixed; two new interior vertices |
| Insertion stencil | Maximum independent target error `3.232e-8`; zero distance bound rejects atomically |
| Native cage | Single-transaction replay reproduces the exact mesh; native reopening matches exactly |
| Blink | Opening `0.135296578` → `0.124228870`; both inserted vertices move `0.0078125` |
| Blink precision/pins | Target error zero; 952 zero-weight vertices remain exact |
| Smile | Mean corner lift `0.011999995`; relocated poles move `0.002999999` and `0.005999997` |
| Smile precision/pins | Maximum target error `1.216e-8`; 926 zero-weight vertices remain exact |
| Cage / each smooth pose | 976 / 3,904 logical quads, with one closed connected component and Euler characteristic two |
| Subdivision stencil | Maximum retained-vertex error `2.981e-8` in all three poses |
| Executor comparison | 22 exact complete mesh pairs; six byte-identical GLB pairs |

The [workflow summary](summary.json) contains all measurements and source/helper
hashes. The check runner and workflow used the same frozen release executable.
Independent checks cover oriented incidence, connectivity, positive volume,
pole valence, fixed vertices, untouched fields, complete UV1/colors, authored
pose targets, atomic rejection and retained Catmull–Clark stencils. CPU/GPU
agreement supplements these checks; it is not the sole correctness oracle.

An [initial blink displacement](blink-authoring-rejection.json) was correctly
rejected by the unchanged f32 placement bound near a thin triangle. The final
fixture uses a dyadic displacement of `-1/64` with the same 1/8-step mask, making
its targets exactly representable. No engine tolerance was relaxed. This is a
partial blink, not a fully closed eyelid or a certified facial rig.

## Executors and reviewed exports

CPU execution explicitly used `--reference`. The GPU run used **Apple M5 Pro /
Metal**, reporting `wgpu recipe construction + CPU logical planning/validation`.
Harmonic solves, topology planning, exact surface certificates and publication
validation remain CPU work. No optimization, residency, performance or scaling
claim is made.

Khronos glTF Validator `2.0.0-dev.3.10` reports **zero errors and warnings for all
twelve GLBs**, with three informational messages per file. See
[validator results](glb-validation.jsonl); detailed reports accompany each GLB.
This is export validation, not a new game-engine import or Blender parity result.

The parent reviewed the actual Metal viewers: [cage](gpu/face-cage.html),
[neutral subdivision](gpu/neutral-smooth.html), [blink](gpu/blink-smooth.html)
and [smile](gpu/smile-smooth.html). Captures record the
[cage front](gpu/review-cage-front.png), [cage angle](gpu/review-cage-three-quarter.png),
[neutral](gpu/review-neutral-front.png), [blink cage](gpu/review-blink-cage.png),
[blink subdivision](gpu/review-blink-smooth.png) and
[smile subdivision](gpu/review-smile-smooth.png).
No visible cracks were found in those views. The coarse, uneven cage still shows
pinching and asymmetric shading. It is an engineering acceptance fixture, not
finished character art or a guarantee of subdivision/deformation quality.

Native cages, full mesh snapshots and protocol logs are gzip-compressed. Decompress
a native cage to a fresh directory under `artifacts/local/` before loading it.
The exact single-transaction cage replay creates distinct history; it is not
lossless history compaction. Derived poses are retained as snapshots, HTML and GLB.
The native 64 MiB bound remains unchanged.

## Reproduction

From the workspace root, use fresh output directories:

```sh
python3 scripts/check.py gpu --out artifacts/local/local-detail-check-new
python3 scripts/verify_local_quad_detail.py \
  --binary target/release/mesh-cli --mode both \
  --out artifacts/local/local-detail-workflow-new
```

The three runnable examples are
[insertion](../../docs/examples/partial-quad-strip-insertion.jsonl),
[generated removal](../../docs/examples/solved-partial-quad-strip-removal.jsonl) and
[pole relocation](../../docs/examples/pole-relocate.jsonl). Never rerun a driver over
these retained results. No benchmark evidence was overwritten.
