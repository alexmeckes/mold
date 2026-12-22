# Explicit precise modeling boundary

Optimization remains paused. `precise_polygon_mesh_v1` is a separate, opt-in
modeling path for bounded dimensional junctions, local finishing, reference-guided
reconstruction, binary-crease subdivision, shelling and authored profile solids.
Ordinary `PolyMesh`, existing operations and legacy checkpoints retain their current f32 representation.

## Representation and execution

`PreciseMeshV1` stores logical positions as f64 and retains polygon IDs, explicit
quad diagonals, materials, shading, UVs, colors, seams and creases. Import widens
the exact stored binary32 positions; their JSON decimal spelling can change
without changing their represented value. UVs, colors and crease fields retain
their typed f32 representation. Compare those fields by stored f32 bits across
native and API JSON; compare positions by f64 bits, including signed zero. No
rounded shadow mesh is used to validate or publish a precise candidate.

The CPU plans topology and canonical f64 targets. Each changed output position
has an immutable anchor, f32 residual and f32 offset. Mesh edits anchor to
existing source vertices; [profile constructors](precise-profile-solids.md) anchor
new vertices to authored f64 profile corners at z=0. Constructor anchors are
explicit plan metadata, restricted to newly allocated vertices, and reconstructed
from retained commands during native recovery. The configured
GPU computes a compensated local addition, returning an f32 sum and f32 roundoff
component. The host decodes `anchor + (f64(sum) + f64(roundoff))` and validates the
f64 position before publication. The reference executor uses the same recipe
arithmetic. This is GPU position construction with CPU topology planning and
validation; it does not establish fully resident geometry or a scaling advantage.

