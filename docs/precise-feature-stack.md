# Editable precise feature stacks

Optimization is paused. This bounded document feature keeps precise profile solids,
revolutions, sweeps, matched lofts, planar/rounded solid details, rim chamfers/fillets,
shelling, rigid placement, [boundary connections](precise-connections.md) and
[precise cutting](precise-cutting.md) and [convex solid unions](precise-solid-union.md) editable.
It captures an immutable precise source and regenerates an ordered feature sequence whenever parameters change.
It does not convert ordinary Scalar programs into precise programs.

Run the [plane-to-shell example](examples/precise-feature-stack.jsonl) in a fresh
session:

```sh
target/release/mesh-cli run --reference < docs/examples/precise-feature-stack.jsonl
```

## Source and dependencies

For existing mesh sources, build and bake an ordinary program, then enter
`precise_begin`, as described in [precise surface solids](precise-surface-solids.md).
For [authored f64 profile solids](precise-profile-solids.md) or
[revolutions, sweeps and matched lofts](precise-constructors.md), enter an empty precise
document and define a constructor feature directly; no ordinary profile conversion
is needed. Defining a stack captures the
current precise positions, topology, attributes, selections and outputs. Import
still widens stored f32 positions exactly; it does not recover precision lost
before entry. No parameter edit replaces or rounds that captured source.

A stack has 1–32 features. Transactions allow at most 256 expanded operations,
counting every stage of each regeneration. Features have unique names. Cutting,
detail, rim, shell and placement features require count-checked face targets; profile-solid,
revolve, profile-sweep, loft and open-sweep constructors omit the target. A target can refer to source selections or outputs,
or outputs from an earlier feature, combined through
bounded set operations. Spatial face queries are not live feature targets; name
the source region before defining the stack. Each feature publishes roles under
its name. A shell named `roof` can therefore feed a later
placement through `roof.faces`. Names, targets, ordering and weight domains are
fixed at definition; parameter edits change values within that definition.

Regeneration starts from the captured source and executes the whole sequence
through the configured executor, validating each actual result before proceeding.
The sequence publishes atomically. Any failing feature leaves
the current mesh, feature parameters, outputs and document revision unchanged.
Each action regenerates and validates the full stack. A transaction containing
several actions is atomic, but each intermediate regenerated stack must be valid.
For coupled controls, `edit_batch` accepts 1–32 nonrecursive parameter-edit objects
with distinct feature names. Its `edits` array contains the existing individual
action objects, including their `action` tags. It checks every update on a private
definition, then regenerates the full stack once. Wrong kinds, invalid parameters,
duplicate names, nested batches and definitions reject; geometry still passes the
same validation and resource guards. Existing individual actions keep their
per-action regeneration behavior.
Preparation can reserve IDs even if its preview is discarded or later fails.
Generated IDs are revision-scoped and need not match an earlier regeneration;
use named outputs and resolve targets again after an edit. Receipts start with
a `$base` reset entry that retires previous generated entities and restores source
identities, followed by one provenance entry per named feature. The reset is
document bookkeeping; it does not claim a GPU geometry dispatch.

A live stack owns its document mutations. Direct geometry and selection edits
reject while it is active, so they cannot silently disappear on regeneration.
Read-only inspection, target resolution, export and transactional recovery remain
available. Changing the source, inserting/removing features, general expression
parameters and conversion back to ordinary programs are outside this version.

## Parameters and recovery

Feature types include authored profile solids, planar/rounded solid details, physical rim
chamfers/fillets, area-normal quad shelling and proper rigid placement. Profile constructors retain immutable authored f64 boundaries and
fields; `edit_profile_solid` replaces the complete parameters of the same construction
kind (draft, stepped or hollow). See [profile-solid contracts](precise-profile-solids.md)
for station, cavity, field and precision bounds. Shell thickness and optional per-vertex thickness values use f64.
A weighted shell resolves a count-checked vertex target against the immutable
source, freezes that domain in ascending source vertex ID order, and associates
its values with that order. Later value edits preserve that domain. Placement
accepts a proper orthonormal rotation and translation; it does not enable scaling
or reflection. Existing geometry, precision, contact and resource guards apply.

