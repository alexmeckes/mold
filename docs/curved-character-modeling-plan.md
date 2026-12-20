# Curved character region modeling

Optimization remains paused. This milestone extends authored cage modeling with
three primitives, each available through direct Rust operations, named selections,
scalar programs, JSONL discovery and native transaction recovery:

- [`extrude_curved_region`](curved-region-extrude.md): retain a connected quad disk's cap connectivity while
  transporting it in an authored frame and adding segmented quad walls.
- [`quad_region_inset`](quad-region-inset.md): retain an outside boundary and repeat a multi-quad cap's
  connectivity inside explicitly authored spatial rings. These are guide positions,
  not inferred physical offsets; original interior cap positions remain fixed.
- [`fit_loop_curve`](fit-loop-curve.md): fit an existing closed loop to an authored spatial polyline,
  using explicit landmarks, pins and arc-length spacing between landmarks.

The acceptance case builds one closed rounded head with two-face regions for its
nose, ears, eyes and mouth. It extrudes attached features, authors inset rings,
reshapes contours, applies an existing expression deformation, and checks two
smooth Catmull–Clark subdivision levels. Independent topology, retained attributes,
placement and subdivision checks supplement exact reference/Metal comparisons.
All output must go to a fresh directory under `artifacts/local/` while developing.

## Repeatable acceptance

The [head driver](../scripts/verify_curved_character.py) constructs its base from
semantic face bounds before rounding the cage. Each eye, lip, nose and ear target
contains exactly two quads. Six-vertex boundaries establish spatial ring ordering;
contour landmarks are read from their current named loop outputs. The final cage
has 168 quads, and the two sampled smooth levels have 672 and 2,688 quads.

The driver checks cap transforms independently, retains exact curve pins, verifies
closed opposite edge incidence and Euler characteristic two, reloads the native
cage, applies an existing jaw transform and compares retained-vertex subdivision
stencils against an independent formula. It compares every snapshot and GLB across
the explicit reference and actual GPU runs, while checking the executable hash
does not change. GPU failures fail the run rather than selecting another executor.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/verify_curved_character.py --binary target/release/mesh-cli \
  --mode both --out artifacts/local/curved-character-new
python3 scripts/check.py gpu --out artifacts/local/curved-character-check-new
```

The recorded verification (`artifacts/curved-character-modeling/verification.md`, archived)
includes exact CPU/Metal snapshots and validated GLB exports.

An inset resamples coherent source fields at guide positions; it does not preserve
the old cap's UV values while changing its boundary shape. Extrusion keeps cap
corner values, and fitting keeps all fields attached to their existing entities.
Review each contract when choosing between these different attribute policies.

The operations are bounded authored modeling tools. They do not infer anatomy,
automatically quadrangulate a surface, guarantee arbitrary feature combinations,
or evaluate an analytic subdivision limit. Topology planning and publication
validation remain CPU work; the configured recipe executor constructs positions.
GPU failures must never be replaced with reference execution.
