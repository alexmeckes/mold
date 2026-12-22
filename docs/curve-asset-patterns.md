# Curve and sampled-path asset patterns

[Local asset patterns](asset-patterns.md) support rigid instances distributed along
a named open curve or path in an ordinary part program. The resource part and the
instanced part are explicit and may differ. Changing a resource parameter and the
pattern controls in one `asset_apply` batch regenerates the source and placements
atomically. Source meshes remain independent and repeated members share one part.
Optimization remains paused.

Use the separate [closed-loop pattern contract](closed-asset-patterns.md) for
closed cubic resources, cyclic spacing and explicit frame-seam policies.

Discover `asset_apply`, `asset_preview` and `asset_inspect_path_pattern` through
`describe_command`; use `schema` for the complete typed request bundle. These are
ordinary local-asset commands, separate from precise documents and feature stacks.

## Definition and resource scope

`set_patterns` replaces the complete retained pattern list. A path pattern uses
the common `name`, instanced `part`, immutable `base_frame` and explicit
`tolerance`, with this `pattern` variant:

| Field | Contract |
| --- | --- |
| `kind` | `"path"` |
| `resource` | `{part, name, kind, frame}`; `kind` is `"curve"` or `"path"` |
| `distribution` | `{kind:"count", count:Expression}` or `{kind:"spacing", spacing:Expression}` |
| `start_margin`, `end_margin` | Nonnegative physical sampled-distance expressions |
| `anchor` | Finite f64 point in the source alignment coordinates |
| `source_forward`, `source_up` | Finite source directions defining the alignment basis |
| `target_up` | Finite direction in assembly coordinates, projected to seed or define up |
| `orientation` | `"fixed_up"` or `"transported"` |
| `roll` | Finite expression in radians |

Expressions use the existing asset `literal`, `reference`, `add`, `subtract`,
`multiply`, `divide` and `negate` forms. They share the existing 4,096-node and
depth-32 budgets with other asset expressions. Generated member names are
`NAME[0]`, `NAME[1]`, and so on; membership is also exposed structurally through
`pattern_membership`. Stable indices identify surviving names when counts change.
Direct parameter bindings to generated instance names reject.

`resource.part` must retain an active ordinary program containing the named
resource in its top-level scope. The resource may be a defined or derived curve
or path, including a path sampled from a curve. Nested resource names do not
capture an outer scope. A missing part, missing name, wrong resource kind or baked
program rejects the entire candidate.

`resource.frame` is an ordinary rigid frame mapping resource-local samples into
assembly coordinates; it defaults to identity. Author it explicitly when the
resource has a particular placement. It is independent of every assembly
instance: moving or snapping an instance of the resource part does not move the
pattern. There is no instance dependency or implicit placement lookup.

Sources must be open and contain **2..257 sampled points** after resolution.
Closed curves and repeated endpoints reject. Existing sampled-path validation
also rejects nonfinite coordinates, collapsed chords, self-contact and
nonadjacent segment intersections or double-backs. The generic path resource
budget can be larger; this consumer never silently downsamples to fit its own
bound. Resource resolution occurs after all candidate part edits, so same-batch
definitions and parameter edits supply the final source.

## Distances and station counts

Distances use the f64 polyline chords between resolved samples after
`resource.frame`. For a cubic resource, its authored sampling intervals determine
those chords. Distances and tangents are sampled-polyline quantities, not analytic
cubic arclength or derivatives.

Let `L` be sampled length, `a = start_margin` and `b = L - end_margin`.
Both margins must be finite and nonnegative, with `a <= b`. The available
interval is `[a,b]`; margins do not extend, trim or rewrite the source resource.

| Distribution | Station distances |
| --- | --- |
| Count `0` | No members; source, controls and frame guards still validate |
| Count `1` | One member at `a` |
| Count `N >= 2` | `a + (b-a)*i/(N-1)` for index `i`; the last station is exactly `b` |
| Spacing `s > 0` | `a + i*s`, with `floor((b-a)/s)+1` members |

