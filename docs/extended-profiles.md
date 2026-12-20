# Flexible profiles in editable chest armor

Optimization remains paused. The [chest armor example](examples/extended-profiles.jsonl)
authors a recessed closed border, an oblique three-arm reinforcement with a widening
attachment station, and a groove opening through the true sheet boundary. A centered
authored-direction shell and one finite Catmull–Clark subdivision pass follow the
completed surface. This is an editable construction example, with semantic,
count-checked graph and station targets rather than generated numeric IDs.

Discover `quad_profile_network_extended` and `directional_quad_shell` through
`describe_operation` before sending dependent requests. The extended operation uses
`params: {section: ..., shoulder_spacing: [...]}`. Its `section` retains the curved
profile section envelope: `refined.profile`, physical floor/shoulder collars,
sampled wall offsets/depths and the finite end-blend controls. Stations vary outer
half-width, floor half-width and signed depth at authored graph vertices. Their
vertex targets resolve independently on each regeneration. Shoulder spacing adds
ordered fractions within the physical shoulder collar; these are explicit cage
rows, not a change to analytic continuity guarantees.

The selected source contains 1–256 distinct ordinary, consistently oriented,
convex planar quads. An interior tree uses one disk and 1–32 embedded source edges,
node degree at most four, supported turns and oblique Y sectors. A cycle uses one
annulus with exactly two even source rims, each containing 4–256 vertices, and
3–32 interior edges forming a single simple convex degree-two circuit. Both rims
and the unselected island remain fixed. This is not arbitrary cyclic graph or
multiply connected patch support. A tree permits at most one true transverse
boundary-leaf outlet, with the existing mouth clearance and correspondence checks.
The ordinary source perimeter remains fixed outside that outlet. Angle, miter,
contact and represented-precision checks can reject graphs meeting these counts.

There are at most 33 distinct tree stations or 32 circuit stations. Each station
has finite `0 < floor_width < width` and a nonzero depth with the default depth's
sign and magnitude at most `max_displacement`. Unspecified graph nodes retain
default values. Wall-knot offsets are normalized by the default
`width-floor_width` span, and knot depths by default signed depth; those fractions
are mapped into the corresponding interpolated local section. Stations therefore
change the physical wall spacing and depth together. There must be 1–8 increasing
sampled wall knots; legacy `support` fractions are empty. The floor collar must
be positive and smaller than every station's floor half-width; the positive
shoulder collar must not exceed any outer half-width. Taper floor collars must
also be smaller than taper length. Shoulder spacing contains 0–8 strictly
increasing fractions in `(0,1)` and samples the physical interval from `width` to
`width+shoulder_collar`. Extra rows do not relax precision or downstream shell
budgets. Circuit end controls validate but have no leaves or caps to shape.

Source budgets are 4,096 faces, 16,384 vertices, 32,768 edges and 16,384 triangles;
generated output budgets are 8,192 faces and 32,768 vertices/triangles. Adjacent
tree graph nodes retain the minimum segment-length to half-width ratio of three.
Selected source fields require coherent UV0, optional UV1 and corner colors,
uniform material and shading. Generated fields sample source triangles;
discontinuities and marked retired interior edges reject. Unselected entities
and supported boundary fields remain exact. Named output roles include `floor`,
`walls`, `shoulders`, `junctions`, `turns`, `runs`, `caps`, `tapers`, `mouths`,
`profile_N`, the two collar roles and `shoulder_transition`. Additional shoulder
rows expose `vertices.shoulder_row_N` and `edges.shoulder_row_N`; circuit rail
roles additionally distinguish `inner` and `outer`; unqualified rail roles
aggregate both sides. Circuit `vertices.turns` and `vertices.junctions` are empty
center roles rather than invented source-center vertices. Discover current exact role
lists and cap controls from the operation contract rather than assuming a role's
cardinality. Native programs, history and receipts require
`flexible_profile_networks_v1`.

Extended taper caps choose a structured grid on chart-orthogonal graphs when its
represented convexity passes. Oblique branches use a strict six-quad cap core with
two interior valence-three controls per leaf; a structured candidate that fails
its represented convexity check can use the bounded triangle-midpoint fallback.
`end_blend.pole` lies in `[0.25,0.75]` and maps the oblique controls to tip fraction
`0.25+0.5*pole`, giving an actual fraction in `[0.375,0.625]`. Optional end rows
remain homothetic cap-floor insets. `vertices.end_grid_controls` identifies the
chosen template's interior controls and has variable cardinality and valence.
It is not a guarantee of regular valence-four controls or analytic tangent
continuity. The older blended operation retains its own cap policy and replay.

