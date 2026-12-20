# Finite subdivision surface controls

These position-only cage controls measure explicitly addressed samples of one
Catmull–Clark pass. They preserve cage topology and existing fields, and require
bounded supported quad neighborhoods. They do not fit an analytic limit surface.
Discover the current operation shapes and limits through `describe_operation` and
`schema`; direct operations use revision-scoped IDs, while selection and program
wrappers resolve their own named or count-checked targets, including pins.

## Sampled handles

A `subdivision_surface::Sample` names an original quad `face`, its child `corner`
(0–3), the child's `triangle` (0–1, ZeroTwo split), and three barycentric weights.
The child quad runs from the updated source corner through the outgoing edge
point, face point and incoming edge point. Weights must be finite, nonnegative,
and sum to one within 1e-6; interpolation normalizes the accepted weights in f64. `Handle` adds a world-space target. The solver moves free cage
vertices within `max_displacement` of their original positions, retains automatic
boundary constraints and authored pins, and uses regularization toward the original
cage. Its report measures final represented f32 sample errors and solver residual.
`max_error` bounds every authored sample's distance to its fixed target.

## Authored contour correspondences

`subdivision_fit::ContourParams` contains finite authored `points`, `closed`,
explicit `samples` and shared `solver` settings. Each `ContourSample` pairs a sample
address with normalized authored-polyline arclength `at`. Open polylines require
at least two points; closed polylines at least three. Consecutive points, including
the closed seam, must define nonzero segments. Sample arclengths strictly increase
in [0,1] for open paths and [0,1) for closed paths. Do not repeat a closing sample.
There are 1–256 samples and at most 1024 authored points.

Targets are interpolated once in f64 along the authored polyline and remain fixed.
The core solver receives these targets rounded to f32; `authored_target_max_error`
and `authored_target_rms_error` independently measure final distances to the original
f64 interpolated points, with the maximum also required to satisfy `max_error`. No nearest-curve search or hidden correspondence switching occurs.
A successful fit certifies the discrete requested correspondences only. It does
not bound the intervening contour, establish a continuous closed intersection,
or promise tangent matching or silhouette accuracy.

## Selected reference patch samples

`subdivision_fit::PatchParams` contains an immutable `ReferenceSurface`, explicit
`samples` and shared `solver` settings. The reference owns a mesh, 1–1024 distinct
selected face IDs and positive finite `max_distance`. Queries inspect only those
faces, even when a closer unselected layer exists. The 1–256 sample addresses must
be distinct. Empty, invalid or degenerate targets reject.

The adapter evaluates original subdivision samples and freezes their nearest
selected-reference points as handle targets, rounded once to f32. Initial misses beyond `max_distance`
reject. After solving, it independently queries the selected reference again from
the final represented samples; final misses reject as well. Distances to each original f64 frozen point, each rounded f32 solver target, and
the final nearest-reference point must all satisfy `solver.max_error`. The report retains separate initial/final reference maximum
and RMS errors, original f64 frozen-point errors in `frozen_target_max_error` and
`frozen_target_rms_error`, and the solver's rounded-target errors. Nearest queries use
approximate f64 distances over represented triangles and deterministic ties; they
do not infer a semantic layer or repair an ambiguous authored selection.

This is sampled one-way fitting. It supplies no whole-polygon distance bound,
reverse reference coverage, continuous correspondence, or limit-surface guarantee.
Inspect the report and validate the intended asset at an appropriate sample density.

## Layer envelopes and inspection

The direct `subdivision_surface_handles` operation carries `handles` and solver
`params` separately. Its selection/program wrappers instead use
`params: { handles: [...], solver: { regularization, iterations, tolerance,
max_displacement, max_error } }`. Contour and patch fitting use their model parameter
fields inside `params`, including the nested `solver`. In selection wrappers,
each sample's `face` is a named face selection; in programs it is a separately
resolved exactly-one-face `Target`. Program solver controls accept scalar
parameters. Optional pins resolve independently. Source sample face targets resolve again on
regeneration. Reference faces are numeric IDs belonging to the embedded immutable
reference mesh; they do not refer to current document faces.