Count expressions must evaluate to exact finite integers in `0..1024`; no
rounding occurs. Spacing must be finite and positive. Spacing does not fit an
endpoint or alter the requested distance; the final member may precede `b`.
Stations outside the bounded interval reject instead of being clamped. When
`a == b`, count distributions may produce coincident members and spacing produces
one member. Intentional instance overlap remains allowed.

At most 128 patterns and 1,024 authored plus generated instances are accepted.
The generated count for a spacing distribution must fit that same bound.
Names retain existing bounds and cannot collide with authored or generated names.

## Orientation and source adjustment

`source_forward` is normalized; `source_up` is projected perpendicular to it and
normalized. Collapsed or parallel directions reject. The target forward is the
unit chord tangent. A station exactly on an interior knot uses the incoming
segment; the start uses the first chord and the endpoint uses the last chord.
These are the same incoming-tangent semantics as sampled-path inspection, distinct
from averaged sweep frames and outgoing deformation frames.

`fixed_up` projects `target_up` perpendicular to each segment's tangent and
normalizes it. A segment parallel to the up direction rejects, including a
segment with no generated station. `transported` seeds up by projection on the
first chord, then applies the minimal rotation between consecutive tangents
through every segment, including segments with no member. It rejects nearly
reversing consecutive tangents when their dot product is at most `-1 + 1e-10`.
All direction and projected-up lengths must exceed the existing `1e-12` guard.

Roll is applied once to each resulting frame. For forward `f` and unrolled up
`u`, positive roll `r` gives `u' = cos(r)*u + sin(r)*cross(u,f)`. This sign agrees
with `curve_repeat`: for forward `+X` and up `+Z`, positive quarter-turn roll
points up toward `+Y`. Roll does not accumulate from member to member.

The alignment maps the source forward/up basis to the target basis and maps
`anchor` to the station position. The common `base_frame` is a source-local
adjustment composed after that alignment: for alignment `(t,R)` and adjusted
base `(tb,Rb)`, the published components derive from `(t + R*tb, R*Rb)`.
Optional common `rotation` applies its absolute pivoted rotation to the retained
base first; optional common `translation` then replaces its translation before
composition. An adjusted base can therefore move the final source anchor away
from the station; the station position itself remains the sampled resource point.

Resource samples, expressions, distances, alignment, roll and composition use
authored f64 arithmetic. The final frame undergoes one checked conversion to an
ordinary f32 rigid frame under the explicit finite nonnegative `tolerance`.
The resource and base frames are already ordinary represented frames; later f64
calculation cannot restore precision lost when authoring those frames. Existing
range, nonzero-underflow, proper-rotation and placed-geometry checks remain in
force. Neither a conversion tolerance nor a valid pattern certifies analytic
surface fidelity or game-engine arithmetic.

## JSONL example

This complete fresh CPU-reference session defines a path resource and one box
source, then places three copies at distances `1`, `5` and `9` along a length-10
path. The resource frame is explicit. `set_patterns` and both source definitions
belong to the same atomic batch.

```jsonl
{"command":"asset_begin","expected_revision":0}
{"command":"asset_apply","expected_revision":0,"request_id":"path-pattern","commands":[{"command":"define_part","name":"rail","program":{"version":1,"parameters":{},"steps":[{"name":"route","action":{"kind":"define_path","points":[[0,0,0],[10,0,0]]}},{"name":"body","action":{"kind":"box","size":[0.1,0.1,0.1]}}]}},{"command":"define_part","name":"post","program":{"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[0.1,0.1,1]}}]}},{"command":"set_patterns","patterns":[{"name":"posts","part":"post","base_frame":{"translation":[0,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]},"tolerance":0.00001,"pattern":{"kind":"path","resource":{"part":"rail","name":"route","kind":"path","frame":{"translation":[0,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]}},"distribution":{"kind":"count","count":{"kind":"literal","value":3}},"start_margin":{"kind":"literal","value":1},"end_margin":{"kind":"literal","value":1},"anchor":[0,0,0],"source_forward":[1,0,0],"source_up":[0,0,1],"target_up":[0,0,1],"orientation":"fixed_up","roll":{"kind":"literal","value":0}}}]}]}
{"command":"asset_inspect_path_pattern","expected_revision":1,"pattern":"posts"}
```

