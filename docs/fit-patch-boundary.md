# Fit a quad patch from its boundary

`fit_patch_boundary` reshapes one existing connected quad disk from an authored
closed 3D polyline. It retains topology, IDs, corner fields, seams, creases,
materials, shading and stored quad diagonals. The patch boundary receives the
same landmark correspondence and per-span arclength targets as
[loop curve fitting](fit-loop-curve.md). Its free interior redistributes through
[uniform vertex-spokes ARAP](arap-deform.md). Discover the authoritative contract
and exact schemas with `describe_operation`.

Direct operations take `faces`, `points`, `landmarks`, `pins`, `strength` and
`params: {iterations, tolerance}`. Selection edits consume a named face selection
and optionally name a separate vertex selection in `pins`. Scalar programs use a
count-checked face `Target`, scalar point/landmark coordinates and strength,
`iterations` and scalar `tolerance`; their optional `pins` is a separate
count-checked vertex `Target`. Native recovery requires `fit_patch_boundary_v1`.
All anchors identify boundary vertices by exact represented f32 source position;
resolve the current cage before authoring correspondence. They are revision scoped.

Strength in (0,1] scales boundary motion before solving. Interior propagation is
the existing ARAP graph solve with uniform weights over represented triangle
spokes, including each stored quad diagonal. There is no distance-based falloff
or post-solve interpolation. Pin placement controls which interior vertices stay
fixed and therefore how deformation distributes. Explicit pins and pinned
landmarks stay exactly fixed; a pinned boundary vertex must already equal its
strength-scaled target. Every vertex outside the selected patch remains exact.
Shared boundary vertices move neighboring owner faces, which undergo the same
complete final geometry validation. No boundary-only intermediate is published
or required to pass validation. Exactly unchanged constraints preserve source
positions after the complete solver and input audits; this does not snap small
authored motion to zero.

Select 1..256 explicit-diagonal quads without holes, forming one consistently
oriented manifold disk with one 3..256-edge boundary. Interior vertices cannot
attach to outside faces. The source is bounded to 4096 vertices, 8192 edges and
4096 faces, with at most 1024 faces incident to boundary vertices; at most
512 free vertices and 16384 triangulated graph edges enter
the solve. Affected faces, including neighboring owners, must be triangles or
explicit-diagonal quads without holes. Existing ARAP constraints retain three
noncollinear hard constraints per touched component, nonsingular factorization,
1..256 iterations and tolerance in 1e-7..1e-2. The operation requires convergence,
represented stationary residual and precision checks, and complete topology,
fold and contact validation. Rigid rotations retain ARAP's existing support.
Contour targets also retain local arclength cancellation and travel-relative
f32 placement guards. Any failure rejects the complete transaction.

Outputs include `patch` (selected faces), `faces` (all affected owner faces),
`vertices.boundary`, `vertices.interior`, `vertices.pins`, `vertices.moved` and
`edges.loop`. Existing ARAP roles `selected`, `pinned`, `handles` and
`fixed_surrounding` remain available. Affected faces retain self ancestry.
`vertices.pins` names both explicit pins and pinned landmarks. Boundary handles
are exact constraints and may remain unmoved; use `moved` to inspect actual
represented displacement.

The [runnable scalar example](examples/fit-patch-boundary.jsonl) constructs an
inset four-quad cap, moves its boundary and interior, then regenerates a contour
height without storing generated IDs:

```sh
cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/fit-patch-boundary.jsonl
```

Reference execution is explicit CPU diagnostic execution; GPU recipe execution
requires the actual configured adapter. The solver and publication audits remain
CPU work in either mode.
