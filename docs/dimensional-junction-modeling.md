# Dimensional junction modeling

Optimization remains paused. This milestone separates a bounded junction patch,
physical section controls, multiple joining rows and existing constrained fairing.
It does not implement an unassisted full remesher. Construction and acceptance
must retain the distinction between CPU topology planning, configured recipe
execution and CPU publication validation.

The contracts below describe the legacy world-f32 path. The separate opt-in
[precise modeling path](precise-modeling.md) now constructs and subdivides the
original panel on CPU and Metal, with exact mesh agreement. Its operation subset
and core-selection rule are explicit; its unchanged surface-quality gate still
fails. Legacy rejection reports below remain historical evidence for that path.

The operations are `dimensional_profile_junction` and `boundary_blending_rows`.
Discover each with `describe_operation` before constructing requests. The
acceptance matrix below is a declared requirement, **not a recorded passing
result**.

## Bounded modeling contracts

The dimensional junction accepts three or four explicitly authored incoming
sections for T/Y or X layouts. A supported complete even central quad fan and its
complete first collar are required; an arbitrary quad disk is insufficient.
Incoming boundary spans may have unequal counts and must be disjoint, complete
physical sections. Boundary, center and radial anchors address the current
source geometry. The original panel's full-section witnesses must include floor,
floor collar, walls, shoulder collar and shoulder transition. The independent Y
has actual floor, two walls and two upper shoulders, with no separate collars.
Selecting a broad context while changing only an outer shoulder does not
demonstrate full-section shaping. The validator checks ordered, resolvable,
transverse rows with coherent signed height. Legacy mode infers its section shape;
curved mode validates explicitly supplied nine-band station spans. Physical band
classification remains an independent witness and caller responsibility.

Select 1..256 distinct quads with a complete even central fan of 6..16 quads and
its first collar, strictly inside the selected disk. Fans of six, eight and ten
use alternating redistribution with source-vertex correspondence. Fans of twelve,
fourteen and sixteen use a generated quartet grid; they have no one-to-one core
vertex correspondence. The coarse dimensional stage shapes the selected
interior before core replacement. Its ideal/represented controls and the core
replacement have their own f64-to-f32 precision audits. There is no separate
single precision audit of every final composite coordinate.

`max_motion` bounds original coarse controls and corresponding alternating-core
vertices, including their final represented displacement from the original source.
Generated quartet vertices instead use the conservative `max_distance` surface
bound. The final composed represented surface is also checked against the
original source with `max_distance`. Both distances are positive and at most
`1e6`; `iterations` is 1..4096 and `tolerance` is in `(0,1]`. Tolerance measures
normalized corner-area deficit for alternating cores or the represented harmonic
residual for quartet grids; it does not waive strict convexity, contact or precision
checks. Exact incoming spans and exterior fields survive both stages.
The bounded quartet fallback accepts its first core-valid layout before the final
composed audits. Those audits can still reject it without trying later layouts;
fallback is not a search for a globally feasible or better-quality junction.

Per-section width, depth, shoulder radius and blend length must generate interior
guides that affect geometry. Signed depth distinguishes a recess from raised
relief in the source section frame; preserve the actual source sign rather than
flipping the original panel to fit the new operation. Fixed incoming positions retain their original
dimensions; an interior dimensional control does not resize an exact incoming
mouth. A branch-angle variant therefore authors a different source fixture and
corresponding independent target before construction. It cannot be simulated by
moving one generated guide by a tiny amount. Check the discovered contract for
the final supported fan, face, vertex and precision limits.

`boundary_blending_rows` retains the existing row-control disk bound of 64 quads
and 81 patch vertices. Each strip has 2..32 station directions and a `spacing`
matrix indexed by depth then station. Its 1..8 depths contain positive incremental
physical distances, rather than normalized interpolation fractions. At depth
zero the operation uses the normalized authored direction. At later depth `d`
it normalizes the blend of that direction weighted by `slope_falloff^d` and the
original source continuation direction weighted by `1-slope_falloff^d`.
Targets accumulate from the preceding target. `slope_falloff` lies in `[0,1]`.
Unsupported continuation fans, overlapping controls, inverted quads or violated
motion/distance/boundary-angle bounds must reject atomically.