For spacing, replace `distribution` with
`{"kind":"spacing","spacing":{"kind":"literal","value":2}}`.
For a cubic definition, use its step name and `resource.kind: "curve"`; the same
pattern distance rules apply to its sampled points.

## Inspection, preview and recovery

`asset_inspect_path_pattern` requires the current `expected_revision` and retained
pattern name. It returns the complete report directly inside JSONL `result`:

- `entity_scope: "published_asset"`, `asset_id`, `revision`, and `pattern`;
- `resource`, `source_document_id` and `source_revision` for the resource part;
- `instance_part`, `instance_document_id` and `instance_revision` for the reused
  geometry part;
- sampled `length` and `stations`, each containing `index`, `instance`, f64
  `distance`, `position`, `tangent`, and the final ordinary `frame`.

`asset_inspect.path_patterns` contains the same reports keyed by pattern name.
Inspection is read-only CPU diagnostic work, including in GPU construction
sessions. Stale inspector requests return no station report. Station indices
address the recipe; they are not generated mesh IDs. Any mesh references require
asset identity/revision and the relevant part document identity/revision, with
lossless u64 handling.

`asset_preview` privately executes the full candidate through the configured
ordinary executor. In addition to affected parts, moved members and membership
additions/removals, `changes.path_patterns` exposes candidate station reports.
These reports carry `entity_scope: "unpublished_asset_candidate"` and the
candidate asset revision, with candidate source identities/revisions. They are
diagnostics for discarded private state and must not be presented as current
published references. Invalid or stale previews return `valid:false`, no changes
and a diagnostic. Preview leaves published sources, placements, history and the
request ledger unchanged and supplies no commit token. Apply the same commands
with the current revision and a request ID to publish atomically.

Native assets retain patterns, resources, controls, expanded placements and
history. `curve_asset_patterns_v1` is required in addition to the existing asset
capabilities whenever path patterns occur in current or retained state/commands,
including undone history. Recovery re-evaluates resource-dependent placements
against retained snapshots and validates transaction recipes. Earlier local-part,
parametric and linear/grid/radial pattern checkpoints retain their existing
capability requirements.

## Workflow

The [editable curved handrail fixture](examples/curve-asset-patterns/railing.json)
shares one rail program path between a sweep and repeated independent posts.
Its [workflow guide](examples/curve-asset-patterns/README.md) describes the driver,
independent arithmetic, unchanged acceptance gates, selected clearance pairs,
native recovery and output artifacts. Run it with a separately built current CLI
and a fresh output directory:

```sh
python3 scripts/verify_curve_asset_patterns.py --out artifacts/local/my-curve-asset-patterns
```

The retained railing report and gallery (`artifacts/curve-asset-patterns/README.md`, archived)
record the CPU reference result, independent geometry checks, source reuse,
selected clearances and native recovery. The initial driver failure and its
correction are retained with unchanged authored inputs and numeric gates.
Sampled path placement does not weld parts or certify continuous, all-pairs or
moving clearance. Selected static checks remain available through
`asset_inspect_clearance` under its [existing contract](assembly-clearance.md).
No actual GPU or performance improvement is implied. Exported geometry was
visually reviewed; material and UV appearance were not evaluated.

## Opt in to ideal clothoid placement

