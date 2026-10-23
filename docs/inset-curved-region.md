# Width-driven curved region inset

`inset_curved_region` constructs support rings from widths and depths on a bounded
connected quad disk. It retains the original boundary and cap graph, redistributes
the cap interior, and derives ring positions from the source surface. Discover
its schemas with `{"command":"describe_operation","operation":"inset_curved_region"}`.

Direct operations use `{"kind":"inset_curved_region","parameters":{"faces":[...],"params":{...}}}`.
Selection edits use `{"kind":"inset_curved_region","params":{...}}` on a named face
selection. `params` contains a finite nonzero `projection_normal` and 1..4 `rings`,
each `{ "chart_width": 0.1, "depth": -0.05 }`. Programs use the selection shape;
normal coordinates, widths and depths accept Scalars, and the face target must
have count bounds within 2..32. Targets resolve again on every regeneration.

`chart_width` is the absolute inward supporting-line distance from the original
boundary in the orthographic chart perpendicular to normalized `projection_normal`.
It is **not geodesic distance or local surface-tangent width**. Widths must be
finite, positive and strictly increasing. Convex corners use parallel-line miters
of at most eight widths. Collinear boundary samples translate inward and retain
their source ordering. The projected boundary must be convex; source triangles
must have positive well-conditioned projected area. Offset collapse rejects.

Each generated ring point is lifted from its chart position onto the original
represented source triangles using projected barycentric interpolation. `depth`
then displaces it along normalized `projection_normal`. Depth is absolute from the
original surface, not incremental from the preceding ring. At depth zero, generated
vertices lie on the source triangles; the new quad faces may span source triangle
boundaries and do not promise identical surface coverage or analytic curvature.
The source must be a single-valued surface in this chart; inconsistent multiple
lift heights reject. The source's explicit quad diagonal determines the lift.
Triangle containment allows a `1e-7` barycentric tolerance. Near shared edges,
candidate lift heights must agree within `4e-7` times chart extent. Surface
placement is subject to these tolerances and the f32 bounds below.

Cap interior chart displacements solve a positive mean-value graph Laplacian with
the last ring's boundary displacement as Dirichlet data. Linear precision preserves
the source chart at zero displacement and distributes narrowing through off-center
interior vertices. Interior guides then use the same source-triangle lift and the
last ring's depth. This retains connectivity and deterministic positioning, without
claiming preservation of angles, volume or a subdivision limit surface.

The shared [quad region inset](quad-region-inset.md) constructor audits winding,
strict convex output quad corners, full-mesh collisions, precision and attributes.
There are 2..32 source quads, 4..64 boundary samples, at most 64 ring-plus-interior
guides and 64 generated quads, 32768 source edges, and conservative
pre-retirement bounds of source vertices plus guides <=16384 and source faces
plus generated faces <=4096. The source also has at most 16384 represented
triangles. Source interior valences must be 3..5 and chart fans well conditioned.
UV0/optional UV1/colors must be coherent; material and shading uniform. New fields
sample the nearest source triangle at each displaced guide. Outside faces, original
boundary positions and persistent edge policies remain exact; retiring protected
edges and incompatible fields reject atomically. New edges are unmarked. Before rounding to f32, coordinates are bounded by
`1e8` times the minimum local feature and rounding error by `8e-6` times that
feature. The feature minimum includes source edge lengths, ring width gaps,
nonzero depths and nonzero successive depth differences. Requested tiny offsets
that disappear at large translations reject. Interior solve rows are normalized;
small pivots and residuals exceeding `1e-8` of that feature minimum reject.

Outputs match the authored inset: `cap`, `band`, `band_N`, `faces`/`patch`,
`edges.loop_0` and `vertices.loop_0` for the original boundary, subsequent `loop_N`
for generated rings, `outer`/`inner`, and `edges.loops`. Resolve these after edits.
Native content, history and abandoned receipts require `inset_curved_region_v1`.

Run the [scalar example](examples/inset-curved-region.jsonl) from the workspace root:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/inset-curved-region.jsonl
```

It constructs a four-quad disk, adds two rings and regenerates depth. Reference
execution explicitly uses the CPU diagnostic executor. Actual GPU execution is
separately configured and includes CPU planning and publication validation.
