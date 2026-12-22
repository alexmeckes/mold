# Constrained subdivision modeling

Four position-only operations extend the [finite form controls](subdivision-form-controls.md):
`subdivision_joint_fit`, `subdivision_constrained_fair`,
`subdivision_curve_brush` and `subdivision_contour_spacing`.
They retain the one-pass Catmull–Clark sample address (source quad, child corner,
child triangle and barycentric weights). Source topology, fields, patch boundaries
and separately selected cage pins remain fixed. Optimization remains paused.

These operations plan bounded geometry on the CPU. The configured reference or
GPU executor constructs the candidate recipe, and validation precedes publication.
Prospective reports are CPU-derived evidence, not GPU execution receipts.

## Joint fitting

`JointFitParams` contains `positions`, `frames`, `views`, `max_angle_radians` and
`solver`. A position is `{sample, target}` with an authored f64 world-space target.
Frames have the same normal, optional tangent and optional center as frame fitting.
Each view contains `{view, points, closed, samples, max_depth_displacement}` using
the existing explicit orthographic correspondence contract. There is one shared
solver; a view has no separate solver settings.

All targets enter one coupled least-squares problem. Position/frame targets measure
three coordinates; views measure their own right/up axes. An address may appear
in several constraint groups. These rows all contribute; incompatible targets
are rejected when final independent tolerances cannot be met. Applying several
individual fitting operations in sequence is not equivalent to this solve.

At most 256 position entries, 64 frames and eight views are accepted, with a total
budget of 256 generated rows including frame corners and view correspondences.
At least one target must influence a free cage vertex. Final original f64 position,
frame center/corner and projected view errors must satisfy `solver.max_error`.
Normals and authored tangents must satisfy `max_angle_radians`. Every view audits
its depth movement across all cage vertices and addressed samples.

`JointFitReport` exposes position, normal, tangent, center and corner maxima plus
per-view errors. The `solver` within each view report repeats the **shared aggregate
solver report**; it is not a separately minimized per-view objective.

## Fairing while retaining surface targets

`FairParams` contains `constraints: JointFitParams`, `bending_weight` and
`min_bending_reduction`. It adds the same finite subdivision bending measure used
by [patch fairing](subdivision-patch-fairing.md) to the joint objective: mean squared
umbrella residuals at refined interior cage-vertex and interior-edge samples,
normalized by the original minimum patch edge squared. It measures one explicit
subdivision pass, not analytic limit-surface curvature.

`bending_weight` is finite in `(0,1e6]`; `min_bending_reduction` is finite and
nonnegative in normalized bending units. The final represented candidate must
strictly reduce bending and achieve at least that absolute reduction. It must also
meet every authored target, angular, depth, motion and convergence bound. A larger
weight does not waive a landmark tolerance. Infeasibility, failure to converge or
insufficient reduction rejects the whole operation.

Surface locks mean the supplied finite tolerances. Cage pins and patch boundary
positions remain exact. The report includes the joint-fit report and independently
measured `initial_bending` and `bending`.

## Curve-guided brushes on a quad cage

`CurveBrush` contains `curve`, `samples`, `mode` and `solver`. The curve has 2–128
ordered `{sample, width, depth, mask}` controls. `samples` explicitly lists 1–256
surface locations whose targets the cage should fit. The caller chooses sufficient
influence samples; this operation does not automatically cover the whole patch.

Consecutive curve source faces must be identical or share an oriented edge.
The curve uses frozen straight chords between evaluated samples. Width is physical
Euclidean distance to those chords, not geodesic distance. Only segments whose
endpoint source faces contain an influence sample can affect it, preventing
proximity alone from reaching other folded parts of the patch.

Width, depth and mask interpolate along the nearest eligible chord. Width is in
`(0,1e6]`, `abs(depth) <= width/2`, and mask is in `[0,1]`. Influence is
`max(1-distance/width, 0)^2 * mask`. Modes use the influence sample's frozen source
triangle normal:

- `inflate`: signed normal displacement by depth.
- `flatten`: normal attraction toward the chord's closest point, offset by depth.
- `pinch`: tangential attraction toward that point, multiplied by `depth/width`.

A zero interpolated mask or no eligible segment gives that influence sample its original target
position, enforced within `max_error`. It does not pin all nearby cage vertices;
use the separate vertex pin selection for exact fixed positions. Unaddressed
samples can move through shared cage influence. Wholly ineffective brushes reject.
The report exposes influenced sample count and maximum original f64 target error.

## Paired contour spacing

`ContourSpacing` contains 2–128 explicit ordered `pairs` and `solver`. Each pair
has `{first, second, gap}`. Each side forms a connected same-face/edge-adjacent
sample chain; original samples must be distinct and gaps noncollapsed. Consecutive
frozen gap directions must have a positive dot product. The operation does not
search for corresponding rims.

Each pair freezes its original midpoint and oriented separation direction. Its
new targets lie symmetrically at half the authored strictly positive gap from that
midpoint. Cage corner pins can be selected independently. The represented result
must retain positive oriented separation. Euclidean/oriented gap error, transverse
error and midpoint error must each fit `solver.max_error`, in addition to the exact
authored target audit. `final_separations` retains each measured sample gap.

These are static sampled constraints. They do not certify continuous clearance
between samples, continuous-time collision avoidance, anatomical closure or contact.
Pinning a cage vertex does not necessarily fix a nearby subdivision sample; those
are different constraints.

## Shared API and bounds

All four accept 4–64 distinct explicit-diagonal quads forming one manifold disk,
at most 81 patch vertices, complete interior fans, zero interior crease weights
and at least one free interior vertex. Existing source resource bounds, conditioning,
represented geometry/contact validation, displacement and quantization budgets
remain in force. Source sample references are revision scoped. Near-coincident
chain points are rejected relative to the chain scale.

All authored positions, views, profile values and gaps are f64 through direct,
selection and Scalar-program interfaces. Barycentric samples and common solver
settings retain the existing f32 contract. Preserve lossless u64 IDs in clients.
Use count-checked named face targets for each sample and independently resolve
vertex pins. Programs resolve all dependencies again after parameter changes.

Discover each operation with `describe_operation`. Read-only `character_surface`
requests use `inspect_` followed by its operation name, plus `selection`, optional
`pins`, `params` and the enclosing request's `expected_revision`. They return
prospective reports without publishing geometry. Outputs preserve `faces`, `patch`,
`vertices.boundary`, `vertices.interior`, `vertices.pinned` and `vertices.moved`.
Native current state, history and retained receipts require the appended
`subdivision_constrained_form_v1` capability.

Runnable programs demonstrate construction, parameter regeneration and baking:

- [Joint fitting](examples/subdivision-joint-fit.jsonl)
- [Constrained fairing](examples/subdivision-constrained-fair.jsonl)
- [Curve brush](examples/subdivision-curve-brush.jsonl)
- [Contour spacing](examples/subdivision-contour-spacing.jsonl)

The [connected head driver](../scripts/verify_constrained_subdivision.py) requires
a fresh output directory under `artifacts/local/`. `--probe` checks edits without
native checkpoint/pose exports; full acceptance uses `--mode both` without that
flag. Neither mode establishes a performance comparison.

The recorded head acceptance (`artifacts/constrained-subdivision-modeling/verification.md`, archived)
retains exact CPU/Metal comparisons, native replay, sampled geometric audits,
neutral/partial-blink/smile exports and visual review. Its coarse head is an
engineering fixture, not a finished anatomical model.
