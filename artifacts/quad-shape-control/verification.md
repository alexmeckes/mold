# Local quad shape control verification

Implementation source commit `f1fe53c`. Optimization remains paused. The pinned
Rust toolchain, committed Cargo.lock and `CARGO_PROFILE_RELEASE_LTO=off` were used.
See the [source manifest](source-manifest.json).

## Workspace checks

The parent executed the [full GPU-mode check](checks/summary.json) on this Mac:
**1,370 Rust tests passed, zero failures, one existing ignored manual diagnostic**.
Formatting, strict workspace/all-target Clippy, the release build and 24 Python
runner tests passed. Explicit-reference and actual Metal protocol smoke checks
passed, with exact final mesh agreement. See [Rust output](checks/tests.log),
[Python output](checks/runner.log), and [worker check attribution](worker-checks.json).
The checks and combined workflow use the same frozen release executable.
[Retention checks](retention-checks.json) verify 393 local links, 21 heading
fragments and 94 retained artifact/protocol hashes, including all sixty compressed
mesh snapshots.

## Implemented and reviewed

Three GPT-6.1 Sol workers implemented the features in isolated worktrees. The
parent reviewed and integrated the code, strengthened the connected workflow's
independent checks, and ran final acceptance.

- `solved_quad_strip_insert`: generates a local row across 3..16 source quads,
  using harmonic placement with exact source boundary positions.
- `profile_quad_row`: authors physical spacing along explicit rails, with a
  nonuniform profile, source-arclength taper and pinned landmarks.
- `quad_pole_route`: moves the same supported 3/5 pair through 2..16 explicit
  steps atomically, with fixed positions and a source-to-final surface bound.
- `subdivision_patch_fair`: reduces a defined one-pass Catmull–Clark bending
  objective, with fixed topology, boundary and optional pins, and a strict
  represented displacement limit.

All four expose direct Rust, named selection, scalar construction program and
JSONL interfaces. Fairing also exposes revision-guarded, read-only prospective
inspection. Native capability guards cover current programs, history and retained
receipts. See the [overview](../../docs/quad-shape-control.md) and its linked
operation contracts for topology, precision, field and resource restrictions.

Review prompted an exact edge-incidence correction in fairing and additional
represented-displacement tests. Final fairing checks repeat the objective,
convergence, feature precision, orientation and contact audits after f32 rounding.
The GPU tests add independent harmonic, profile, pole and actual refined-mesh
expectations alongside exact CPU/GPU equality.

## Runnable API examples

All [28 responses](examples/summary.json) passed using explicit CPU reference
execution: pole route 6, support row/profile 10, scalar row program 6, and fairing 6.
The [commands](examples/commands.json) record the executable hash and inputs.

## Connected workflow

The [driver](../../scripts/verify_quad_shape_control.py) starts with a closed
864-quad cage. It deliberately authors coherent UV0 before UV1, preserving seam
protection while allowing the cheek corridor. It builds a two-step pole route,
a four-face generated eyelid support row and a nonuniform spacing profile with
an internal pin. It adds eye/nose/lip contours and cavities, then compares neutral,
partial blink and smile with the same authored masks before and after fairing.

Static source face selections retire when a patch is replaced. The driver rebuilds
the fairing region from named replacement outputs plus the surviving collar;
it does not rely on generated numeric IDs as durable dependencies.

The fairing region has a complete interior three/five pair. The routed pair
ends on its fixed boundary, so fairing retains those positions; the smile mask
subsequently moves both route endpoints. The blink mask does not deform this
cheek patch. These distinctions matter when interpreting the per-pose metric.

