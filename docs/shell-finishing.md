# Shell finishing, hollow sweeps and curve repetition

This milestone adds attributed sheet thickening, bounded shell rims, named-hole
multi-span sweeps and disjoint component copies along sampled paths. Rust owns
sheet offsets, boundary construction, sweep frames, copy transforms and attribute
transfer. The configured executor materializes the resulting position/UV0 recipes;
publication validates the returned mesh. These tools make no new performance claim.

## Public interface

`mesh-cli run` exposes the generated schemas and contracts through `schema` and
`capabilities`. Native checkpoints advertise `shell_finishing_v1`; a checkpoint
containing new payloads in content, history or recorded requests must advertise it.
Continuous program controls accept a literal or a bounded affine reference such as
`{"parameter":"thickness","scale":0.5,"offset":0}`. Counts, segment counts,
materials and policies remain explicit. Use named output roles for replay because
regeneration changes generated entity IDs. Rejection leaves the document unchanged.

| Feature | Model API | Selection/program API | Face outputs |
| --- | --- | --- | --- |
| Attributed legacy thickening | `game::Edit::Solidify` | `game { edit: { kind: solidify, ... } }` | `front`, `back`, `rim`, `faces` |
| Profiled shell | `Operation::ShellFinish { faces, params }` | `shell_finish { params }` face edit | `front`, `back`, `rim`, `faces` |
| Hollow multi-span sweep | `Operation::MultiSweep { params }` | `multi_sweep { params }` constructor | `outer_side_faces`, `hole_<name>_side_faces`, `side_faces`, `start_cap`, `end_cap`, `faces` |
| Curve copies | `Operation::CurveRepeat { faces, params }` | `curve_repeat { params }` face edit | `instance_1` onward, `copies`, `faces` |

The following are exact named-selection JSONL command shapes. Selection `sheet`
contains complete open components; `fastener` contains complete source components. Set `expected_revision` to the current revision.

```json
{"command":"apply","request_id":"shell","expected_revision":0,"commands":[{"command":"apply_to_selection","name":"sheet","operation":{"kind":"shell_finish","params":{"thickness":0.4,"material":2,"rim":{"kind":"round","width":0.1,"segments":4}}},"output_prefix":"shell"}]}
```

```json
{"command":"apply","request_id":"fasteners","expected_revision":0,"commands":[{"command":"apply_to_selection","name":"fastener","operation":{"kind":"curve_repeat","params":{"path":[[0,0,1],[3,0,1],[3,4,1]],"distribution":{"Count":{"count":3}},"start_margin":0,"end_margin":0,"anchor":[0,0,0],"source_forward":[1,0,0],"source_up":[0,0,1],"orientation":{"Transported":{"up":[0,0,1],"twist_degrees":0}},"keep_original":false}},"output_prefix":"fasteners"}]}
```

## Attributed solidify and profiled shell

Existing `solidify` retains its historical geometry: complete open sheets are copied
inward along averaged vertex normals and stitched with straight boundary quads.
Positive finite thickness, unholed logical faces and the existing boundary limits
still apply. It now accepts UV1 and corner colors. Front charts survive, backs reverse
their source charts, rim colors duplicate the boundary owner's endpoint values and
rim UV1 uses edge length by thickness where that owner has UV1. Existing UV0 geometry
and charts retain their previous behavior. Back edges inherit seam/crease metadata.

`shell_finish` selects 1–8,192 unique faces comprising complete open, orientable
components. Logical faces cannot contain polygon holes; annuli assembled from ordinary
faces can have multiple boundary loops. Nonmanifold, branched or closed sheets reject.
Thickness is positive and finite. Rim choices are `{"kind":"straight"}`,
`{"kind":"chamfer","width":0.1}` or
`{"kind":"round","width":0.1,"segments":4}`. Profile width must be positive
and at most half the thickness; round segments are in 1–16. Output is bounded to
100,000 faces and vertices, subject also to the shared validation budgets.

The front retains face IDs and corner charts. A profiled rim moves front boundary
vertices inward by the declared width, adds the profile rings and joins the inward
back sheet. Normal offset and boundary miters define the represented shape; this is
not a constant physical thickness guarantee or a general edge bevel. Acute miters,
collapsed/reversed faces and intersections reject. Ordinary quads receive explicit
diagonals where needed to preserve the represented surface.

Front/back preserve material, shading, UV0, UV1 and colors with the appropriate back
corner reversal. The requested material belongs to generated rim faces. Rim UV0 uses
boundary-edge length by profile arclength; rim UV1 uses that chart when its owner has
UV1, and colors retain endpoint discontinuities. Rim edges are seams. Source edge
protections and face ancestry are retained where defined; unrelated components survive.