[Precise constructors](precise-constructors.md) add `revolve`, `profile_sweep`,
`loft` and `open_sweep` features with immutable authored `source` and complete
`params`. Their actions are `edit_revolve`, `edit_profile_sweep`, `edit_loft` and
`edit_open_sweep`, each with `name` and complete `params`. Sweep path station
counts and loft section/height counts remain fixed; editable values include path
coordinates and up, heights, cap mode, revolution extent and angular sample count.
These actions are also accepted inside `edit_batch`. Each constructor validates
its append before a dependent shell or placement feature runs; stage separate
parts away from existing geometry before rigid placement. Retained constructors
require native capability `precise_constructors_v1`, including history and replay
branches. The existing transaction, checkpoint, contact and precision guards apply.

[Boundary connections](precise-connections.md) add `open_boundary`, `cap_boundary`,
`resample_boundary`, `bridge_loops` and `stitch_loops`, with corresponding complete
`edit_*` parameter actions and batch support. Their source face/edge targets and
bridge/stitch `second` targets remain fixed; exact coordinate anchors declare loop
order and pairing. Anchor-array cardinality and stitch placement policy are
immutable. Source coordinates and controls can change only through their existing
typed upstream parameter edits; couple a moving source endpoint and its exact
anchor update in one batch. Retained connection history requires
`precise_connections_v1`. The 64 MiB native limit is unchanged: connection-capability
documents use the existing pretty encoding first, then compact JSON only if the
pretty form exceeds the limit. Both retain identical schema, canonical checksum,
complete history, requests and branches; earlier capability documents keep their
pretty byte-exact behavior.

[Precise cutting](precise-cutting.md) adds `plane_trim`, `plane_bisect` and
`profile_cut`, with complete `edit_plane_trim`, `edit_plane_bisect` and
`edit_profile_cut` parameter actions, including `edit_batch`. Primary targets
remain immutable count-checked complete closed oriented components, at most 2,048
faces and 2,048 represented physical triangles. Plane coordinates and normals,
bisect separation, same-corner cutter coordinates, direction and depth can change.
Trim keep side, cap policy, material, cutter corner count, feature kind and target
stay fixed. Profile cutters are strictly convex planar 3–32-corner loops without
holes; final source-facet intersection is required, so interior-only cavities reject.
Every edit regenerates from the immutable stack source and publishes atomically.

The separate read-only `precise_inspect_section` command returns source revision,
ordered world-space outer/hole loops, their frame, face ancestry and reusable local
f64 profiles. Exact-collinear construction stations are removed; every reusable
profile is bounded to 64 total outer/hole physical corners. Reuse passes that
profile explicitly to a precise constructor, then places it with its reported
frame when world-space placement is wanted. Inspection neither mutates the stack
nor defines an ordinary Scalar program action. Topology and exact intersections
are CPU work; configured GPU recipes transport anchored targets and decoded
publication must match the source-bound construction.

[Convex solid union](precise-solid-union.md) uses `solid_union` with a primary
face `target`, a separate immutable count-checked `tool` face target, and required
rigid `tool_placement`. Placement happens privately inside union construction,
so the stack never publishes overlapping components. Each operand is one closed
outward convex solid, at most 256 faces and 512 represented triangles. The
`edit_solid_union` action replaces complete `tool_placement` and composes in
`edit_batch`; upstream edits also regenerate the union. Coplanar, contact-only,
containment and concave cases reject. Retained usage requires
`precise_solid_union_v1`.

Native recovery derives `precise_cutting_v1` from live and retained stack/command/
certificate usage, including undo and abandoned replay branches. Cutting-capability
documents share the bounded pretty-then-compact encoding used by connections:
all state, history and requests stay intact under the unchanged 64 MiB limit;
earlier precise checkpoint encodings keep their established behavior.

[Solid details](precise-solid-detailing.md) retain a planar `profile.points` footprint,
complete pocket/through/pad parameters and fixed count-checked entry/exit targets.
`edit_solid_detail` replaces complete same-kind parameters and may replace the
footprint while keeping its corner count. This edits the detail footprint; the
captured mesh and upstream profile-solid boundaries stay immutable.
`edit_rim_chamfer` replaces complete width/boundary parameters and retains the
boundary mode. Apply rim chamfers before details that remesh their adjacent side
quads. Constructor `profile.detail_roles: true` exposes additional named wall,
cap-triangle and rim targets; omit it to retain the historical role contract.
Details, rims and these opt-in roles require native capability
`precise_solid_detailing_v1`, including when retained only in history.