Revision-guarded `character_surface` inspection kinds
`inspect_subdivision_surface_handles`, `inspect_subdivision_contour_fit` and
`inspect_subdivision_patch_fit` accept `selection`, optional `pins`, and the same
`params` envelope as selection edits. They return prospective CPU-derived reports
without publishing an edit; these reports are not GPU execution receipts.


## Bounds, objective and execution

Each operation requires a connected quad disk of 4–64 distinct faces and at most
81 unique patch vertices, with at least one unpinned interior vertex. All interior
fans must be complete. Samples support manifold valence 3–16; poles within that
range use the Catmull–Clark stencil rather than a regular-grid approximation.
Sampled neighborhoods reject nonzero creases, including incident edges consulted
by their stencils. Existing crease attributes elsewhere remain preserved.
Sources are bounded to 4096 faces, 16384 vertices and 16384 derived triangles.
Existing geometry, topology, intersection and field checks still apply.

`regularization` and `tolerance` are finite in (0,1], `iterations` is 1–256,
`max_displacement` is positive, at most 1e6 world units and at most ten minimum
selected-patch edge lengths, and `max_error` is positive and finite. Cage placement
uses an explicit inverse-solver quantization bound, rejects triangle reversals/collapses,
and independently validates the final mesh. Sample evaluation rounds each refined
point once to f32 before barycentric interpolation, matching ordinary subdivision.
Its ordinary-subdivision precision tolerance is 1e-5 times the minimum edge length of the complete source;
an unrelated tiny edge can therefore conservatively reject an otherwise local fit.

Let L be `normalization_edge_length`, the minimum selected-patch edge length.
The reported objective is the mean squared final represented sample-to-target
error divided by L², plus `regularization` times the mean squared free-cage
vertex displacement divided by L². The initial fidelity term is zero. Publication
requires a nonincreasing actual represented objective and improving target error;
a represented no-op is accepted only when all original targets already meet the
error bound. The continuous solve is rounded to f32, with bounded inward ULP repair when
rounding would exceed an active displacement radius. `max_quantization_error`
reports the maximum world-space Euclidean difference between a final represented
free cage vertex and its continuous iterate, including that repair.
`normalized_quantization_error` divides this maximum by L and must be at most
`tolerance / 2`. Both source and candidate coordinates retain the local-feature
conditioning bound of 1e8, and ordinary-subdivision sample rounding still obeys
its own source-edge-relative 1e-5 audit. These inverse-solver rules do not change
existing fairing or extrusion precision contracts.

The projected coordinate-minimizer residual uses normalized cage
coordinates and the affine surrogate with original rounding offsets frozen.
`converged` certifies that residual at the requested tolerance, not stationarity of
the discontinuous rounded-sample objective. Final actual errors remain separately
audited after rounding.

The CPU plans and audits these bounded solves and emits literal position recipes.
The configured executor constructs the candidate; GPU execution failure has no CPU
fallback. Read-only reports are CPU-derived. Native replay requires
`subdivision_surface_control_v1`. See the [runnable JSONL example](examples/subdivision-surface-control.jsonl)
and [transaction/execution guide](modeling-foundation.md#execution-and-publication).

The [fitting continuation example](examples/subdivision-surface-fitting.jsonl)
also queries a current sample, fits an authored contour and fits a selected
reference plane. It explicitly bakes the parameterized grid before continuing
with named selection edits; those later edits are ordinary document history.

Before authoring absolute targets, query current finite sample positions with
`character_surface` kind `sample_subdivision_surface`, supplying `expected_revision`
and `samples` (1..256 entries). Each entry uses the same named exactly-one-face
sample address as selection edits. The CPU-derived result contains `points` in
f64 and `subdivision_levels: 1`; it needs no primary patch selection and leaves
the document unchanged. Resolve again after changing the document revision.

Validation checks the cage and requested finite samples. It does not certify
every unsampled part of the refined surface. Evaluate subdivision and inspect
the intended poses before accepting a complete asset.

The connected head verification (`artifacts/subdivision-surface-control/verification.md`, archived)
records cheek, eyelid and lip edits, native continuation, partial blink and smile,
exact CPU/Metal comparison and visual limitations.
