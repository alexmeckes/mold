# Deeper LOD reductions on game assets

Two frozen fixtures exercise QEM and quad-aware reduction at 75%, 50% and 25%
of their original triangle counts. This diagnostic pass changes no kernel behavior
or quality policy. The retained report (`benchmarks/mesh-deep-lod-assets-2026-10-31.json`, archived)
records measurements, audits, provenance and profiling limits.

The subsequent [LOD diagnostics API](lod-diagnostics.md) adds preflight feasibility,
first-rejection counts and optional sampled-quality thresholds. The current harness
uses that API; the report below records the earlier diagnostic run. For explicit
sampled limits, append `--maximum-sampled-distance 0.05
--maximum-sampled-normal-deviation-degrees 45` to the command below. These example
limits use metres and degrees for these fixtures; they are not production defaults.
Omitting them measures quality with an acceptance status of `not_evaluated`.

| Asset / method | Source | Requested → actual triangles | One CPU chain |
| --- | ---: | --- | ---: |
| Curved pod / QEM | 240 | 180 → 180; 120 → 120; 60 → 66 | 1.813 s |
| Chamfered housing / quad-aware | 432 | 324 → 324; 216 → 296; 108 → 296 | 4.538 s |

Each timing is one unprofiled observation without warmup on Apple M5 Pro, using
the public model API. It includes shared preparation and all three independent
reductions from the original source. Fixture construction, serialization, quality
inspection and additional full validation are outside the timed call. These are
neither medians nor CPU/GPU comparisons; no speedup is claimed.

## Quality and target reachability

The pod has smooth shading, a cylindrical UV seam, UV1 and vertex colors. The
housing has authored quads, three materials, UV islands and sharp edges. Both
sources are connected closed genus-zero surfaces. Their fixed displacement limits
are 10% of the original bounding-box diagonal: approximately 0.412 m and 0.371 m.
This bounds original-cluster vertex displacement, not surface distance.

All six outputs pass full CPU model validation and exact protected-feature audits:
pinned positions, protected edge segments/IDs/metadata and distinct incident corner
UV0/UV1/color/material/shading classes survive. All outputs retain complete channels
and the source meshes remain unchanged. This does not certify interpolation away
from protected features or rendered texture, shading or deformation quality.

The maximum sampled bidirectional surface distances for the pod are **45.6, 77.6
and 146.0 mm**. The housing stays within **0.00004 mm** on the sampled points.
Every represented triangle contributes four deterministic interior samples in
each direction. These are explicitly sampled measurements, not certified Hausdorff
bounds. The deepest pod's maximum sampled oriented-normal deviation is about
**116°**, so passing topology checks does not establish acceptable visual quality.
Nearest-point ties can affect normal comparisons; the report retains their counts.

The housing retains 120 pinned vertices. A connected closed genus-zero triangle
mesh satisfies `F = 2V - 4`, giving a necessary minimum of **236 triangles** with
those pins. Its 216- and 108-triangle requests are therefore impossible under this
policy. This does not explain the actual stop at 296 or prove that 236 is reachable.
The pod's corresponding floor is only 20 triangles. Both deepest outputs still
have edges with unpinned endpoints. The aggregate `protected_or_error_limit` result
does not distinguish link, orientation, contact, displacement and other candidate
rejections; no single stopping cause is inferred.

## Profiling and the next experiment

Separate sampled runs produce exactly the same complete LOD results as the
unprofiled runs. Nonoverlapping stack accounting attributes 369/536 captured pod
samples and 1,642/2,558 housing samples to validation, with repeated triangulation
also visible outside validation. The pod capture is strongly biased toward its
last level, and the housing capture does not cover its whole chain. These are
captured-stack proportions, not complete stage timings.

The strongest concrete follow-up is to reuse validated triangulation inside
`SpatialIndex::new`: it currently calls `validate_topology`, which triangulates,
then triangulates again. Any future experiment must preserve validation order,
rejections, exact contact predicates, resource bounds and complete LOD outputs.
This pass implements no optimization and predicts no speedup magnitude.

## Reproduce a bounded run

From the workspace root, using the pinned toolchain and a fresh output directory:

```sh
cargo run --locked --release -p mesh-model --example deep_lod_assets -- \
  --out artifacts/local/my-deep-lod-assets
```

The [harness](../crates/mesh-model/examples/deep_lod_assets.rs) and
[fixtures](../crates/mesh-model/examples/deep_lod_assets/fixtures.rs) use public
model APIs. The default runs each chain once. Optional `--asset curved_pod` or
`--asset hard_surface_housing` selects one fixture; `--source-only` writes source
validation and policy data. Warmup, repeated timing and separate standalone-level
comparisons are opt-in and were not used for the reported unprofiled measurements.

This run compiled the harness directly with pinned `rustc` against the existing
release model rlib to avoid rebuilding the workspace. Exact linkage, hashes and
commands are recorded in the report. Full outputs and sampled stacks are retained
in a compressed evidence archive (`benchmarks/mesh-deep-lod-assets-2026-10-31-evidence.tar.gz`, archived).
Additional independent checks cover triangle counts, target flags, displacement
bounds, positive signed volume, closed genus-zero topology and sampling coverage.
Formatting and documentation links were checked. Full workspace tests, GPU tests,
native replay and visual/material acceptance were not run for this diagnostic pass.
