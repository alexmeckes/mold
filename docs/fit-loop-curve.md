# Fit an existing loop to an authored contour

`fit_loop_curve` moves an existing closed edge loop to a new authored 3D
polyline while retaining connectivity, IDs, UVs, colors, materials, shading,
seams, creases and stored quad diagonals. Discover its exact contract using
`describe_operation`. Direct operations take `edges`; selection edits take a
named edge selection; programs use a count-checked edge `Target` and scalar
coordinates/strength. Native checkpoints require `fit_loop_curve_v1`.

`points` contains 3..1024 world-space points, with implicit closure (do not
repeat the first point). `landmarks` contains 3..256 entries with `source`,
`point_index` and `pinned`. Each source is an **exact represented f32 position**
uniquely identifying one selected vertex. There is no matching tolerance.
Program coordinates use the existing scalar conversion audit. Resolve anchors
from the current cage; source positions are semantic geometric correspondence,
not generated IDs. If earlier program parameters move the source cage, update
or parameterize its source anchors too.

The first landmark must have point index zero. Later indices strictly increase
and remain below the point count. Landmark array order fixes source traversal:
start at the first source anchor and choose the direction meeting all anchors
in that cyclic order. Scrambled orders reject; edge selection order and generated
entity IDs do not decide orientation. The last span wraps to point zero.
A pinned landmark must equal its authored point and retains its source position.
Other landmarks move to their corresponding authored points.

Within each n-edge landmark interval, targets sample cumulative **authored
polyline arclength** at i*L/n in f64, using a separate local cumulative chart
for each landmark span. This is piecewise linear interpolation, not spline fitting. Unsampled
detours in other spans cannot perturb a local sample. For every interpolated
sample, a conservative f64 forward-error allowance for arc accumulation and
coordinate interpolation must be at most 1e-8 times the minimum source/result
incident edge length and meaningful target motion. Ill-conditioned sampled spans
reject before the f32 placement audit; directly assigned landmarks need no arc
interpolation.
Equal arc intervals can produce unequal straight output edges across corners;
unsampled polyline corners need not appear in the resulting mesh. Strength in
(0,1] interpolates from original positions; partial strength targets do not
necessarily lie on the contour.

The source must contain 3..256 selected edges in one simple loop, within the
[loop shaping budgets and precision guards](loop-shaping.md). Ordinary polygons
must remain planar; arbitrary spatial contours therefore need a compatible
triangle or explicit warped-quad neighborhood. Existing triangle orientation,
fold, precision, contact and complete candidate validation apply atomically.
No automatic topology repair or off-loop falloff is provided by this operation.
See [open-chain fitting](fit-edge-chain.md) for pinned endpoints and an explicit
neighboring deformation region.

Outputs are `faces`, `vertices.moved`, `vertices.pins` and `edges.loop`.
The [runnable scalar example](examples/fit-loop-curve.jsonl) changes an authored
corner and regenerates without persisting generated IDs:

```sh
cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/fit-loop-curve.jsonl
```