Use regenerated `vertices.controls` and `vertices.row_I_depth_D` roles as
count-checked downstream pins. `vertices.row_I` aliases its first depth. Compose
existing [constrained fairing](constrained-subdivision-modeling.md) on a separately
resolved supported disk. Its finite bending reduction, constraints and existing
resource limits still apply. Reaudit physical locks on the final represented
surface after topology changes; a retired source face is not a persistent sample
address.

## Frozen fixtures and parameter matrix

The original curved-panel comparison retains the exact original dimensions,
source, ten physical 17-by-17 grids, both junction targets and all 2,890 samples.
Neither alignment nor omission of samples is permitted. Changing a candidate
parameter does not authorize replacing these original-panel targets.

The separately authored oblique Y armor-channel target is defined in
[`dimensional_junction_oracles.py`](../scripts/dimensional_junction_oracles.py).
Its baseline has branch angles `[-95,25,145]` degrees, unequal incoming counts
`[7,9,11]`, length `5`, full width `1.6`, depth `0.35`, shoulder radius `0.25`,
blend length `2`, and quadratic source curvature `0.01`. Its compact cubic channel
union on a quadratic sheet is deliberately independent of the kernel's guide
generation. These height targets are finite physical expectations, not analytic
continuity guarantees. Fixed source mouths use full width `2`, depth `0.45` and
shoulder radius `0.2`, measured separately from the interior dimensional targets.
Their seven mandatory feature samples explicitly include both lips, both
shoulder-to-wall tangencies, both wall-to-floor corners and the floor center;
the longer rows add shoulder/floor samples. They have real floor, wall and upper
shoulder segments, without separate collar bands. The original panel retains its
own five-band witness requirement. The acceptance manifest predeclares eleven variants:

| Variant family | Declared changes from baseline |
| --- | --- |
| Nominal | All original independent Y values |
| Width | `0.9×`, `1.1×` |
| Depth | `0.9×`, `1.1×` |
| Shoulder radius | `0.9×`, `1.1×` |
| Blend length | `0.9×`, `1.1×` |
| Second branch angle | `−10°`, `+10°` |

Each variant target is derived solely from its authored source parameters, frozen
before candidate tuning. All eleven retain positive section dimensions and shoulder radius
at most `min(width/4, abs(depth))`, matching the actual operation bound. Independent oracle tests require each changed control to
alter the target by more than `0.001` model units on a fixed physical lattice.
This checks target sensitivity; actual operation sensitivity needs construction
evidence. T and X model fixtures also require independently specified expectations;
they do not substitute for the independent oblique Y workflow.

## Acceptance matrix

| Requirement | Evidence and gate |
| --- | --- |
| Original-panel quality | Same ten grids and 2,890 samples; complete height, normal and finite normal-variation metrics; all per-domain deltas and increases retained |
| Joint junction quality | Both original junction normal RMS targets improve by at least 1%; height RMS/max and variation RMS/max have zero regression budget |
| Independent Y variants | Authored source/target manifest hashes; every meaningful variant constructed and compared with its own frozen independent target |
| Full-section shaping | Connected disk and actual floor/wall/shoulder witnesses; all five bands for the original panel; independently measured dimensional effects from all four controls |
| Exact retention | Incoming ordered positions/edges and exterior positions, topology, UV0/UV1, colors, material, shading, crease and seam fields |
| Multiple rows | Every depth and station matches its independently reconstructed physical target; spacing and falloff change geometry; full fan/overlap failures are atomic |
| Composition | Existing constrained-fairing reduction and locked rows, complete finite subdivision, and a valid centered area-normal `quad_shell` with its own subdivision; complete represented paired-thickness audit |
| Execution | Actual reference and Metal executors named; complete indexed mesh comparison and exports; no inferred GPU pass or silent fallback |
| Editing and recovery | Meaningful scalar edits, private preview commit/discard, request replay, undo/redo, baseline and edited native reopen and downstream regeneration |
| Persistence | Existing 64 MiB native bound and 1,024-face shell-source limit; exact scoped references; no native-format or serialization change |