The example starts with a regular grid and uses count-checked vertex-row transforms
to author a sparse physical grid. It moves the central graph node to make all three
Y sectors oblique. The closed border selects a lower-left annulus and preserves its central
island exactly. The reinforcement occupies a separate upper-right patch. The
outlet uses a third planar patch and a leaf on the actual sheet perimeter.
These are separate supported patch operations on one connected sheet. This does
not imply arbitrary disconnected graph components or overlapping profile patches
can be passed to one invocation.

The border uses outer/floor half-widths `0.125`/`0.0625`, a `0.03125`
floor collar and a `0.0625` shoulder collar. The broader shoulder band is an
authored precision choice for the subsequent subdivision, whose tolerance depends
on the complete source's shortest edge. In this shell that edge lies in the
outlet cap at about `0.0236403`, giving a stencil tolerance near `2.36403e-7`.
An earlier `0.015625` shoulder collar produced a valid cage and shell but rejected
subdivision under the existing bound. No precision bound was relaxed.

`rib_depth`, `thickness` and `end_pole` remain live program parameters. The right-hand attachment
has independently authored width, floor-width and depth station controls. The
reinforcement includes one shoulder row at half its physical collar width. The
source graph and station vertex queries resolve again when the program regenerates.
Keep all controls as f64 and all entity identifiers as lossless u64 values in clients.
References returned by a prior revision cannot be reused after regeneration.

Run from the workspace root with the pinned toolchain and committed lockfile:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release -p mesh-cli
python3 scripts/verify_extended_profiles.py --mode both \
  --out artifacts/local/my-extended-profile-check
```

The output directory must be new. The driver explicitly selects reference and
actual GPU executors, records backend/adapter information, and compares complete
stage mesh records and GLB bytes exactly. It separately checks oriented quad
incidence, connectedness, Euler characteristic, the retained border island,
authored junction/station depth witnesses, the true boundary mouth and closed-shell
signed volume. Exact executor agreement alone is not an independent geometry proof.
Private preview/discard, request replay, parameter regeneration, rejection atomicity,
undo/redo and native checkpoint continuation are exercised on the junction prefix and
930-face authoring cage. Pole-only and combined depth/pole changes must alter
ID-independent position multisets; the junction prefix also checks the regenerated
physical depth. Rejection compares the complete native payload before and after,
excluding only the allocator watermark intentionally allowed to advance. GPU initialization or execution failure fails the run.

Persist the native authoring cage together with the complete recipe JSONL. The
recorded high-detail program checkpoint, including history and receipts, exceeded
the existing **64 MiB native-file bound**; that rejection is retained as a negative
case. The cage checkpoint preserves the editable profile construction and saved
parameters. After reopening either the baseline or changed cage, the driver copies
its saved parameter map into the full recipe and uses `replace_program` to derive
the closed shell and subdivided finish. It compares the derived baseline with the
recorded finished geometry and export, and checks the changed result on both
executors. Persistence therefore uses the authoring cage plus recipe; the
high-detail mesh and GLB are derived assets. The native size bound is unchanged.

The composed example keeps the complete detailed sheet within the directional
shell operation's independent 1,024-face source budget. Shell thickness is paired
separation along the authored direction. It is not local
normal thickness on the sloping profile walls. Subdivision evaluates a finite cage
and can independently reject a cage that passed a preceding operation. Sampled
sections, collar controls and finite endpoint templates do not establish analytic
tangent continuity, general retopology, or a performance advantage.

The [Blender composition comparison](blender-comparison.md#composed-modeling-workflow)
uses a separate folded-strip fixture. It now measures complete supported bevel
endpoints before its shared-interior construction check: topology counts and
bidirectional finite samples to represented triangle surfaces. Distinct endpoint
constructions are reported quantitatively; trimming their ends does not establish
full-endpoint parity. This comparison does not treat Blender bevel as an equivalent
implementation of the custom oblique profile network or closed-border generator.

The recorded baseline and cage-continuation audits passed on the CPU reference
and Apple M5 Pro Metal executors: 14 complete mesh pairs and 10 GLB pairs matched
exactly. Reopening both native cage variants reproduced their saved parameters;
the derived baseline also matched the original finished geometry and GLB bytes.
The six fresh continuation exports passed Khronos validation with no errors or
warnings. The rejected high-detail checkpoint remains separately recorded.

See the recorded verification (`artifacts/extended-profiles/verification.md`, archived) for
executor evidence, independent geometry checks, finite quality tradeoffs and the
complete Blender endpoint comparison.