| Independent check | Result |
| --- | --- |
| Pole route | Two hops, four changed faces, all 866 positions fixed; invalid second hop rejects atomically |
| Generated row | Four source faces become eight; four new interior vertices; harmonic residual `2.006e-08` |
| Physical profile | Three vertices move nonuniform distances; three pinned; independent target error `2.612e-08` |
| Fairing | Forty finite samples; twenty boundary vertices and one explicit landmark fixed; topology/fields exact |
| Fairing motion / convergence | Maximum `0.00852758` against `0.02`; four iterations; normalized residual `7.344e-7` |
| Blink | Opening `0.135296578` → `0.124228870`; all four inserted vertices move; target error zero |
| Smile | Both routed poles move `0.005859375`; mean corner lift `0.015625`; target error zero |
| Cage / each subdivision | 980 / 3,920 logical quads; one closed component, Euler characteristic two |
| Subdivision stencil | Maximum independent retained-vertex error `2.981e-8` |
| Native continuation | Both batched cage replays and every native pose reload reproduce exact meshes |
| Executor comparison | **30 exact complete mesh pairs; 12 byte-identical GLB pairs** |

The independent world-coordinate Catmull–Clark sample calculation agrees with the
fairing report. The same source normalization and authored pose masks are reused
for both states:

| Pose | Before bending | After bending | Reduction |
| --- | --- | --- | --- |
| Neutral | `0.0025973597` | `0.0018169082` | 30.05% |
| Blink | `0.0025973597` | `0.0018169082` | 30.05% |
| Smile | `0.0025910889` | `0.0018168806` | 29.88% |

The [workflow summary](summary.json) records all measurements and driver/helper
hashes. Checks cover oriented incidence, connectedness, positive volume, complete
fields, outside face/edge records, harmonic/profile targets, pole valence, atomic
rejection and actual retained subdivision stencils. CPU/GPU agreement supplements
these independent checks.

## Executors and export review

Reference execution explicitly used `--reference`. Actual GPU execution used
**Apple M5 Pro / Metal**, reporting `wgpu recipe construction + CPU logical
planning/validation`. Harmonic solves, topology, fairing masks/objective/solve,
exact surface certificates and publication validation remain CPU work. No new
performance or scaling claim is made.

Khronos glTF Validator `2.0.0-dev.3.10` reports **zero errors and warnings for all
24 GLBs**, with three informational messages per file. See
[validator results](glb-validation.jsonl); each export has a detailed report.
This checks the exports' glTF validity; game-engine import and Blender comparison
coverage are unchanged.

The parent visually reviewed actual Metal cage and smooth neutral/blink/smile
snapshots before and after fairing. The [final cage](gpu/after-neutral-cage.html)
and [final neutral subdivision](gpu/after-neutral-smooth.html) remain available.
Matching captures include [before cage](gpu/review-before-cage-front.png),
[after cage](gpu/review-after-cage-front.png),
[before surface](gpu/review-before-neutral-smooth.png),
[after surface](gpu/review-after-neutral-smooth.png),
[blink](gpu/review-after-blink-smooth.png) and
[smile](gpu/review-after-smile-smooth.png); angled cage captures are also retained.
No visible cracks were found in the reviewed views. Coarse features, pinching and
uneven shading remain. The visible fairing change is subtle; the approximately
30% reduction applies to this finite metric and patch. This is an engineering
fixture and a partial blink, not finished character art or a general animation
quality guarantee.

Full mesh snapshots, native cages and protocol logs are gzip-compressed. Decompress
a native cage to a fresh `artifacts/local/` directory before loading. Batched replay
creates distinct history while preserving the exact mesh; it is not lossless
history compaction. Existing geometry and native-size bounds remain unchanged.

## Reproduction

Run from the workspace root using fresh output directories:

```sh
python3 scripts/check.py gpu --out artifacts/local/quad-shape-check-new
python3 scripts/verify_quad_shape_control.py \
  --binary target/release/mesh-cli --mode both \
  --out artifacts/local/quad-shape-workflow-new
```

Never rerun drivers over this retained evidence. See the
[feature overview](../../docs/quad-shape-control.md) for runnable API examples.
Optimization remains paused.