## Named-hole multi-span sweeps

`multi_sweep.params.holes` is optional and defaults to `[]`, preserving existing
hole-free callers. Each hole has a unique `name` and the same profile `shape` format
used by the profile constructor. For example, this is a complete program action:

```json
{"kind":"multi_sweep","params":{"profile":[[-1,-1],[1,-1],[1,1],[-1,1]],"holes":[{"name":"bore","shape":{"kind":"rectangle","center":[0,0],"size":[1,1]}}],"spans":[{"control_points":[[0,0,0],[0,0,1],[0,0,2],[0,0,3]],"segments":4,"scale":[[1,1],[1,1],[1,1],[1,1]],"twist":[0,0,0,0]}],"up":[1,0,0],"capped":true,"material":0}}
```

The outer loop is a simple counterclockwise polygon without a repeated closing point.
Hole shapes use the owned profile validation and are normalized clockwise. Bounds are
3–64 corners per loop, at most 16 named holes and 256 section corners overall;
1–16 cubic spans, 2–128 intervals per span, at most 512 total intervals and 8,192
vertices. Holes must be strictly inside the outer section and mutually disjoint.

Adjacent spans share endpoint position, scale, twist and aligned tangent direction;
the join shares one ring. Positive cubic anisotropic scales and radian twist controls
are sampled explicitly. Twist controls stay within ±32π, sampled turns are under
90 degrees and twist changes are at most π/2 per interval. Projected initial `up`
defines profile X, profile Y is tangent cross X, and parallel transport carries the
frame across spans. No guarantee covers unsampled cubic positions or intermediate
continuous section clearance.

Inner and outer sides have separate named roles and perimeter charts; capped ends
are logical faces with named holes. Side UV0 uses perimeter and sampled centerline
arclength, with deliberate seams. Caps use section coordinates. Constructors create
no UV1/colors and preserve attributes of existing appended geometry. Open-ended
sweeps and capped hollow conduits remain distinct explicit choices.

## Curve-following copies

`path` contains 2–257 finite polyline samples. Distances are summed straight-segment
lengths, approximating a curve only to the supplied sampling resolution. Consecutive
samples must differ. Interior stations use the outgoing segment tangent; the final
endpoint uses the incoming tangent. Nonnegative `start_margin` and `end_margin` trim
the usable distance. They must not consume more than the full path length.

`{"Count":{"count":3}}` places **three new instances** evenly over the trimmed
interval; one instance uses its start. This differs from legacy linear/radial arrays,
whose count includes the retained original. `{"Spacing":{"spacing":2}}` starts
at the trimmed start and adds copies separated by that positive distance while they
fit. Either mode must produce 1–16 copies. `keep_original` explicitly retains or
replaces the source; `faces` includes it only when retained, while `copies` contains
new faces exclusively. There is no implicit weld.

The source `anchor` maps to each station. `"Fixed"` preserves source orientation.
`{"Transported":{"up":[0,0,1],"twist_degrees":15}}` aligns `source_forward` to
the path tangent, projects `source_up` to define the source frame, and parallel
transports the destination projected up vector. Constant twist rolls destination up
toward its right axis (`up cross tangent`); degrees must be finite within ±3,600.
Zero/parallel frame axes and reversing transport turns reject.

Copies preserve material, shading, UV0, UV1, colors, explicit diagonals, seam/crease
metadata and source face ancestry. Selection requires complete vertex-connected
components. Coordinate precision uses the shared edge-relative f32 repetition audit;
the output budget is 100,000 faces and vertices. Touching or intersecting copies,
source contacts when retained, or contacts with unrelated geometry reject atomically.

## Acceptance fixture

The shoulder program (`artifacts/shell-finishing/shoulder-program.json`, archived) combines
an attributed curved shell and rounded rim, named-hole conduit and repeated fasteners.
The assembly (`artifacts/shell-finishing/assembly.json`, archived) names its exported parts.
The fixture builder (`artifacts/shell-finishing/build-fixtures.py`, archived) and
verification driver (`artifacts/shell-finishing/verify.py`, archived) reproduce the workflow.
Recorded validation reports provide the exact results for each retained run; the
older curved-surface-detailing fixture remains historical evidence for its open shell.

See the verified results (`artifacts/shell-finishing/verification.md`, archived) for the
completed GPU/reference, native document, glTF, Godot and visual checks.
