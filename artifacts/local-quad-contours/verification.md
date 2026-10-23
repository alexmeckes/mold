# Local quad contour modeling verification

Verified 2026-10-23 against source commit `4f17c28ef613c74377c2366d0a20a29256f35d95`.
Optimization remains paused. The release build used the pinned Rust toolchain,
committed Cargo.lock and `CARGO_PROFILE_RELEASE_LTO=off`; no runtime profile or
geometry tolerance was relaxed. See the [source manifest](source-manifest.json)
and [workflow summary](summary.json).

## Full workspace checks

The [GPU-mode check run](checks/summary.json) passed **1,318 Rust tests, zero
failures and one existing ignored manual Metal diagnostic**, formatting, strict
workspace/all-target Clippy, a release build, 24 Python runner tests, explicit CPU
reference smoke and actual Apple M5 Pro/Metal smoke. The smoke meshes match exactly.
[Complete Rust output](checks/tests.log) and [runner output](checks/runner.log)
record the executed checks. The check runner and modeling workflow used the same
release executable SHA-256. These checks were executed by the parent on this Mac;
agent-local focused checks preceded integration.

## Implemented and reviewed

- `fit_edge_chain`: authored open polylines, exact pinned endpoints, ordered
  landmarks and optional explicit ARAP neighborhood deformation.
- `solved_quad_junction`: two fixed pole-quartet layouts with computed interiors,
  optional reference projection and convergence certified at stored f32 positions.
- `partial_quad_strip_remove`: authored quad endpoint transitions around a
  prescribed merged core, with an exact bounded whole-patch surface-distance
  certificate. The reusable template reduces twenty quads to eighteen.

All expose direct Rust operations, named selection edits, scalar programs,
JSONL/schema discovery and ordered native capability guards. Three GPT-6.1 Sol
agents implemented the primitives; the parent integrated and reviewed them,
strengthened final residual and arithmetic checks, reconciled native migration
fixtures and ran the combined acceptance workflow.

The [feature guide](../../docs/local-quad-contour-modeling.md) links exact contracts.
Partial removal requires explicit end-transition connectivity and guide positions;
it is not automatic row termination or general quad retopology. Solved junctions
compute positions for existing templates rather than inferring anatomical flow.

## Connected face workflow

The [driver](../../scripts/verify_local_quad_contours.py) builds a closed rounded
quad cage, redirects mouth-corner flow, removes a cheek support row, fits an upper
lip arc with a deforming neighborhood, constructs recessed eye sockets and a capped
mouth cavity, reloads the native cage, opens the jaw and subdivides once.

| Check | Result |
| --- | --- |
| Cheek replacement | 20 to 18 quads; core 1, start transition 10, end transition 7 |
| Row removal | Four original row vertices retired; eighteen boundary positions/IDs retained |
| Solved junction | Two valence-3 and two valence-5 interior poles; fixed boundary |
| Lip fitting | Two exact endpoint pins; maximum target error `1.311e-09` |
| Lip neighborhood | Free-neighbor movement `0.002275909` world units; exterior stays exact |
| Rejection | Moving a required endpoint rejects with unchanged revision and complete mesh |
| Jaw opening | `0.145425598` to `0.159175585`; 646 zero-weight vertices stay exact |
| Editable / subdivided cage | 974 / 3,896 logical quads |
| Subdivision oracle | Maximum retained-vertex stencil error `2.980e-08` |
| Native save/reload | Exact mesh equality in both executors |
| Executor comparison | 17 exact complete mesh pairs; 3 byte-identical GLB pairs |

Independent checks cover a single connected closed component, opposite edge
incidence, Euler characteristic two, positive signed volume, pole valence, retained
boundaries/outside fields, complete UV1/color coverage, contour targets, pins,
free-neighbor movement and Catmull–Clark stencils. Kernel validation additionally
checks represented geometry, contacts, folds and precision. CPU/GPU equality
supplements these checks rather than serving as the only correctness test.

The first exploratory jaw pose hit the existing precision guard because a smooth
falloff tail produced unresolved movement. The final workflow uses explicit
quantized weights with constant influence, keeping meaningful movement representable.
The engine's precision rules were unchanged.

## Executors and exports

CPU execution was explicitly requested with `--reference`. The GPU run used
**Apple M5 Pro / Metal**, reported as `wgpu recipe construction + CPU logical
planning/validation`. Solves, topology planning, exact certificates and publication
validation still run on the CPU. There is no new residency, optimization or
performance/scaling claim.

Khronos glTF Validator reports **zero errors and warnings for all six GLBs**
(three informational messages each); see [validator results](glb-validation.jsonl).
This is export validation, not a new game-engine import or Blender parity result.

View the [Metal cage](gpu/face-cage.html), [jaw-open cage](gpu/jaw-open-cage.html)
and [subdivided face](gpu/face-smooth.html). The [cage capture](gpu/review-cage-front.png),
[smooth front](gpu/review-smooth-front.png) and
[three-quarter capture](gpu/review-smooth-three-quarter.png) record the visual review.
These are modeling acceptance fixtures, not finished character art.

Native cages, complete mesh snapshots and protocol logs are gzip-compressed here.
Decompress to a fresh directory under `artifacts/local/` before loading a native file.
Cage replay batches the same accepted commands into one transaction and checks exact
mesh equality; it creates distinct history and is not lossless history compaction.
Derived meshes are retained as snapshots, HTML and GLB. The existing 64 MiB native
checkpoint bound remains unchanged.

## Reproduction

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 scripts/verify_local_quad_contours.py --mode both \
  --out artifacts/local/local-quad-contours-new
python3 scripts/check.py gpu --out artifacts/local/local-quad-check-new
```

The driver refuses an existing output directory and verifies its frozen executable
hash. Its binary SHA-256 was `4767ca826b998343f6b6bbc8175f68b9a4effe86a61c31089a4257d9be1b6ec0`.
The three [runnable example checks](example-checks.json) passed all eighteen JSONL
responses using explicit-reference execution. Full responses are retained under
[examples](examples/).