The offline probe initially proposes zero height/variation regression budgets.
The nominal original-panel acceptance freezes these strict joint gates. They must
not be loosened to obtain a pass. `--gates` supports explicitly labeled diagnostic
budgets; such a diagnostic is not the nominal acceptance. No joint quality pass is
claimed here.
The prior [full-profile result](full-profile-junctions.md#recorded-result-and-regressions)
has known variation and height regressions and is retained unchanged.

Freeze a manifest, run the independent tests, or evaluate a complete published
finite-subdivision mesh in fresh ignored directories:

```sh
python3 scripts/verify_dimensional_junctions.py --out artifacts/local/dimensional-manifest
python3 -m unittest discover -s scripts -p test_dimensional_junctions.py
python3 scripts/verify_dimensional_junctions.py \
  --candidate artifacts/local/my-junction/quality/model.mesh.json.gz \
  --out artifacts/local/dimensional-quality
```

The driver writes full measurements and deltas even when joint metric gates fail.
It supplies original-panel quality evidence only. It does not establish new API
construction, backend parity, exports or native recovery.

The separate construction driver accepts an independently authored native source
and a frozen fixture JSON containing `source_native`, `params`, a count-checked
program `target`, source `selected_faces`, and ordered full-band
`incoming_sections`. Optional `finishing_steps` compose independently authored
multiple rows and constrained fairing. Source IDs in offline witnesses remain
scoped to that exact source; program dependencies use semantic targets. An angle
variant supplies a separately constructed native source and its declared `variant`
name. Do not relabel the original source as an angle edit.

`prepare_dimensional_y_fixture.py` gives the independently authored rings stable
semantic material regions for the full patch and row subdisk. It also seeds
nonconstant globally continuous affine UV0, UV1 and RGBA fields, smooth shading,
and seam/crease witnesses on fixed mouths and the retained exterior perimeter.
No retired core edge is marked. The fixture records this exact policy and the
construction driver checks it is populated before testing retention; zero UVs or
absent optional channels cannot stand in for attribute-transfer evidence.

```sh
python3 scripts/verify_dimensional_junction_workflow.py \
  --fixture artifacts/local/my-y-source/fixture.json --mode both \
  --binary target/release/mesh-cli --out artifacts/local/dimensional-y-workflow
```

The construction driver checks ±10% physical edits to all four dimensional
controls, more than `0.001` model units of motion at matched retained source
controls, exact source retention, preview/replay/undo/redo,
native reopening, complete subdivision, shelling and subdivision of the shell.
It measures all eleven declared Y variants when run on baseline and both angle
source fixtures. CPU/Metal comparisons use complete indexed meshes. The shell
oracle independently checks the full represented paired-offset vertex multiset.
The row audit regenerates the junction-only prefix, reconstructs every depth and
station target from explicit source columns, and checks the final rows after
fairing against those targets. It does not infer source correspondence from a
convenient candidate nearest point.
The standalone [two-depth row example](examples/boundary-blending-rows.jsonl)
has passed all eight requests on explicit reference and Apple M5 Pro/Metal,
including a real 10% spacing edit, with equal complete indexed final meshes.
A separate `0.5→0.75` falloff edit changes the represented vertex set by
`0.0106802041` model units and also has exact CPU/Metal mesh parity.
The final nominal reference cage has 305 vertices, 592 edges and 288 quads, with
one component, 32 boundary edges, complete UV0/UV1/RGBA and no represented-triangle
intersections. The 21-face two-depth strip preserves all ten controls exactly
through the separate 30-face constrained fairing. Its finite bending measure
decreases from `0.1893632554` to `0.1510483494`; the frozen source-facepoint error
is `0.04023246` within its loose `0.5` feasibility bound. This is not an exact
subdivision position lock or a broad quality-improvement claim. Independent row
target error is at most `2.40e-7` model units. All four physical Y grids retain
all 1,156 samples after one complete open-sheet subdivision. Against its
independent central target, the nominal height RMS/max errors are
`0.072946605/0.314443859` model units and normal RMS/max errors are
`18.97944/55.48434` degrees. Full coverage does not establish fidelity; no
independent Y fidelity threshold or broad quality pass is established.

The completed reference/Metal matrix constructs ten of the eleven declared
variants: nominal, all eight dimensional edits and branch angle −10°. Each has
all 1,156 physical samples per backend. The +10° source rejects atomically before
construction, so its downstream stages are unexecuted. All twenty available cage
and open-subdivision mesh pairs match exactly, as do their twenty GLB byte pairs.
Independent Khronos validation of all forty GLBs reports no errors or warnings.
All eight dimensional edits pass the greater-than-`0.001` matched-control motion
gate; their maximum corresponding control displacements are:

| Control | −10% motion | +10% motion |
| --- | ---: | ---: |
| Width | 0.0760266 | 0.0760267 |
| Depth | 0.0343303 | 0.0343303 |
| Shoulder radius | 0.0217035 | 0.0216592 |
| Blend length | 0.0103482 | 0.00988021 |

Every surviving variant passes exact incoming/exterior field preservation,
scalar-value native reopening, independent row and finite-fair audits, and complete
open subdivision. All eight dimensional edits also pass private preview, request
replay, undo/redo and discard checks. The largest saved native
is 9,522,255 bytes, within the unchanged 64 MiB bound. All ten area-normal shells
reject on each backend; shell subdivision is therefore unexecuted. These are
required failures, so the construction workflow and full milestone do not pass.

The retained evidence (`artifacts/dimensional-junction-modeling/README.md`, archived)
records implementation revision `9703a12` and frozen workflow executable SHA256
`73a729388b7bce5222397e67f3b9242266f5667a02400292d1864f08e4ce257d`.
Its stage and quality matrix (`artifacts/dimensional-junction-modeling/runs/matrix-comparison/stage-and-quality-matrix.json`, archived)
retains every per-domain metric and all diagnostic increases relative to nominal.
Each Y variant uses its own frozen target; those differences are not an original-
panel same-target quality comparison or a new Y fidelity gate. Portable native
fixtures use gzip only for transport; native format and serialization are unchanged.

Directional Z shelling correctly rejects the exact vertical incoming walls.
The appropriate existing area-normal `quad_shell` also rejects the nominal cage,
at the unchanged dimension-relative f32 placement bound: the reported local
feature bound is `0.03252818` model units. No shell or shell subdivision pass
is established. These finishing failures remain required failures after the complete
independent cage, recovery, quality and backend matrix.
The frozen +10° branch source is rejected on both explicit reference and Apple
M5 Pro/Metal at coarse-profile f32 target placement. Both actual runs verify
that rejection preserves the exact published source mesh and revision; downstream
construction, recovery, subdivision and quality are unexecuted for that variant.
The −10° source produces a cage and complete open-subdivision measurements on
both reference and Metal, with exact complete indexed mesh and GLB byte parity.
Its area-normal shell rejects on both at the strict placement bound.
Separate runs can be compared without repeating geometry using
`scripts/summarize_dimensional_junction_runs.py`; empty rejected-candidate sets
never establish mesh parity.
Superseded source/constraint preparation failures remain separate evidence.

The original-panel feasibility probe uses the exact retained source, full original
five-band incoming spans and signed physical depths. Its corrected selection is
a genuine 242-face disk with 70 boundary edges and all 45 physical mouth vertices
on that boundary. Existing shoulder-edge connector paths and the three complete
cross-section barriers define the disk; the source stays unchanged. Count-checked
geometric queries regenerate the same selection. It records rejection without
shortening the spans or reorienting the source; if construction succeeds, the
strict unchanged-target joint gate remains mandatory:

```sh
python3 scripts/probe_original_dimensional_junction.py \
  --binary target/release/mesh-cli --out artifacts/local/dimensional-original-probe
```

The superseded 170-face probe used the prior operation's arbitrary spans and
therefore did not demonstrate true physical incoming mouths. The corrected actual
242-face probe rejects the actual mixed signed section heights relative to a
straight lip baseline: curved or scalloped backgrounds of this kind are unsupported,
with exact published mesh and revision preserved. No candidate was published, so
the unchanged original 2,890-sample quality requirement remains unmet by the new
operation. The retained prior result independently fails the
strict joint gates because variation RMS/max and legacy maximum height regress,
even though its two normal-RMS targets improve. Rejection and prior-result
measurements must not be presented as a new passing milestone.

Full-history edited
native files previously exceeded 64 MiB; staged finishing files approached that
bound. Further meaningful edit history must be measured rather than assumed to
fit. Keep retained evidence immutable and put new construction evidence in a
fresh directory under `artifacts/local/`.

## Completion acceptance frozen before shape tuning

The completion workflow adds an independent Y fidelity gate to the unchanged
frozen eleven-variant catalog. Every one of the four physical domains must retain
all 289 height samples (1,156 total); domains and coordinates cannot be fitted,
moved or dropped. In each domain, height RMS error must be at most 5% of that
variant's authored absolute depth and maximum height error at most 15%. Finite
normal RMS error must be at most 5 degrees and maximum error at most 15 degrees.
These are physical shape tolerances fixed before completion candidates are tuned:
relative height limits follow authored relief across depth edits, while angular
limits bound slope disagreement and isolated severe shape defects. Every domain
must pass individually; aggregate averages cannot hide a poor central junction.

The policy lives in `scripts/dimensional_junction_fidelity.py`, separately from
frozen target generation. The workflow retains complete height, normal and
variation measurements even when fidelity fails. Variation remains diagnostic
for this Y policy. The original panel independently retains its exact source,
242-face selection, 45 physical mouth samples, ten frozen domains and 2,890
samples, including its unchanged strict zero height/variation regression gates.
The new Y policy cannot substitute for those original-panel requirements.

This policy does not upgrade the retained partial result: its full-coverage
measurements fail the new fidelity requirement. Closed oriented shell construction,
complete shell subdivision, exact source/attribute retention, editable dimensional
changes, native recovery, complete exports and actual reference/Metal comparisons
remain separate required workflow stages. A rejection is a required failure with
its downstream stages unexecuted, even when atomicity succeeds.

Both completion drivers use append-only `protocol.jsonl` recording with each
complete response flushed immediately, then write the complete legacy
`protocol.json` once during finalization, including ordinary rejected runs.
This changes test recording only; engine optimization remains paused. An abrupt
process termination can leave only the flushed append log, which remains useful
for recovery inspection.

The optional curved-section API supplies `params.background` as an immutable
`ReferenceSurface` (`mesh`, explicitly authorized `faces`, and `max_distance`).
Every incoming section then supplies `bands.spans`: nine inclusive contiguous
station-index pairs, ordered shoulder transition, shoulder collar, wall, floor
collar, floor, floor collar, wall, shoulder collar, shoulder transition. The
original fifteen-station mouths use `[[0,1],[1,2],[2,4],[4,5],[5,9],[9,10],
[10,12],[12,13],[13,14]]`. These witnesses are scoped to the frozen source;
program targets still use count-checked semantic selections.

In this mode, width spans the virtual sharp wall corners at `spans[2][0]` and
`spans[6][1]` (original stations 2 and 12), before rounding. Shoulder radius is
the physical circular fillet tangent to shoulder collar and wall. Insufficient
straight segment room rejects rather than shrinking the requested radius. Source
station fractions traverse the remaining straight segments and their respective
half arcs, with the corner station at the arc midpoint. Transverse shifts query
the background again; signed relief follows its hit normal. The full incoming
mouth remains exact. Radius and width describe sampled interior target sections;
normalized branch blending, finite represented triangles and later subdivision
can change measured final sections, so construction alone establishes no exact
analytic dimensional fit. Omitting both optional fields preserves legacy semantics
and omits them from serialized JSON. Using either field requires the appended
native capability `curved_dimensional_sections_v1`, including references retained
only in history or the request ledger.

To probe the new mode against that exact original panel, use a fresh directory:

```sh
python3 scripts/probe_original_dimensional_junction.py --curved-background \
  --binary target/release/mesh-cli --out artifacts/local/original-curved-reference
```

Add `--gpu` and choose another fresh output directory for actual GPU execution.
The reference's projection search bound is 1 model unit; the original candidate
motion and source-distance bounds remain 0.25. The driver records the exact
background snapshot, shading and triangulation metadata and frozen input hashes.
It never marks the legacy background smooth or rewrites its triangles to resolve
projection ambiguity. Only a published candidate proceeds to the unchanged
2,890-sample strict quality evaluation.

`background_normal` defaults to `hit_triangle`, omitted from serialized legacy
requests. The explicit `area_weighted_geometric` policy computes oriented
represented-triangle-area vertex normals independently of authored face shading;
it requires a background and the curved-section capability. The entire authorized reference chart must be unmarked: any seam or nonzero
crease, including one away from the nearest hit, rejects. Each reference vertex
must have a connected incident triangle fan. Disconnected normal fans and
unresolved hit or feature ambiguity reject.
It keeps the same ambiguity rejection policy and does not add a general projection
API. The original-panel curved probe explicitly chooses this geometric policy on
the exact flat-shaded retained snapshot; it adds no authored normal channels and
changes no source shading, coordinates or represented triangles.

The curved original-panel probe measures nominal width from frozen virtual wall
corners 2 and 12 on each witness's declared transverse axis. It requests signed
normal depth `-0.5`, preserving the raised relief in the immutable original
`border.base.section.depth` authoring recipe. Legacy lip interpolation and height
at the same XY coordinate are different measurements; neither redefines this
curved-mode depth. The report retains the legacy measurements alongside requested
dimensions and authoring provenance. Original quality targets remain unchanged.

The current explicit-background mode has a narrower support bound than arbitrary
curved normal-offset profiles. Shoulder collars and walls must be nonempty and
straight in the selected transverse/relief chart within `anchor_tolerance`;
shoulder transitions and the floor must also be nonempty. Floor collars may be
empty. A physical radius must fit both adjacent straight segments. Width motion
uses a background-tangent basis that preserves transverse chart distance, and
signed relief is accumulated separately, so a width displacement does not itself
change requested depth. These rules retain the existing precision, topology,
contact and motion guards.

The actual original-panel explicit-reference and Apple M5 Pro/Metal probes with
the exact 242-face selection,
45 mouth stations, immutable background, nine full physical bands, signed depth
`-0.5` and radius `0.125` reject atomically at `physical radius requires straight
sampled collar and wall bands`. No original candidate publishes; its unchanged
2,890-sample joint quality evaluation remains unexecuted. The independently
reproduced coordinate diagnostic (`artifacts/curved-junction-precision/curved-coordinate-diagnostic/README.md`, archived)
finds sufficient physical room for every radius trim. Its lower-mouth chart wall
residuals are approximately `2.15e-5`, above the unchanged `1e-5` anchor bound,
although the authored physical 3D walls are nearly straight. This diagnostic uses
the frozen witness axes and is explanatory evidence rather than a duplicate of
the kernel's derived area frame.

Nearest represented-triangle projection followed by interpolated-normal relief
is not an inverse of the original authored normal-offset field. If the nearest
point is `b` and the interpolated normal is `n`, the displacement to the source
need not equal its scalar projection times `n`. Normal offsets can also change
world transverse coordinates on a curved background. Thus the chart mismatch
cannot be corrected by merely increasing the straightness tolerance.

A proposed future design would solve the bounded inverse chart
`p = b(u,v) + h*n(u,v)` on the authorized immutable background triangles, with
explicit convergence, residual, barycentric, distance and multiple-root checks.
Width would operate on baseline transverse coordinates; depth would remain the
independent signed normal coordinate. Physical source collar/wall chords and
station reconstruction residuals would be distinguished from actual folds and
transported explicitly around the target fillet. The retained nearest-mode result did not implement this inverse chart or residual
transport. Explicit normal-offset mode below adds bounded inverse coordinates and
dimensional-delta transport; its original-panel acceptance is measured separately.
The present normalized branch blending does not
guarantee target fidelity; the frozen original joint gates remain mandatory.

The [coordinate precision prototype](coordinate-precision-prototype.md) separately
compares complete private f64 and anchored shell candidates against the frozen
placement failures. Its numerical results support a deliberate representation
change; they do not provide production shell publication, native replay or GPU
execution of precise coordinates. The retained fidelity reassessment (`artifacts/curved-junction-precision/fidelity/README.md`, archived)
also leaves every previously constructed Y variant below the adopted shape gate.
The retained nearest-mode milestone remains partial. Improved junction shape
fidelity and the production solid workflow still require independent acceptance;
explicit inverse-chart support below does not by itself clear those gates.
Optimization is paused.

## Explicit normal-offset chart mode

`background_mapping` defaults to `nearest` and is omitted from legacy JSON.
The opt-in `normal_offset` mode requires an explicit background and
`background_normal: "area_weighted_geometric"`, plus the appended native
capability `dimensional_normal_charts_v1`. It addresses the inverse-coordinate
problem `p = b(u,v) + h*n(u,v)` on immutable represented background triangles.
Baseline transverse coordinates define the virtual width; signed normal relief
defines depth. The chart frame comes only from the immutable reference's total
oriented triangle-area normal and first oriented boundary edge. The profiled
source area normal supplies an orientation guard; it does not set chart metrics
or supply fallback axes. Supported references are unmarked connected oriented
disks with hole-free polygons, positive projected triangle areas and a convex
simple projected boundary without backtracking or self-contact. Geometric
normals must share a strict hemisphere, and a global contraction bound must be
less than 0.9. The solver admits at most 2,048 represented triangles and 512
iterations, auditing the finite height envelope, signed distance, barycentric
coordinates, Jacobian and feature/roundoff-derived reconstruction residual.
There is no nearest-mapping fallback. Bounded solver convergence, reconstruction residual, authorized
triangle coordinates, distance and ambiguity remain independent rejection
conditions. Default nearest-mode replay is unchanged.

The original driver exposes `--normal-offset`, which implies the same exact
curved background, physical bands and geometric normal policy. All original
candidate bounds, frozen source, 242-face selection, 45 mouth stations and
2,890-sample strict quality requirements remain unchanged. Frozen virtual corner
widths remain the baseline widths because these corner witnesses have zero
normal relief. This mode is an explicit construction choice; it does not retarget
the independent quality oracle or establish a passing original workflow.

`scripts/diagnose_dimensional_normal_chart.py` independently solves the 45 frozen
mouth positions using finite-difference Newton steps per background triangle.
It records reconstruction, signed relief, baseline widths and collar/wall
straightness in the frozen witness axes. Its bounded XY seeds and single found
solutions are numerical diagnostic evidence, not a proof excluding other roots.
Kernel convergence and root-exclusion certificates must be verified separately.

Normal-offset dimensional guides use bounded topology-qualified correspondence.
Opposite-edge routes through selected quads carry an exact incoming section and
station identity and stop before the central fan. Conflicted, unclaimed or central
controls remain at their source positions. A matched control receives the
station's dimensional delta (target transverse coordinate minus that mouth
station's source transverse coordinate, and the analogous signed-relief delta),
weighted by inward blending. This preserves source longitudinal drift and relief
residuals rather than collapsing controls onto parallel copies of a mouth.
The background is queried again after width motion. These are bounded control
guides, not a general full-band or central junction fidelity solution.

The synthetic API workflow accepts `--normal-offset` to exercise explicit mapping
and geometric normals with the same exact source native. It records the effective
fixture independently, checks exact native parameter preservation and the new
capability, then tests preview/commit, replay, undo/redo, native reopen, boundary
and exterior fields, background-miss atomicity and actual backend mesh/GLB parity.
Its original default remains nearest mapping. A passing synthetic normal-offset
workflow cannot replace the original-panel inverse diagnostics or strict quality.

A separate explicit `--normal-offset --small-motion-control` synthetic workflow
sets every incoming `blend_length` to 1024 while preserving its source and other
dimensions. It requires the normal-offset flag and records the limited scope and
all effective blend lengths. This predeclared small-motion control exercises API
recovery under the unchanged placement guards; it is not the nominal blend-2
fixture, original-panel acceptance or a shape-fidelity pass. Normal-offset mode
alone never changes blend length, and the original probe has no such override.
The nominal synthetic blend-2 placement rejection remains a separate required
regression result rather than being relabeled as this control.

The inverse-chart evidence (`artifacts/inverse-profile-charts/README.md`, archived) records
45 successful original-mouth kernel inverses with passing band validation and
independent per-sample agreement. This clears the recorded nearest-chart band
mismatch for the bounded inverse mode. It does not clear the following placement
stage: the unchanged original 242-face construction rejects atomically on explicit
reference and actual Apple M5 Pro/Metal at the coarse dimension-relative f32
placement bound. Its strict original 2,890-sample quality evaluation remains
unexecuted. The independent 208-control catalog audit finds ten placement failures
without source-to-result triangle orientation failures; its minimum feature scale
is unchanged, so increasing that scale or dropping samples is not a remedy.

The separately labeled blend-1024 synthetic normal-offset control passes API
publication/recovery and exact complete indexed mesh and GLB comparison on both
executors. A final verification binary reproduces the same candidate meshes and
GLB bytes as the workflow snapshot. The original blend-2 synthetic control still
rejects at placement and retains its separate regression test. No normal-offset
shape-fidelity improvement, original passing candidate or production closed-solid
workflow is established by the small-motion control.