[WGSL permits arithmetic reassociation](https://www.w3.org/TR/WGSL/#reassociation-and-fusion).
The compensated shader materializes each intermediate through a runtime integer
mask that the host sets to zero, preserving the intermediate bits. Dedicated
Apple M5 Pro/Metal tests exercise nonzero positive and negative roundoff,
cancellation and translated coordinates. Other backends remain unvalidated;
publication still checks the actual decoded output and never substitutes a CPU
result when GPU precision is insufficient.

Validation covers oriented edge incidence, connected vertex fans, corner fields,
explicit quad folds, exact dyadic contact predicates and bounded rational surface
distance. Dimensional publication additionally checks target placement, feature
size, planarity, orientation and motion. Existing mesh-edit anchors must refer to
unchanged source vertices. Authored constructor anchors cannot move an existing
source vertex or bypass feature-relative placement and topology guards.
Generated-core fixed-point residuals, positive-area frames and alternating-core
corner deficits are checked again after decoding. Unsupported geometry rejects
rather than relaxing the existing guards.

## API entry and recovery

Use `capabilities` and `schema` for current discovery. Prepare the source and a
count-checked named face selection through the existing API, then bake any active
program and remove live components before entering precise mode:

This small import example runs in a fresh reference or GPU session. It tests
representation entry; a box alone is not a dimensional-junction input.

```jsonl
{"command":"apply","request_id":"source","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}}}]}
{"command":"precise_begin","expected_revision":1}
{"command":"precise_inspect"}
{"command":"precise_get_mesh"}
```

For existing documents, obtain the revision from `inspect` immediately before
entry. Precise entry creates a separate document identity and revision. Subsequent
requests use the revision returned by `precise_inspect`.

`precise_apply` and `precise_prepare` accept request IDs, expected revisions and
command lists. Use `apply_to_target` with a named selection or output role and
explicit cardinality bounds. `dimensional_profile_junction`, `subdivide`,
`boundary_blending_rows`, position-constrained `subdivision_constrained_fair` and
`subdivision_surface_fit` are supported modeling operations. Explicit
`precise_quad_shell` and `precise_place` selection operations additionally support
[surface solids](precise-surface-solids.md). Spatial `face_bounds`, `edge_bounds` and
`vertex_bounds` targets evaluate the stored f64 coordinates directly. Bounds are
inclusive; face and edge queries test axis-aligned bounding boxes, not clipping.
Other query kinds reject. Union, intersection and difference compose these targets
with checked counts and entity kinds at every node, at most 32 operands, 16 levels
and 256 total target nodes. The discovery response describes the supported command
subset; a legacy command being schema-valid does not make it supported here.

`precise_commit` consumes a preview token; `precise_discard` abandons it. Matching
request IDs recover recorded receipts without another edit. Changed commands
with a reused ID conflict. `precise_undo` and `precise_redo` retain allocator
high-water marks, and stale or foreign previews reject.

`precise_save` and `precise_load` use a separate versioned checkpoint envelope.
Recovery validates geometry, source identity, history, requests and regenerated
plans, in addition to checking the checksum. The 64 MiB checkpoint limit remains.
The precise document also bounds retained transactions to 4,096, commands per
transaction to 256, and named selections and outputs to 4,096 each.

While precise mode is active, ordinary geometry reads, edits and exports reject.
Use the explicit precise getters and the bounded
[precise shell, placement and export APIs](precise-surface-solids.md); start another
session to work on a legacy document. There is no implicit conversion back to world f32.

## Current bounds

This version accepts simple triangles and quads. Dimensional planning currently
starts from the exact imported f32 source; it rejects a second dimensional edit
whose source would require rounding. It requires an immutable background,
`normal_offset` mapping, geometric background normals and explicit physical bands
on every incoming section. Core selection retains the complete central fan and
adds adjacent collar faces only when every corner is strictly inside the full
selected disk. The resulting core must satisfy the existing disk and fixed-boundary
checks. Regeneration can return to the original source through history and submit
new authored parameters. [Precise feature stacks](precise-feature-stack.md)
add immutable-source regeneration for shell thickness/weights and rigid placement;
they do not extend dimensional-junction parameter regeneration. Scalar programs
remain unavailable in precise mode.
Explicit quad shelling, rigid placement and local-coordinate GLB export are
described in [precise surface solids](precise-surface-solids.md).

`subdivide` applies one Catmull–Clark pass to complete vertex-connected components
and accepts precise f64 source coordinates. It preserves binary crease rules,
boundary and seam masks, face attributes and corner-field interpolation. Fractional
creases reject. Affine stencils retain the 64-source-vertex cap and source-edge
conditioning checks; the mesh retains limits of 100,000 vertices and 100,000 faces. Placement must
satisfy both the source-edge-relative `1e-5` bound and the shared target-feature
`2e-6` cap. Actual decoded child quads, contact and manifold checks remain mandatory.

The low-level Rust recipe executor validates the supplied geometry and recipe
error bounds. Operation-specific dimensional guarantees come from plans produced
by the dimensional planner and their retained publication audit context. A
synthetic recipe test alone does not establish dimensional workflow acceptance.

## Local finishing

`boundary_blending_rows` sets physical spacing and incoming directions over
complete quad strips, with authored falloff over successive depths. It accepts
1–64 selected faces, at most 81 selected vertices, 1–16 strips, 2–32 stations per
strip and 1–8 depths. Boundary positions, explicit pins, exterior positions, topology and all
attributes remain unchanged. Source triangle orientation and the boundary angle
bound are checked on canonical targets and again on decoded output. Use the
`patch`, `controls`, `row_i`, `row_i_depth_j`, `pinned`, `matched_boundary` and
`sheet_boundary` output roles for subsequent operations.
Exact no-op rows retain the same publication checks and report zero GPU work;
there is no CPU recipe fallback.

`subdivision_constrained_fair` currently supports authored f64 position targets
on finite one-pass Catmull–Clark samples. Nonempty frame or view constraints
reject explicitly. It operates on a 4–64-face disk with at most 81 vertices and
1–256 samples; sampled neighborhoods require zero crease weights and selected
quads require explicit diagonals. Solver controls and barycentric weights retain
their existing typed f32 schemas. The solver works in an f64 local chart and
checks decoded target error, projected residual, objective, bending reduction,
source orientation, motion and conservative surface distance. The distance bound
is the authored `max_displacement`. Boundary vertices, named pins and exterior
vertices remain fixed. Named sample selections must resolve to exactly one face.
`precise_inspect_fairing` takes `expected_revision`, a count-checked face `target`
and a `subdivision_constrained_fair` selection `operation`. Its report is read-only
CPU planning evidence, including reconstructed target error, bending and
convergence; it does not execute or certify the configured GPU.

Both edits retain the existing shared feature-relative placement cap and exact
contact checks. They use the same precise preview, replay, history and native
recovery APIs as construction. A successful bounded operation does not imply that
an independent surface-quality gate passes.

`scripts/localize_precise_panel_quality.py` maps the frozen original samples and
normal-variation stencils to represented faces without dropping uncovered samples.
`scripts/verify_precise_junction_finishing.py` composes authored count-checked
stages and checks lifecycle recovery, one-pass quality and reference/Metal parity.
Use fresh paths under `artifacts/local/` for all runs.

Run `scripts/verify_precise_dimensional_panel.py --help` for the frozen original
panel construction and recovery driver. It retains the 242 selected faces, 45 mouth
positions, nine physical bands and all 208 canonical coarse targets. Its companion
`scripts/verify_precise_panel_quality.py` loads the recovered candidate and evaluates
the unchanged 2,890-sample gate after one subdivision pass, matching the original
workflow. A second pass is reported separately and cannot replace a failed primary
gate. Construction alone leaves surface quality pending. Use a fresh output
directory under `artifacts/local/`; existing retained reports are immutable evidence.

## Reference-guided reconstruction

`subdivision_surface_fit` fits an explicitly selected connected disk of 4–256
represented quads with at most 324 selected vertices. It is a separate operation;
the existing 64-face local fairing contract is unchanged. The source is limited
to 4,096 faces, 16,384 vertices and 16,384 represented triangles. The selected
boundary, explicit pins and every control shared with exterior faces stay fixed.
Topology, IDs and attributes are preserved. Interior block boundaries are editable:
blocks of at most 81 controls share one coupled solve.

The operation accepts at most 256 f64 position targets and 64 f64 frames on finite
one-pass Catmull–Clark samples. Each frame rotates the frozen source triangle spans
to an oriented normal, optional orthogonal tangent and optional center. Omitting
the center keeps the source sample center. This preserves source spans; it does
not independently rescale the triangle to match a reference surface. Contradictory
shared frame corners reject. View constraints remain unsupported. Barycentrics
and solver controls retain their existing f32 types; targets, directions, centers
and source geometry retain f64.

`bending_weight` is a nonnegative fitting penalty, not a required bending reduction.
Each block solves a coupled positive-definite system for at most 81 controls.
The coupled proposal and an optional coordinate fallback each try at most 24 halved
feasible steps with a nonincreasing combined objective. Nonfinite or nonpositive
factorization pivots reject. Fold, contact, source orientation and distance guards
remain active.
Publication independently rechecks decoded target errors, frame angles, original
motion bounds and projected convergence. A stalled solve rejects. An already
converged source can succeed without motion and reports zero iterations. A valid
fit does not imply that an independent surface-quality gate passes.

`precise_inspect_influence` takes `expected_revision`, a count-checked face `target`,
optional named `pins` and `samples` containing named, exactly-one-face sample
selections and f64 targets. It returns exact nonzero combined control weights,
fixed reasons and current errors. `fully_fixed` samples have a `fixed_error` that
cannot be reduced within this domain. Editable influence alone is not proof of
feasibility. Samples may be outside the selected disk for diagnosis. The inspector
accepts 1–256 selected faces and 1–256 samples.

`precise_inspect_surface_fit` takes `expected_revision`, `target` and the named
`subdivision_surface_fit` selection `operation`. It performs read-only CPU planning;
it does not execute GPU recipes or publish a candidate. Both inspector shapes and
reports are available through `describe_command`; `describe_operation` supplies the
full fitting contract and both inspections. Use `precise_prepare` and the configured
executor for publication, followed by the normal precise recovery APIs. Programs
and ordinary preflight remain unsupported for this operation.

### Independent orientation constraints and private jobs

Set `params.frame_mode` to `orientation` to constrain finite-triangle normals and
optional tangents without preserving source triangle dimensions. Explicit centers
and position targets remain independent f64 constraints. An omitted center adds no
center constraint in this mode. The default `rigid_source_span` mode retains the
previous frozen-span behavior and is omitted from serialized defaults, preserving
historical precise checkpoints. Both modes retain the same topology, attributes,
fixed-control, motion, fold, contact, distance and decoded-error guards. The new
mode uses a bounded nonlinear solve; convergence and feasibility are not guaranteed.
Its corner-target error field is zero because no rigid corner targets are authored.

`precise_inspect_surface_fit_conflicts` accepts the same revision, target and
selection operation as fit inspection. It returns named sample bindings, shared
control support, rigid-mode shared-corner contract conflicts, necessary pairwise
error checks and independently fixed errors. Orientation support corners carry
source positions only for inspecting control support, not synthetic fitting targets.
A rigid contract conflict is distinct from a mathematical infeasibility proof;
passing the diagnostics leaves nonlinear feasibility unresolved.

For long fits, start a private CPU diagnostic with `precise_start_surface_fit`,
passing `expected_revision`, `target`, `operation` and `max_work` (1–1,000,000).
Use `precise_poll_surface_fit` or `precise_cancel_surface_fit` with its `job_id`.
There is at most one active worker and one retained job per session. A new job can
replace a finished job. The captured document identity, revision and authored
inputs remain immutable; polling reports staleness after document changes, and
cancellation remains accessible. Jobs are not native-persisted.

Progress reports the phase, iteration, block, attempt, current projected residual,
objective and rejected-step reason where available in `state.progress`.
`state.last_rejection` retains the latest rejected-step observation when later
checkpoints have no rejection; `state.work` tracks the latest checkpoint. Work
counts deterministic checkpoints, not equal-duration operations. Initialization, individual geometry
checks, factorizations and final validation are bounded by the operation's resource
limits but are not interruptible within each phase. Cancellation is cooperative;
there is no hard wall-time guarantee. Session shutdown cancels and joins its worker.
Budget exhaustion, cancellation, a solver/geometry rejection and worker failure are
distinct terminal outcomes. They do not publish partial geometry or certify
infeasibility. Polling remains responsive while the worker fits.

A completed diagnostic returns a report, not a prepared transaction. Use the
existing `precise_prepare` and `precise_commit` APIs for configured-executor
publication; preparation currently repeats planning. CPU diagnostic completion
alone does not establish GPU execution, recovery or an independent quality gate.
Runtime `describe_command` supplies the exact job and conflict schemas.

## Recorded original-panel result

The retained evidence (`artifacts/precise-modeling-boundary/README.md`, archived) records
exact reference/Apple M5 Pro Metal agreement for the original 1,023-face cage and
its 4,092- and 16,368-face subdivisions. All 45 mouth positions and 208 canonical
coarse targets remain unchanged in construction. Both subdivision levels cover
all 2,890 frozen quality samples. The original one-pass gate fails because normal
variation and worst height error regress; the additional second pass also fails.
This establishes bounded construction and subdivision, not completed surface
fidelity or a production closed-solid workflow.

## Precise finishing result

The finishing evidence (`artifacts/precise-junction-finishing/README.md`, archived) separates
bounded operation support from the unresolved surface gates. The independent Y
finishing workflow passes preview, replay, history and native continuation on CPU
and actual Metal, with exact mesh agreement. Its unchanged 1,156-sample fidelity
gate fails. A separate unmodified-source subdivision control shows that failing
samples on every branch depend entirely on vertices outside the retained local
finishing patch. This limits that particular patch; it does not rule out broader
dimensional reconstruction.

The authored original-panel finishing transaction rejects at the strict quad-fold
guard on both executors before publication. Its finishing quality and recovery
stages therefore remain unexecuted. Smaller-motion authored candidates pass private
reference validation but still fail the unchanged one-pass quality gate. These
previews are discarded and do not establish composed native recovery or Metal
agreement for those variants. The earlier construction-only quality result
above remains the original baseline. No threshold, source coordinate,
fixed mouth or subdivision count was changed to turn either failure into a pass.
