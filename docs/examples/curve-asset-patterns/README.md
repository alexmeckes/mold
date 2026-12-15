# Editable curved handrail and reused posts

[railing.json](railing.json) retains two independent ordinary part documents: a
closed swept handrail and one rectangular post source. The handrail program
defines an authored cubic and samples it into the named `route` path. Both its
sweep and the asset's `posts` pattern depend on that path. The resource frame and
handrail instance frame are identity; resource placement is explicit and does
not depend on an assembly instance. There are no staging translations.

The cubic has endpoints `(0,0,1.25)` and `(4,0,1.25)`, with interior controls
`(1.2,bend,1.25)` and `(2.8,bend,1.25)`. Its fixed 24 intervals produce 25 stations.
The handrail section is a 0.10 m square. Each post is an unchanged
0.07 × 0.07 × 1.10 m box centered at local `(0,0,-0.65)`. A fixed-up frame aligns
local X with the sampled chord and keeps local Z upright; roll is explicitly zero.
Start and end margins are 0.25 m, measured along the sampled polyline.

One atomic parameter batch changes bend `0.5 → 1.0` and spacing `0.8 → 0.6` m.
The handrail source regenerates and post placements update automatically; spacing
changes the generated member count from five to seven. Every post retains the
same source mesh, IDs, attributes, document identity and source revision. These
are static independent parts with an intentional 0.05 m vertical gap between
post tops and the handrail bottom. This is a bounded modeling and instancing
fixture, without a welded or finished railing claim.

Run from the workspace root after building the current CLI separately:

```sh
python3 scripts/verify_curve_asset_patterns.py --out artifacts/local/my-curve-asset-patterns
```

The driver uses explicit CPU reference construction, never builds the binary,
and refuses an existing output directory. It freezes the fixture, comparison
gates and binary hash before modeling, and preserves logs and a failure report
when an attempt fails. Do not rerun over retained evidence. The output includes
baseline/edited standalone HTML viewers, GLBs, assemblies, station reports, the
baseline native checkpoint, final source meshes, the JSONL transcript and
`report.json`. Opening a viewer is optional; generating it does not establish
visual acceptance.

Independent Python arithmetic evaluates the authored cubic at the fixed sample
parameters and measures its polyline chords, rather than calling the kernel's
station planners. It checks every generated station position, incoming chord
tangent, spacing, margin, full orientation matrix, upright axis and transformed
post corner. A separate ring oracle checks every swept handrail vertex and its
planar ribbon volume. Closed oriented source incidence and Euler characteristics
are checked as well. Fixed gates are `1e-12` for f64 station/length comparisons,
`1e-5` m for represented coordinates/frames/clearance distances, and `1e-6` m³
for source volumes. No source coordinate, target domain or guard is adjusted to
turn a rejection into a pass.

The read-only preview reports changed placements and added members plus candidate
station inspection; the published inspection, source meshes and assembly remain
exact. The workflow decodes actual GLB POSITION streams and node matrices and
requires all post nodes to share one mesh. At both variants it checks only two
selected instance pairs: `posts[0]`/`posts[1]` must exceed 0.45 m clearance and
`posts[0]`/`handrail` must exceed 0.04 m. Independent square geometry predicts the
first distance; the authored vertical gap predicts the second. The workflow then
uses one undo/redo cycle and one native reopen followed by the same parameter
edit, requiring exact source, assembly and retained-definition recovery.

This example covers one planar open path and zero roll. Count distributions,
nonplanar frame transport and nonzero roll belong to focused core tests; this
workflow does not certify them. Polyline distances are not analytic cubic
arclength, and the selected static pair checks do not certify all-pairs or
swept-motion clearance. Construction here is CPU reference; clearance and station
inspection are CPU diagnostics. Optimization remains paused, and no actual GPU
or performance result is implied. Consult [asset patterns](../../asset-patterns.md),
[sampled paths](../../path-shaping.md) and
[reusable curves](../../reusable-curves-profiles.md) for the contracts.
