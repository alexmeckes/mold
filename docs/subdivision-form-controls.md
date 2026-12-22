# Finite subdivision form controls

`subdivision_directional_handles`, `subdivision_frame_fit` and
`subdivision_view_contour_fit` extend the
[finite subdivision controls](subdivision-surface-control.md) with explicit
orientation and orthographic correspondences. They use the same one-pass
Catmull–Clark sample addresses, selected quad disk, separately resolved pins,
regularized cage solver, resource limits, topology/field preservation and named
outputs. Optimization remains paused. Reports are CPU-derived planning evidence;
publication uses the configured recipe executor.

## Directional handles

`subdivision_directional_handles` uses `Params {handles, solver}`. Each handle
contains an explicit `sample` and a `motion` tagged by `kind`:

- `axis {direction, distance}` moves the frozen sample along a normalized world axis.
- `normal {distance}` moves along the frozen geometric normal of the addressed
  represented child triangle.
- `plane {normal, offset}` uses an explicitly authored displacement already lying
  in the plane through the source sample.

Directions are finite nonzero f32 inputs, normalized in f64. Plane offsets must
satisfy `abs(dot(unit_normal, offset)) <= norm(offset) * 1e-7`; incompatible offsets
reject. The operation does not project an incompatible displacement into the
plane. It constructs each target once in f64 from the original represented
sample, then passes represented f32 targets to the common position solver.

The report's `authored_target_max_error` and `authored_target_rms_error` measure
the original f64 target distance. `forbidden_motion_max_error` independently
measures the final actual transverse movement for axis/normal handles, or movement
along the plane normal for plane handles. Both the maximum authored-target error
and maximum forbidden movement must satisfy `solver.max_error`. A frozen normal
is not recomputed as the cage moves. This operation does not infer anatomy or
supply continuous-surface normal constraints.

## Triangle frames

`FrameFitParams` contains `frames`, `max_angle_radians` and `solver`. Each `Frame`
contains an existing `sample`, a desired `normal`, optional oriented `tangent`, and
optional world-space `center`. The sample's barycentric point is the rotation
center; its addressed child triangle supplies the geometric normal and the
oriented tangent along child triangle corner 0 to corner 1. These are geometric
triangle frames, not interpolated shading normals or analytic derivatives.

Normals and tangents are normalized in f64. An authored tangent must be
orthogonal to the desired normal within `1e-10`; incompatible, parallel or
nearly parallel tangents reject. The accepted tangent is projected into the
normal plane and normalized again to remove only that bounded numerical error. Without a tangent the operation uses the unique shortest-arc
normal rotation; opposite or nearly opposite normals require an explicit tangent.
The source triangle is rigidly rotated about the sample point and translated to
`center` when supplied. Its three corner positions become frozen solve targets.
Near-degenerate source or final triangles reject. Shared refined corners are
canonicalized by their source vertex, edge or face identity; inconsistent targets
reject and identical targets are solved once in deterministic order.

There are 1–64 frames. The final represented normal angular error and, when
requested, oriented tangent angular error must independently satisfy
`max_angle_radians` in `(0, pi]`. Both use f64 cross/dot `atan2` comparisons against
the original authored frame. Final center error and error against the original
f64 rotated corner targets must each satisfy `solver.max_error`, independently
of the angular bound and cage `max_displacement`. Reports expose these four
maximum errors, alongside the underlying solver report. The position solver's
working corner targets are represented f32 points; the independent final audit
retains the original f64 targets.

This operation controls bounded sampled triangle frames. It does not guarantee
continuous G1 joins, a limit-surface normal field, or orientation away from the
addressed triangles.

## Orthographic contour correspondences

`ViewContourFitParams` contains `view: {origin, right, up}`, authored 2D `points`,
`closed`, explicitly ordered `samples: [{sample, at}]`,
`max_depth_displacement` and `solver`. Origin and axes use world units. Right and
up must be finite orthonormal vectors within `1e-10`; their cross product defines
the positive depth direction. Oblique world-space views are supported. Before
lifting any target, every origin and authored 2D point component must have
absolute value at most `1e8` times the minimum source edge length. This
operand audit rejects distant views whose coordinate subtraction would lose
local features; final error checks alone cannot repair cancellation.

Polyline points and normalized arclength `at` are authored f64 values. There are
2–1024 open points or 3–1024 closed points, with no zero-length segments, and
1–256 distinct sample addresses. Correspondence arclengths strictly increase in
`[0,1]` for an open path and `[0,1)` for a closed path. Exact f64 polyline
interpolation freezes each 2D target before solving.

The objective measures only the right/up projected errors, together with the
common full cage-motion regularizer and displacement-ball constraints. It solves
a coupled three-dimensional quadratic; it does not constrain world XYZ to a
lifted target point. The final `projected_target_max_error` and
`projected_target_rms_error` compare actual represented samples against the original
f64 authored interpolation in the view plane. They are in model units, not image
pixels; no image resolution or pixel conversion is inferred. The common solver
report's `target_*_error`, objective and convergence residual describe that
projected solve.

`max_depth_displacement` in `[0,1e6]` independently bounds the absolute actual
source-to-final movement along the depth direction for every cage vertex and
all addressed represented samples. The report's maximum covers both groups;
`rms_depth_displacement` covers the samples. It audits actual movement, including
rounding effects, rather than assuming a projected objective preserves depth.
A zero bound requires exact preservation and may reject oblique floating-point
rounding. The final exact authored projected maximum must satisfy
`solver.max_error` independently of the depth bound.

Correspondences are explicit and revision scoped. Neither operation discovers
silhouettes, searches for correspondence, infers a camera or supports perspective.
Use named/count-checked face targets in document programs, re-resolve samples on
regeneration, and inspect each operation's current schema and contract before
constructing requests. Resolve the preserved `patch`, `faces`, `vertices.boundary`,
`vertices.pinned`, `vertices.interior` and `vertices.moved` roles after publication.

## Runnable examples

Use the configured executor, or explicitly choose `run --reference` for CPU
recipe execution. Read the operation schema before adapting these direct requests;
their geometry-derived source sample addresses are revision scoped.

- [Directional handles](examples/subdivision-directional-handles.jsonl)
- [Triangle frame fitting](examples/subdivision-frame-fit.jsonl)
- [Orthographic contour fitting](examples/subdivision-view-contour-fit.jsonl)

The CLI integration test executes these examples. The
[connected acceptance driver](../scripts/verify_subdivision_form_controls.py)
creates disposable head-workflow evidence under a caller-selected fresh
`artifacts/local/` directory. See its `--help` output for invocation and executor
options. The driver retains the connected head cage, posed variants, independent
finite subdivision audits and native/program replay evidence; it does not
establish a performance comparison.

## Recorded acceptance

The connected head acceptance report (`artifacts/subdivision-form-controls/verification.md`, archived)
records directional cheek motion, eyelid/lip frame fitting, oblique view fitting,
native replay and neutral/partial-blink/smile exports on reference and actual Metal.
It includes geometric error bounds, retained screenshots and the coarse fixture's
visual limitations. Optimization remains paused.