For an open path pattern only, `resource.kind: "clothoid"` explicitly references a
direct top-level `define_clothoid` in the named ordinary part program. Count,
spacing and nonnegative margins then use the authored ideal length; requested
physical arclength positions and forward directions are evaluated analytically.
Existing `path` and `curve` resources retain sampled chord distances and tangents.
Derived, sampled, closed and wrong-kind resources reject, including count zero.

This initial scope requires `orientation: "fixed_up"`. The normalized target-up
and transformed source-plane normal must be parallel or antiparallel: their cross
magnitude is at most `1e-6`. Transported orientation rejects. Original resource
frame, source anchor/forward/up, roll and post-alignment base adjustment still
apply, with the same final checked f32 conversion and placed-geometry validation.
All expression, count, instance and source ordinary precision limits remain.

`asset_inspect_path_pattern` reports `parameterization:
"ideal_clothoid_arclength"` for the opt-in and ideal `length`/station `distance`.
Legacy reports omit that optional marker. Native asset envelopes require
`analytic_clothoid_asset_patterns_v1` whenever any retained snapshot or request
uses the resource, including undone and abandoned `set_patterns` commands.

The following fresh ordinary asset session uses a reusable guide and tie part,
with nine ideal-arclength placements, explicit resource rotation/translation,
source anchor, roll and base offset. The source body is independent mesh geometry;
no swept cap normal is used to establish the placement heading.

```jsonl
{"command":"asset_begin","expected_revision":0}
{"command":"asset_apply","expected_revision":0,"request_id":"analytic-easement-ties","commands":[{"command":"define_part","name":"guide","program":{"version":1,"parameters":{"length":{"value":2,"min":1,"max":3}},"steps":[{"name":"source","action":{"kind":"define_clothoid","start":[0,0,0],"start_direction":[1,0,0],"normal":[0,0,1],"length":{"parameter":"length"},"start_curvature":0.125,"end_curvature":0.125,"segments":8}},{"name":"body","action":{"kind":"box","size":[0.1,0.1,0.1]}}]}},{"command":"define_part","name":"tie","program":{"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[0.1,0.2,0.1]}}]}},{"command":"set_patterns","patterns":[{"name":"ties","part":"tie","base_frame":{"translation":[0.1,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]},"tolerance":1e-05,"pattern":{"kind":"path","resource":{"part":"guide","name":"source","kind":"clothoid","frame":{"translation":[3,4,1],"rotation":[[0,-1,0],[1,0,0],[0,0,1]]}},"distribution":{"kind":"count","count":{"kind":"literal","value":9}},"start_margin":{"kind":"literal","value":0},"end_margin":{"kind":"literal","value":0},"anchor":[0.02,0,0],"source_forward":[1,0,0],"source_up":[0,0,1],"target_up":[0,0,1],"orientation":"fixed_up","roll":{"kind":"literal","value":0.2}}}]}]}
{"command":"asset_inspect_path_pattern","expected_revision":1,"pattern":"ties"}
```

An `edit_part` containing ordinary `set_parameters` for `length` regenerates the
dependent pattern atomically. Inspect the new revision; neither a stale source
revision nor the earlier station distances are current references after an edit.

### Inspect a published part path

Use `asset_inspect_part_program` to read the actual published part's ordered
resource names, then `asset_inspect_part_path` with `expected_asset_id`,
`expected_revision`, `part`, `name` and optional `distances` (default `[]`).
The result carries the asset and part-document identities/revisions and the
unchanged ordinary `PathReport` under `report`. Positions and tangents are
**part-local**, authored f64 data: no resource frame, instance placement or
prospective overlay is applied. The default measures sampled chord distance;
`parameterization:"ideal_clothoid_arclength"` retains the ordinary direct-source
clothoid domain and distance checks. Caller order and duplicates follow ordinary
inspection semantics; the same 513-distance bound applies. Reads inspect published
state even while an asset candidate is pending and leave that candidate intact.
Discover the exact typed envelopes and mutual follow-up links with
`describe_command` for either command, with `detail:"compact"` or `"full"`.