[Rounded details and rims](precise-rounded-detailing.md) use the separate
`rounded_solid_detail`/`rim_fillet` feature types and
`edit_rounded_solid_detail`/`edit_rim_fillet` actions. Rounded details retain the
four-corner count, operation kind and entry/exit domains; their corner positions
can change. Rims retain their source target and boundary mode, including supported
polygon boundaries such as the six-corner original enclosure. Both permit radius
and sample-count changes within their geometry contracts. Retained content
requires `precise_rounded_solid_detailing_v1`.

Use `describe_command` with `command_name: "precise_apply"` or
`"precise_prepare"` for the complete request envelope and nested stack actions;
use `"precise_inspect_features"` for the read-only report. `schema` provides the
full typed bundle. `precise_feature_stack` is a document command inside an apply
or prepare command list, not a top-level JSONL request or geometry operation.
For example, a shell named `roof` is edited with this document command:

```json
{"command":"precise_feature_stack","action":{"action":"edit_shell","name":"roof","thickness":0.12}}
```

Use `edit_place` with `name` and complete `params` (`matrix`, `offset`) for rigid
placement. An `edit_shell` can also replace the complete `weights` value array
for its previously defined domain. Empty edits and wrong feature types reject.

A batch wraps the same parameter action values. For example:

```json
{"command":"precise_feature_stack","action":{"action":"edit_batch","edits":[{"action":"edit_shell","name":"roof","thickness":0.12}]}}
```

Use a batch to change dependent source/detail/rim controls together while retaining
all authored values and frozen targets. Receipts contain one complete provenance
chain for that batch command. Retained batch commands require native capability
`precise_feature_batch_edits_v1`, including after undo or branch changes. The
64 MiB native checkpoint bound and complete history validation remain unchanged.

`precise_inspect_features` (with `expected_revision`) exposes the active feature
definition and parameters without returning another complete source mesh.
Preview/discard/commit, request replay,
undo/redo and native save/load include the stack and immutable source. Native
recovery checks the retained commands and regenerated plans, not just a checksum.
Source snapshots and retained history count toward the existing 64 MiB checkpoint
limit; the 4,096-retained-transaction limit is unchanged.

## Verification scope

The solid detailing workflow (`artifacts/precise-solid-detailing/README.md`, archived)
passes the original enclosure's combined source/detail/rim batch cycle on CPU
reference and Metal. All authored controls and source triangle domains remain
fixed across baseline, changed and returned states; the largest checkpoint is
25,092,680 bytes under the unchanged 64 MiB limit. Returned files reopen byte-exactly.
This bounded planar workflow has 56 focused Rust tests and 363 Python tests;
its full workspace runtime suite was not rerun. Earlier standalone canopy evidence
below retains its own source, test counts and scope.

The acceptance workflow edits the original baseline canopy thickness
`0.1 → 0.12 → 0.1` in one precise document, saving and reopening at the changed
state. The source shape and unrelated components stay fixed throughout. This
thickness-only edit is distinct from the older changed-canopy recipe, which also
changes width, curvature, fascia, lip and gutter controls.

The workflow reuses the original independent geometry and exported-thickness
checks and tolerances. CPU/Metal agreement is checked separately from those
geometric expectations. Export precision retains the mathematical f64 node
evaluation contract and separate f32-consumer diagnostic described in
[precise surface solids](precise-surface-solids.md#explicit-game-export).
Earlier panel/Y surface-quality limitations remain open.

The retained workflow (`artifacts/precise-feature-stack/README.md`, archived) passes on CPU
reference and Apple M5 Pro / Metal. Both executors agree exactly on all three
meshes, named outputs, immutable source snapshots and GLBs for the same normalized
requests. The final baseline matches its original geometry, attributes and output
membership exactly despite new generated IDs. Independent exported thickness
error peaks at 1.4218709798452522e-7, below the original 8e-7 gate. The retained
metadata verifies 979 source hashes and the executable hash. Earlier original
precise and shell/place checkpoints also reopen with unchanged native bytes.

The complete verification (`artifacts/precise-feature-stack/checks/coverage-summary.json`, archived)
passes 2,284 Rust tests in one workspace invocation (six existing manual diagnostics
ignored), doc tests, 344 Python tests, strict Clippy and CPU/actual-Metal integration
smoke. The [eight-request example](examples/precise-feature-stack.jsonl) also passes
on explicit reference execution.
