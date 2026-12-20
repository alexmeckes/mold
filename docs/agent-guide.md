# Agent and client guide

Use this guide to choose an interface, make a bounded edit and recover safely.
Performance changes require explicit task authorization and unchanged quality policies.
First [choose an interface](#choose-an-interface), then
[discover an operation](#discover-before-constructing-requests),
[run the reference example](#run-a-small-reference-session) and use
[count-checked semantic selections](#select-semantically-and-check-cardinality).
Keep [recovery](#revisions-previews-and-recovery) available while building a client.
The [Python client workflow](agent-workflow.md) provides guarded ordinary-session
examples without third-party packages. Its convenience methods do not route precise
sessions; precise clients must use the explicit protocol and manage its revisions
and preview tokens.

For implementation, use the [layer map](#choose-the-layer),
[extension checklist](#extend-an-operation-across-layers) and
[focused verification](#verify-and-leave-reproducible-outputs).
The long [task notes](#modeling-task-notes) are a reference: find the relevant
feature in the [documentation index](README.md), rather than reading every note.

## Choose a modeling shortcut

| Task | Entry point |
| --- | --- |
| Build and resize a rounded housing with a grid of bores | [`mesh.model.box`](../sdk/python/intent.md) |
| Start with width, height, footprint or ring controls | [`editable_box`, `editable_prism` and `editable_loft`](../sdk/python/editable.md) |
| Discover controls and apply checked changes to saved indexed parts | [`mesh.describe_edits` and `mesh.edit_files`](../sdk/python/edit-files.md) |
| Look up common indexed edits offline | [`mesh.help_surface()` or `python3 -m mesh help-surface`](../sdk/python/surface-edit.md#shortcuts-for-repeated-edits) |
| Find, name or move vertices in an indexed program and retain the selection | [`doc.surface()` and `mesh.revise_surface`](../sdk/python/surface-edit.md) |
| Keep a lid flush or center an attachment | [`Layout.flush_box` and `centered_span`](../sdk/python/layouts.md#center-and-attach-parts) |
| Share an editable center across profiles | [`Circle.concentric`](../sdk/python/profiles.md) |
| Try an inset on several surfaces or find the largest accepted width in a supplied set | [`assess_surfaces` and `probe_bevel`](../sdk/python/advice.md) |
| Test multiple changes on a live program | [`probe_parameters`](../sdk/python/advice.md#test-alternative-dimensions-on-a-live-program) |
| Review a candidate's silhouette, topology and materials | [`review_preview`](../sdk/python/visual-review.md) |
| Diagnose a rejection or flag unexpected changes between native files | [`explain_failure` and `review_changes`](../sdk/python/advice.md) |

The Python helpers send ordinary or assembly requests to the same Rust engine.
Use direct target trials on ordinary geometry and parameter trials on an active program.

## Find a canonical modeling operation

Use `{"command":"search_operations","query":"circle"}` when the exact operation
name or nesting is unclear. The read-only ordinary catalog searches actual direct
and documented program forms plus typed profile-shape alternatives. A circle
result identifies `define_profile` with `matched_field: "outer.kind"`; it does not
invent a global `circle` operation. Nested hits include schema-derived
`variant_required_fields`: a circle requires `center`, `radius`, `segments`, while
a rectangle requires `center`, `size` (the `kind` discriminator is separate).
Follow the returned compact `describe_operation` request for the enclosing form,
then author the complete typed envelope.
Some operations also advertise domain terms. Searching for `rail easement`
or `signed curvature` returns the canonical `define_clothoid` program action with
`match_kind: "domain_phrase"`. Follow its `next_request` to get the typed
fields for start direction, plane, length and signed curvature. Use
`define_clothoid` as the action tag when constructing the program. A search for
`mesh` leads to `indexed_surface` for constructing a mesh from vertices and faces.

Queries accept 1–64 ASCII bytes of words, digits, spaces, underscores and hyphens;
`limit` defaults to 6 and must be 1–8. Responses are bounded to 8 KiB, report
truncation, and never rewrite or execute a request. Exact unknown-name lookups
still reject with `unknown_operation`, preserving task guidance while adding
bounded `suggestions` and a `search_request`. `capabilities.operations` remains
the direct-operation list, rather than a list of every program or nested form.

## Read ordinary status without geometry

`{"command":"inspect","detail":"compact"}` returns the same stored status as
compact load: `document_id`, `revision`, mesh counts, program controls and
`step_count`, history flags and named-object counts. It reads no checkpoint,
triangulates no mesh and omits action payloads and entity arrays. Omitted or
`"full"` detail retains the complete existing inspection. It is an ordinary
session read; precise and asset sessions keep their explicit inspection commands.
Use the returned identity and revision explicitly for `inspect_program`,
`inspect_document_path` or `inspect_face`. Compact load already supplies both;
retain them instead of downloading geometry to discover identity. Python
`client.identity()` reuses observed ordinary identity or obtains compact status,
and `identity(refresh=True)` requests a fresh read. Cached information does not
replace the kernel's identity/revision guards.

## Inspect an ordinary cross-section

Use `describe_command` for `inspect_section`, then pass a count-checked complete
closed face target, authored f64 plane and expected revision. An optional live
preview token reads that candidate without publishing or consuming it. The
[section guide](inspect-section.md) shows a live editable through-port housing,
scoped source ancestry and a separate reusable gasket; no program bake is needed.
Use [extrude_section](extrude-section.md) when a detached mating plate should
recompute from its source and plane inside the same ordinary editable program.

## Inspect a rendered material

The ordinary `view` and `view_preview` commands accept optional display materials.
Keys are material indices written as unsigned decimal strings. Supply linear RGB
(or RGBA with alpha 1), metallic and roughness in the range 0 to 1. Each factor
is optional. The viewer uses a palette for faces without a supplied base color.
These settings belong to the exported HTML snapshot. Model edits and GLB exports
use their own material settings.

```json
{"command":"view","path":"artifacts/local/my-demo/finish.html","materials":{"0":{"base_color":[0.44,0.49,0.55],"metallic":0.88,"roughness":0.32}}}
```

Create the output directory first. For a prepared ordinary edit, use
`view_preview` with its token and the same `materials` object. Select **Normals**
to inspect the unlit shading normals or **Frame selection** to orbit a picked face.

To inspect an opaque textured surface, add `base_color_texture` to its material.
Its `path` names a local static PNG, resolved relative to the mesh-cli working
directory (or supply an absolute path). This example uses the retained doorway
texture. Create `artifacts/local/my-demo/` before running it.

```json
{"command":"view","path":"artifacts/local/my-demo/textured.html","materials":{"0":{"base_color_texture":{"path":"artifacts/modular-game-assets/verified/panel.png"},"roughness":0.55}}}
```

The HTML embeds the image once even when several materials share it. Material
mode interprets PNG RGB as sRGB, multiplies it by the linear base-color factor
and repeats it on UV channel 0. A texture without an explicit factor uses white.
The surface is opaque. Select **UV checker** for eight checks per UV tile to
inspect scale, stretch and seams. Each triangle uses its authored corner UVs,
so a shared vertex can carry distinct texture coordinates on either side of a
seam. Older snapshots without UVs still support the other surface modes.

For a smaller standalone file, pass `"compact_normals": true` to `view` or
`view_preview`. The exporter compares the sizes of two JSON representations.
When indexing saves space, the embedded `mesh-data.corner_normals` field is an
object with `values` (unique XYZ vectors) and `indices` (three indices per
triangle). Otherwise it is the usual array of three vectors per triangle.
The viewer expands indexed normals into independent corner vectors before
exposing `window.meshViewer.snapshot`. Tools that parse the HTML as plain JSON
can omit the option to always receive nested arrays.

Per snapshot, up to 64 material bindings may reference up to 16 distinct images.
Each PNG is limited to 8 MiB and 4096 pixels per side, with 32 MiB of input
across distinct paths and 32 megapixels (33,554,432 pixels) across unique
images. A rejected image produces an export error before the output is written.

## Choose an interface

For box assemblies with shared dimensions or offsets, start with the
[Python layout builder](../sdk/python/layouts.md). For an ordinary extruded
profile with named openings, see [editable profile solids](../sdk/python/profiles.md).
For a revolved cross-section or matched loft, use [named sketch solids](../sdk/python/solids.md).
For a parameterized surface formula and later dimension changes, use [native field programs](../sdk/python/fields.md).
For a sampled patch or connected profile rows, use [surface constructors](../sdk/python/surfaces.md).
For a coordinate formula on an existing ordinary mesh, `map_vertices` reads a
single revision and submits all changed coordinates together. [Native mesh edits](../sdk/python/polygons.md)

Choose the asset representation before adding parts. A mesh document validates
contacts between all its surfaces: separate parts that intersect without shared
topology reject even when the intended game asset should contain that overlap.
For attached eyes, trim, handles or other deliberately separate pieces, prefer
[local parts](local-parts.md): an `asset_*` session gives each named part an
independent ordinary document, uses instances for placement and saves all source
documents and assembly definitions together. Use `asset_load` or `asset_inspect`
with `"detail":"compact"` for stored part identities, revisions and mesh counts.
Use the returned asset identity and revision with `asset_inspect_part_program`
to read one part's controls and resource names. Pass a path name to
`asset_inspect_part_path` to read positions and tangents in that part's local
coordinates. Full `asset_inspect` includes assembly-wide output roles.
`asset_resolve_target` accepts an explicit part name. Instances
sharing a source part update together; coupled part/placement edits use one atomic
`asset_apply` batch. [Shared asset parameters](parametric-assets.md) retain explicit
bindings to part dimensions, instance translations and sockets. `asset_preview`
validates a private candidate and reports source/placement changes; check `valid`
before applying the same commands with the expected revision. To publish the
exact candidate you inspected, use [`asset_prepare` and `asset_commit`](local-parts.md#prepare-and-commit-an-edit).
[Instance patterns and rotations](asset-patterns.md) retain repeated placements
and index membership. Use `authored_instances` when replacing the authored list;
use pattern controls to edit generated members. `asset_inspect_clearance` checks
explicit pairs at the current revision and includes witness source identities.
[Curve-following patterns](curve-asset-patterns.md) reference named resources in a
part's active program, with an explicit resource-to-asset frame. Use
`asset_inspect_path_pattern` for sampled distances, tangents, frames and both source
document identities. A preview's path reports are unpublished candidate data;
resolve them again after applying. Resources of kind `path` or `curve` use sampled
polyline distances. For an open track with linearly changing curvature, select a
direct `define_clothoid` with `resource.kind:"clothoid"` for ideal arclength and
analytic tangents. Those placements follow the guide when its controls change.
[Closed-loop patterns](closed-asset-patterns.md) use a separate `closed_path` kind
for named closed cubics. Choose cyclic count or spacing with an explicit closing
gap policy, a physical offset and a frame-seam policy. Use
`asset_inspect_closed_path_pattern` for cyclic gaps, canonical station distances,
seam diagnostics and both source identities at the current revision. Preview
reports are unpublished candidate data; closed sampling includes the closing chord
without creating a duplicate endpoint member.
[Surface-driven instances and sockets](surface-asset-attachments.md) resolve
count-checked face targets after part edits. Samples and contacts use target-part
coordinates; an explicit target frame places generated instances in the asset.
Derived sockets remain local to their own part and drive existing snap placements.
Use `asset_inspect_surface_pattern` and `asset_inspect_surface_sockets` for source
identities, contact vertex triples, normals and frames. Triangle indices refer to
the selected target triangulation, not the full part mesh. Re-resolve all witness
references after editing; candidate preview witnesses are unpublished.

[Reusable subassemblies](subassemblies.md) collect instance and pattern prototypes
under an authored origin, then place or pattern the whole group. Consumed
prototypes do not also emit at the root. Use revision-guarded
`asset_inspect_subassemblies` for resolved hierarchy paths, sockets and source
identities; `asset_inspect.instances` remains the prototype list. Preview hierarchy
is unpublished candidate data. Shared source edits update all copies atomically;
GLB retains group nodes; each leaf node maps its structured path to the flat
instance name used for clearance.

[Group-pattern parameter updates](incremental-parameters.md) can also reuse current
preparation when all other consumer values remain bitwise unchanged.
[Instance/socket parameter updates](incremental-bindings.md) reuse immutable sources
for translation, rotation and socket bindings in warm grouped assets, revalidating
placements and rebuilding the full hierarchy. [Prototype-pattern parameter
updates](incremental-patterns.md) also reuse immutable sources for linear, grid,
radial, path, closed-path and surface patterns in warm grouped parameter-only
batches. Only changed patterns regenerate member frames; every count, name and
preflight check remains, and the full hierarchy is recomposed. Changed source or
surface-socket consumers, cold or ungrouped assets and mixed command batches keep
full regeneration. There is no separate fast-mode request; revision and atomicity
contracts are unchanged.

[Native loading retains current grouped preparation](deep-runtime-performance.md)
after full validation and replay, so the first supported group edit after reopening
can reuse it. Undo/redo invalidate preparation; ungrouped assets retain their full
path. The runtime guide also covers indexed hierarchy/preview lookups, moving
normalized JSON values into responses and retaining a fully validated assembly
proof from the same resolution call. These changes preserve complete response,
native, precision and geometry-validation contracts.

The older [named assembly](modular-game-assets.md#named-parts-pivots-and-sockets)
interface still selects disjoint source regions from one ordinary document.
Its `assemble` / `export_assembly_glb` requests take a separate manifest; retain
that manifest beside its native source. This older path still needs source staging
when its component surfaces would otherwise intersect.

For that older path, source staging is independent of final placement. Keep source
parts near the origin where possible: large staging offsets can violate ordinary
f32 precision guards on small features. Set each explicit pivot and instance transform so the
final authored coordinates stay unchanged. Assemblies retain separate meshes and
allow overlap; they do not weld, union or certify clearance. If one connected
surface is required, use supported integrated features, boundary connections or
Booleans and their geometry contracts. Do not shrink authored parts or loosen
guards merely to bypass an intersection rejection.

| Need | Use | Boundary |
| --- | --- | --- |
| Model and persist independent reusable parts | [Local `asset_*` sessions](local-parts.md) | Fresh session; ordinary local part documents with explicit rigid instances. Shared parameter bindings and read-only validated previews; no precise parts or automatic welds. |
| Make ordinary mesh edits | JSONL `apply`/`prepare`, then `commit` or `discard` | A command list contains direct `operation` commands or semantic `apply_to_target` / `apply_to_selection` commands. Discover the matching operation schema. |
| Keep ordinary construction parameterized | [Scalar programs](parameterized-modeling.md) | Programs regenerate from an immutable base with named actions and count-checked dependencies. Use a typed program action/edit from discovery or the full schema; a direct operation alone does not establish program support. |
| Use the bounded f64 modeling path | [Precise documents](precise-modeling.md) | Prepare ordinary source selections and bake any ordinary program before `precise_begin`; use explicit `precise_*` transaction, inspection and recovery commands afterward. Entry widens stored f32 coordinates; it cannot recover earlier precision loss. |
| Retain precise construction, detail, rim, shell, placement or boundary-connection parameters | [Precise feature stacks](precise-feature-stack.md) | Define `precise_feature_stack` inside `precise_apply`/`precise_prepare`. A live stack regenerates from an immutable precise source; modeling commands are limited to its parameter edits. Authored [revolutions, closed/open sweeps and matched lofts](precise-constructors.md) retain immutable constructor sources and typed parameter edits. It is separate from Scalar programs. |

Use named roles or count-checked targets, preserve lossless u64 IDs and authored f64
arithmetic, and resolve references again after every revision change. The same
operation name can have different direct, selection and program envelopes;
copying one envelope into another is not sufficient.

## Sources of truth

| Question | Use |
| --- | --- |
| Which request shape and limits apply? | `describe_operation` for an operation and its supported forms; `describe_command` for a JSONL command envelope; `schema` for the full typed bundle. Read the linked feature guide for geometry semantics and rejection conditions. |
| What is implemented or still blocked? | [Current scope](../README.md#what-works), [acceptance status](current-status.md) and [implementation plan](implementation-plan.md); feature acceptance sections distinguish working controls from incomplete workflows. |
| What was actually verified? | The exact reports linked from [verification history](verification-history.md), including their revision, executor and fixture scope. |

Runtime discovery is generated from typed inputs and contract metadata. An example,
old report or proposed architecture signature is not a replacement for the current
request schema. Schema-valid input still needs to satisfy the geometry contract.
If code, discovery and the guide disagree, record the mismatch and resolve it in
the owning layer; do not weaken a guard or fit a fixture to make an example pass.

## Choose the layer

| Task | Entry point |
| --- | --- |
| Drive a modeling session or inspect/export a document | JSONL `mesh-cli run`; requests in [`mesh-cli/src/protocol.rs`](../crates/mesh-cli/src/protocol.rs) |
| Build an editable parameterized asset | [`Program`, `Action`, `Edit`, `Target`](../crates/mesh-document/src/program.rs), [program guide](parameterized-modeling.md) |
| Change atomicity, named selections, persistence or replay | [`mesh-document/src/lib.rs`](../crates/mesh-document/src/lib.rs), [document overview](../crates/mesh-document/README.md) |
| Add or change live whole-component selections | [`components.rs`](../crates/mesh-document/src/components.rs), [component contracts](live-component-selections.md) |
| Change ordinary checkpoint validation or ordered capability upgrades | [`mesh-document/src/native.rs`](../crates/mesh-document/src/native.rs) and its `native/` modules |
| Change precise transactions, replay or native recovery | [`mesh-document/src/precise.rs`](../crates/mesh-document/src/precise.rs) |
| Change precise feature definitions or regeneration | [`precise_features.rs`](../crates/mesh-document/src/precise_features.rs), [stack contracts](precise-feature-stack.md) |
| Change precise geometry, planning or export | [`mesh-model/src/precise.rs`](../crates/mesh-model/src/precise.rs) and its [`precise/` modules](../crates/mesh-model/src/precise/) |
| Change precise JSONL routing or stack inspection | [`mesh-cli/src/precise_session.rs`](../crates/mesh-cli/src/precise_session.rs), typed requests in [`protocol.rs`](../crates/mesh-cli/src/protocol.rs) |
| Implement geometry or topology and recipe planning | [`Operation`, `plan`, `PolyMesh`](../crates/mesh-model/src/lib.rs), [model overview](../crates/mesh-model/README.md) and operation-specific modules |
| Change configured GPU recipe execution | [`mesh-gpu/src/modeling.rs`](../crates/mesh-gpu/src/modeling.rs), [execution boundary](modeling-foundation.md#execution-and-publication) |
| Work on the historical triangle/candidate experiments | `mesh-core`, `mesh-reference`, `mesh-prototype`; [prototype guide](prototype-usage.md) |

CLI orchestration stays in [`mesh-cli/src/lib.rs`](../crates/mesh-cli/src/lib.rs) (with thin binary entry points [`bin/mold.rs`](../crates/mesh-cli/src/bin/mold.rs) and [`bin/mesh-cli.rs`](../crates/mesh-cli/src/bin/mesh-cli.rs)); runtime
capability assembly lives in [`capabilities.rs`](../crates/mesh-cli/src/capabilities.rs).

The direct model operation, document selection operation and program edit are
separate types. An operation supported by one layer need not have a wrapper in the
others. A direct `Operation` accepts typed entity IDs; `apply_to_selection` resolves
named document selections; program edits resolve named outputs, semantic queries or
live components again on each regeneration. Do not transplant an example between these shapes.

## Discover before constructing requests

For a compact ordinary-modeling starting point, send
`{"command":"describe_task","task":"box"}`. The six tasks listed in
`capabilities.task_discovery.tasks` cover `box`, `shell_cavity`,
`profile_with_holes`, `through_cut`, `editable_program` and
`triangulated_obj_export`. Each returns bounded guidance and exact
`next_requests` for operation or command discovery, without downloading the full
schema. Profile and program routes include typed examples; the export route
shows `triangulated:true` and explicit metre conversion. Choose the conversion
from the authored model units; the example assumes millimetres. Aliases include
`cube`, `shell`, `cavity`, `profile`, `through_hole`, `program` and `obj`.
Typed unknown operation and command lookup diagnostics matching these aliases
preserve their error code and supply a read-only `diagnostic.next_request` for
`describe_task`. Construction aliases for boxes, profiles with holes (including
`profile_solid`) and editable programs (including `define_program`) also include
`diagnostic.example_request`: a complete executable JSONL request, shared with
the corresponding task description. `example_request_usage` labels it as example
geometry for a fresh ordinary session at revision 0. It creates that example when
submitted; it is not an automatic retry or a translation of the rejected request.
Inspect and adapt geometry, request ID and revision for the intended edit. This
fresh-session scope also applies when reading the diagnostic in a precise or asset
session. Other aliases retain their discovery route; unrecognized names gain no
guessed request.
Discovery does not edit or select geometry. In precise or asset sessions the
ordinary task remains readable but reports `applicable:false`; choose the
appropriate explicit interface before modeling.

The routes distinguish a sheet shell from an open-top profile cavity, require
an explicit paired exit for through cuts, and show how differently named
program actions fit inside `define_program`. Follow their exact next requests
for current schemas and bounds. Syntax and examples do not establish that an
arbitrary input satisfies the geometry contract.

Use explicit reference execution for CPU-only discovery:

```sh
cargo run --release -p mesh-cli -- run --reference <<'JSONL'
{"command":"describe_operation","operation":"extrude"}
JSONL
```

The result contains `schema_version`, `operation`, the authoritative `contract`, and
`schemas.operation`, `schemas.selection_operation`, `schemas.program_edit` and
`schemas.program_action`. Null means this lookup publishes no same-named form;
consult the full schema and feature guide for differently named wrappers.
Program-only resource actions need not have a direct operation or selection wrapper. A `program_edit` belongs
inside an edit action with a count-checked target; a `program_action` is a complete
action.
Each returned schema includes its reachable definitions. The contract describes
selection requirements, geometry/topology bounds, attribute behavior, output roles
and an example for the supported form. Schema validity alone does not prove that an
input satisfies the geometry contract. Unknown operation names return `ok:false` without
changing the revision.

When the operation is known, add `"detail":"compact"` to request its contract
and example fields. Follow the returned `full_description` for the typed schemas.
Ordinary `prepare` and `commit` also accept compact detail for edits that can be
decided from guard results and role counts. See the [agent workflow](agent-workflow.md).

For a command envelope, use `{"command":"describe_command","command_name":"precise_inspect_features"}`
(or the command you intend to send). Use either `command_name` or its alias `name`
for the lookup, for example `{"command":"describe_command","name":"save"}`.

Nested asset commands use `scope:"asset_transaction"`, for example
`{"command":"describe_command","command_name":"set_patterns","scope":"asset_transaction","detail":"compact"}`.
These are payloads for `asset_apply.commands`, `asset_preview.commands` or
`asset_prepare.commands`, never top-level executable aliases. Compact discovery
links to its full typed schema. Omitted scope searches top-level requests first,
then ordinary transaction commands, then asset commands; explicit scope admits
only that typed namespace. `edit_part.commands` uses ordinary document commands,
so discover its nested edits with `scope:"transaction"`. The compact and full
`asset_apply` descriptions link directly to `set_patterns`, `set_instances` and
`edit_part`; the `set_patterns` description links to published/private pattern
inspection and includes the analytic clothoid resource contract.

Supplying both fields is a duplicate-field error. The result supplies `request_schema` and,
where supported, a typed result payload schema; it does not execute that command.
For a precise operation, inspect `capabilities.precise_geometry` and the precise
feature guide, then query `describe_operation` in the intended session mode.
[Precise solid union](precise-solid-union.md) uses a primary count-checked face
target plus a separate `tool` target and required rigid `tool_placement`.
Placement occurs privately inside the union; use `edit_solid_union` for its
retained placement or edit upstream stack parameters. Both operands must be
complete closed outward convex solids with strict transverse overlap after
placement. It is separate from ordinary Booleans and Scalar program actions.
The authored `precise_revolve`, `precise_profile_sweep`, `precise_loft` and
`precise_open_sweep` constructors take complete `source`/`params` and optional
`output_prefix` inside `precise_apply`/`precise_prepare`; their stack features use
`revolve`, `profile_sweep`, `loft` or `open_sweep` with no face target. See the
[constructor guide](precise-constructors.md) for the distinct parameter-edit actions.
[Precise cutting](precise-cutting.md) routes `precise_plane_trim`,
`precise_plane_bisect` and `precise_profile_cut` through `apply_to_target` inside
`precise_apply`/`precise_prepare`, using count-checked complete component faces.
The revision-guarded `precise_inspect_section` command reads ordered f64 sections
and reusable profiles; constructor reuse is explicit. These APIs remain separate
from ordinary Scalar programs. Discover typed envelopes and read the feature guide
for topology, precision and resource bounds.

[Precise boundary connections](precise-connections.md) use count-checked face/edge
targets, exact anchored loop ordering and an explicit second target for bridges
and stitches. They do not infer fuzzy correspondence or enter ordinary programs. A shared
operation can acquire precise constraints after entry. `precise_quad_shell` and
`precise_place` have selection forms rather than ordinary Scalar program forms;
stack actions are nested document commands. Discover their envelope with
`describe_command` for `precise_apply` or `precise_prepare`, or use `schema`;
`describe_command` does not accept `precise_feature_stack` as a top-level command.

Use `{"command":"capabilities","detail":"compact"}` for the current
`session_mode`, `backend` and `adapter`. Ordinary sessions also report the
full-history checkpoint policy. Omit `detail` for the operation list, budgets
and full feature catalog. Use `schema`
for the full bundle, including JSONL requests, document commands, program inputs,
queries, game edits and semantic contracts. The backing metadata lives in
[`schema.rs`](../crates/mesh-document/src/schema.rs),
[`operation-contracts.json`](../crates/mesh-document/src/operation-contracts.json) and
[`game-contracts.json`](../crates/mesh-document/src/game-contracts.json).
For a game suboperation, inspect the full bundle and its game contract.

Discovery and read-only inspection do not prove recipe execution. Ordinary
`preflight` runs CPU planning, the reference recipe oracle and represented-mesh
validation without publishing or invoking the configured executor. Precise operations
use their documented inspectors instead. Precise fitting/influence inspectors and
private fit jobs report CPU planning diagnostics, while `precise_inspect_features` reports
CPU inspection. A completed private job does not publish a candidate or bypass
prepare/commit. Recipe construction during a new prepare uses the configured
executor privately; commit publishes the validated result. Request replay returns
a recorded receipt without repeating execution. Inspect receipts and exact retained
evidence before claiming GPU construction. Even a GPU-configured modeling session performs
CPU topology planning and publication validation.

For environment modeling, [terrain tools](terrain-modeling.md) provide explicit
heightfields, triangle-conforming strips and `inspect_surface_support`. Select only
the upward `top` terrain role, not closed-solid side/bottom faces. A support report
is a revision-scoped CPU diagnostic over finite local samples; its frame axes are
columns, whereas assembly frame rotations are row-major matrices. Inspect actual
contact vertices, then apply one frame to the whole rigid assembly. Keep source
staging offsets separate from world placement. [Site modeling](terrain-site-modeling.md)
adds bounded grading, arbitrary footprint solids and profiled chain/T/Y networks.
[Site access primitives](site-access-modeling.md) add absolute-elevation chains,
explicit target-disk earthworks, retaining walls and stairs. The first three use
count-checked terrain-face targets; stairs is an independent program construction
action. Keep staging offsets distinct from authored site elevations.
[Building constructors](building-shell-modeling.md) are independent program actions:
`wall_path` includes segment-relative openings, `building_roof` includes explicit
joined wings, and `stair_flights` constructs L/U layouts. Opening indices are authored
segment indices; discover generated face/edge roles after every regeneration.
[Composable plant constructors](composable-plants.md) expose named graph collars
for explicit boundary connections. Stage joined graph/root/bridge faces through
a live component selection; assembly contact alone does not weld meshes.
Use `save_compact` for a complete ordinary checkpoint without JSON indentation,
retaining undo/redo and historical request replay at the existing 64 MiB encoded
file bound. Discover it with `describe_command`; reopen with ordinary `load`.
Add `"detail":"compact"` to `load` when you need the saved revision and editable
parameters. The [reopen example](agent-workflow.md#save-current-content-explicitly)
shows how to resume a guarded edit.
For solids specified by independent height curves or convex extreme points, the
[Python construction table](../sdk/python/README.md#choose-a-construction-from-the-drawing)
pairs each constructor with its guarded local edit and delivery checks.
If an agent needs an independent drawing to check a later edit, use
`save_with_dimension_target` with an expected revision to attach a bounded target
to the saved copy. `read_dimension_target` returns the target and its revision.
The SDK can validate the target against native geometry and the exported OBJ
and reject reuse after an intervening revision. Older binaries can read ordinary
checkpoints that omit this attachment. [Saving and reusing a dimension target](../sdk/python/dimension-policy.md#retain-a-target-in-the-native-checkpoint)
Use [`save_current`](current-state-checkpoints.md) when you explicitly want a
current-content snapshot without saved historical replay. The earlier tree authoring
[Python controls recipe](tree-controls.md) remains available. [Native vegetation
constructors](vegetation-modeling.md) expose `branch_network`, `leaf_blade`, `frond`
and `root_flare` as independent Scalar program actions with `vegetation_v1` recovery.
Leaf/frond outputs are open disks; do not apply closed-volume assumptions to them.

## Run a small reference session

This example starts a new document, creates a box, names its upward face and
extrudes it. It does not write files. Run from the repository root:

```sh
cargo run --release -p mesh-cli -- run --reference <<'JSONL'
{"command":"apply","request_id":"box","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}},"output_prefix":"box"}]}
{"command":"select_normal","request_id":"top","expected_revision":1,"name":"top","normal":[0,0,1],"min_dot":0.999}
{"command":"resolve","name":"top"}
{"command":"apply","request_id":"raise-top","expected_revision":2,"commands":[{"command":"apply_to_selection","name":"$top","operation":{"kind":"extrude","offset":[0,0,1]},"output_prefix":"raised"}]}
{"command":"resolve","name":"raised.cap"}
{"command":"inspect"}
JSONL
```

All six responses should have `ok:true`; the selected `top` and `raised.cap` each
resolve to one face, and the final revision is 3. The box has signed volume 12 after
extrusion. This fixed example assumes the preceding lines succeeded. A controller
must check each response and selection count before sending dependent requests.
A JSONL session continues after ordinary request errors: process exit status alone
is not proof that every request succeeded.

Pipe-based clients should read each response before sending the next request, or
drain stdout concurrently while writing a batch. Writing the entire batch before
reading can deadlock when a large schema or mesh response fills the output pipe.
Redirecting a prepared request file to stdin also avoids a blocked pipe writer.

Remove `--reference` to request actual GPU execution. Initialization/execution failure
does not choose the reference executor. Report the backend from capabilities or
receipts; the model path includes CPU planning and publication validation even when
recipe construction uses the GPU.

## Select semantically and check cardinality

Prefer an operation's output roles to guessed IDs. `output_prefix:"raised"` publishes
roles such as `raised.cap`; `apply_to_selection` can consume `"$raised.cap"`.
`resolve` returns revision-qualified references. Roles may be empty and are specific
to the operation; face roles do not automatically imply vertex or edge groups.
Document outputs prefix vertex roles with `vertices.` and edge roles with `edges.`.
Stored outputs track entities. Some operations remap face/edge descendants; other
replacements prune retired IDs. Outputs do not automatically include every face
added later. For a whole body that keeps changing, define a live component
selection from a count-checked semantic face query or face output. Resolution expands
the seed to the currently connected face component, checks the final count, and
rejects seeds spanning disconnected components. Component seeds cannot recursively
reference other components or project edge/vertex targets. Programs can consume
`{"kind":"component","name":"body"}` as a target source; keep both seed and final
component counts bounded. See [component selection contracts](live-component-selections.md).

Normal queries (`{"kind":"normal","direction":[x,y,z],"min_dot":0.999}`)
accept any finite nonzero f64 direction magnitude. Squared norms that overflow,
underflow or become subnormal use scale-safe normalization; well-scaled inputs
keep their established arithmetic. Positive direction scaling does not change the
angular intent. `min_dot` remains an explicit normalized-dot threshold in `[-1,1]`;
zero/nonfinite directions reject and negative scaling reverses orientation.

For interactive commands, resolve/query, verify entity kind and expected count in the
controller, then submit the edit at that same revision. `select_normal` itself does
not enforce a count. Programs enforce it inside each `Target`; for example:

```json
{"source":{"kind":"output","step":"opening","role":"cap"},"entity_kind":"face","min_count":1,"max_count":1}
```

That fragment is a program target, not a complete JSONL request. See the
[program guide](parameterized-modeling.md#definition-and-dependencies) for query
sources and complete programs. Generated IDs change on regeneration; never persist
those IDs as construction dependencies. Parse u64 IDs losslessly (including values
above JavaScript's safe-integer range); mesh-map keys are decimal strings.

For immediate publication, ordinary `apply` accepts `detail: "compact"` and
returns the same bounded receipt summary as compact `commit`, with
`difference: null`. It does not retain a before/after snapshot for reporting.
Omitted or `"full"` detail keeps the complete existing receipt. Detail does not
participate in request identity: replay can change response detail while retaining
the same commands and request ID. After later edits, an old replay receipt still
names its original revision; the top-level `current_revision` names live state.
Python `Client.apply(..., detail="compact")` and
`ProgramDocument.build(..., detail="compact")` expose that option. Their default
calls keep the original protocol requests.

## Revisions, previews and recovery

To audit two saved ordinary program checkpoints, use the Python SDK's
[`compare-revisions`](../sdk/python/revision-compare.md). It reopens both sources
and compares retained parameters, program fields and independent drawing targets.
Check the changed paths and truncation counts before making a locality claim;
target freshness and field equality do not establish geometric correctness.

- Read the current revision with `inspect`. Successful published edits, selection
  changes, undo and redo advance it. Read-only queries and `prepare` do not.
- Send a fresh `request_id` and `expected_revision` for each intended `apply` or
  `prepare`. All document commands in one request succeed privately or publish none.
- Use `prepare` with the same fields as `apply` to inspect `preview`, `outputs` and
  `provenance`. Publish with `{"command":"commit","token":"RETURNED_TOKEN"}` or
  release it with `{"command":"discard","token":"RETURNED_TOKEN"}`. The returned
  token belongs to this process/document/base revision; do not invent or persist it.
- After another edit, undo or redo, old references/previews are stale. Reinspect,
  resolve semantic selections again and prepare against the new revision. Commit
  consumes its token even if the candidate is stale; reprepare rather than reuse it.
- For an unresolved transport response, drain it before sending another request;
  the [Python client's `recover()`](../sdk/python/transport.md) does this without
  resending. To recover a recorded mutation receipt by replay, send the exact same
  command list and `request_id`. Matching requests are deduplicated; changed commands with
  that ID conflict. A replay returns the original receipt without making a new edit,
  even if the document has since moved on. Inspect current state before continuing.
- On `ok:false`, read `error`, `diagnostic` and the reported `revision`. Correct the
  failing bounds, selection or revision; do not assume a partial edit or implicit
  repair. A program-step failure identifies the consuming step. Use a new request ID
  for the corrected intended edit.

These ordinary recovery envelopes have explicit precise counterparts: use
`precise_inspect`, `precise_prepare`/`precise_commit`/`precise_discard`,
`precise_undo`/`precise_redo` and `precise_save`/`precise_load` in a precise session.
`precise_begin` checks the ordinary revision, then starts a separate precise document
at revision 0. Read its revision before dependent requests. Use exact matching
request IDs and command lists for precise replay as well. See the [precise guide](precise-modeling.md)
for entry restrictions and the runnable [stack example](examples/precise-feature-stack.jsonl).

At most 32 previews can remain pending. Import/load replace the document and clear
pending previews. While a program is active, edit its definition/parameters or bake
it before ordinary direct document edits. [Native checkpoints](modeling-foundation.md#transactions-history-and-persistence)
retain editable intent; OBJ and the HTML snapshot viewer do not run transactions.

Workspace JSON parsing enables `serde_json/float_roundtrip` so authored `f64`
controls retain their bits through native save/load and checksum validation.
Keep that feature when embedding the Rust document layer; do not round controls
or disable integrity checks to repair a checkpoint. IDs still require independent
lossless `u64` handling in clients. Preserve authored arithmetic as well as IDs:
compute `f64` controls without intermediate `f32` rounding, and keep source
coordinates, represented diagonals and target domains fixed during a comparison.
A representability rejection is evidence about the unchanged bound; it is not
permission to round the target, change its scale or drop a difficult sample.

## Precise workflow details

The [precise modeling path](precise-modeling.md) is a separate opt-in document with
explicit `precise_*` requests. Its operation and target subset is narrower than
the ordinary API. Enter it only after preparing the source and named selections;
ordinary geometry commands reject while it is active. Preserve f64 coordinate
values and lossless u64 IDs when storing or replaying its JSON. Local finishing
uses `boundary_blending_rows` and position-only `subdivision_constrained_fair`;
frames and views remain unsupported by that local fairing operation. Broader
`subdivision_surface_fit` supports position and frame constraints on a 4–256-face
disk. Inspect fixed/free control support with `precise_inspect_influence` and
read-only fitting diagnostics with `precise_inspect_surface_fit`. Neither inspector
publishes geometry or certifies GPU execution. Use count-checked f64 spatial bounds
to name regions and exactly-one-face sample selections before editing. Bounded
union/intersection/difference targets support overlapping spatial boxes; counts and
entity kinds are checked at each nested target. Resolve
new selections against the current revision after each edit. For independent
normal/tangent fitting, use `params.frame_mode: "orientation"`. Inspect conflicts
with `precise_inspect_surface_fit_conflicts`; for long attempts use the bounded
start/poll/cancel diagnostic jobs described in the [precise guide](precise-modeling.md#independent-orientation-constraints-and-private-jobs).
A completed job is diagnostic only; publication still requires precise prepare/commit.
For [precise surface solids](precise-surface-solids.md), bake ordinary programs
before entry, then use `precise_quad_shell` and `precise_place` with count-checked
face targets. `precise_export_glb` explicitly converts selected geometry to local
f32 positions plus placement transforms. Its tolerance covers decoded f64 node
evaluation; inspect the separate f32-consumer error before claiming engine-world
precision. Precise operations are not Scalar program actions.
Use an [editable precise feature stack](precise-feature-stack.md) to retain profile-solid,
planar/rounded detail, rim chamfer/fillet, shell thickness/weights and rigid placement parameters.
[Precise profile constructors](precise-profile-solids.md) take authored f64 rings
directly and omit mesh targets; they can start in an empty precise document.
Their nested `precise_profile_solid` document command is discovered through
`describe_operation`, with the enclosing request from `describe_command`.
Constructor edits replace complete same-kind parameters while retaining their
profile. [Precise solid details](precise-solid-detailing.md) accept count-checked planar
face disks, with a separate exit disk for a through opening. Detail edits can change
the footprint's dimensions/placement while retaining its corner count and targets.
Use opt-in constructor `detail_roles` for named wall/cap/rim targets, and apply rim
chamfers before details remesh their adjacent side quads. Discover
`precise_solid_detail` and `precise_rim_chamfer` for geometry; discover the enclosing
precise transaction for stack edits. [Rounded details](precise-rounded-detailing.md)
use `precise_rounded_solid_detail` and `precise_rim_fillet`. Rounded-detail edits
retain the four-corner count, operation kind and entry/exit targets; rim edits
retain their source target and boundary mode. Both permit radius and sample-count
changes. A rounded detail's conservative enclosing sharp rectangle must also
fit. Define a bounded ordered stack through `precise_feature_stack`, then edit named features through
the same precise transaction APIs. Inspect parameters and frozen weight domains
with revision-guarded `precise_inspect_features`. Face targets use names/output
roles and bounded set operations; resolve source spatial regions to names before
definition. A live stack rejects direct modeling and selection commands; precise
history and recovery remain available. Regeneration uses the
immutable source and fresh generated IDs; resolve published roles again.
Use `edit_batch` with 1–32 distinct named parameter action objects when coupled
controls must regenerate together. Each batch validates all updates and regenerates
once; individual commands still regenerate separately. Native history retains the
batch and requires `precise_feature_batch_edits_v1`. The 64 MiB checkpoint bound
still applies, including when saving a returned baseline.
The retained detailed-enclosure cycle (`artifacts/precise-solid-detailing/README.md`, archived)
checks the original source controls, frozen floor targets, batched detail edits,
recovery and returned native reopening on reference and Metal. Use its exact
reports for acceptance claims; it does not establish general curved solid editing.
The rounded extension (`artifacts/precise-rounded-detailing/README.md`, archived) keeps those
same original source/control domains and adds sampled profiles and fillets.

## Extend an operation across layers

Use the smallest supported surface, and document any layer that remains unavailable.
For a new operation, inspect these registration points together:

- `mesh-model/src/lib.rs`: typed `Operation`, planning dispatch and output roles;
  keep geometry in its operation-specific module.
- `mesh-document/src/lib.rs`: `SelectionOperation` and selection resolution;
  `program.rs` and its resolver modules: parameterized `Edit` and replay.
- `operation-contracts.json`: selection requirements, limits, attribute policy,
  named roles and runnable direct example. Game suboperations also have game contracts.
- Ordinary `native.rs`: ordered append-only capability guard for current content,
  history and retained receipts. A guard must detect an operation even after undo
  and a new branch.
- Precise `precise.rs`: derive `required_capabilities` from precise content, feature
  definitions and retained command/history branches, and validate command/recipe
  replay on recovery. Precise capabilities do not use the ordinary ordered prefix.
  Stack changes also need immutable-source, frozen-domain and downstream regeneration
  checks in `precise_features.rs` and its tests.

Schemas come from the typed inputs. Advertised direct-operation membership and focused
lookup come from those schemas; do not add a separate operation-name list in the CLI.
Test the applicable layers, failures and continuation, then update the feature guide.

## Verify and leave reproducible outputs

Use the [contributing checks](../CONTRIBUTING.md#scope-and-checks) for the changed layer.
`python3 scripts/check.py quick` runs formatting, runner self-tests, strict Clippy, a
release CLI build and reference protocol smoke. `reference` adds CPU tests; `gpu` adds
the full workspace suite and actual GPU smoke compared with reference. Preview
commands with `--dry-run`; each actual run writes logs and `summary.json` to a fresh
ignored directory (or new `--out PATH`).
A protocol change should exercise success, expected rejection and continued session
behavior. Geometry changes need independent expectations plus relevant execution
comparisons; shared-planner GPU/reference agreement alone is insufficient.

Keep new logs, checkpoints and exports in a fresh subdirectory of ignored
`artifacts/local/`, or a temporary directory. Create parent directories before JSONL
exports. Existing recorded drivers refuse to overwrite their evidence; use focused
integration tests for ordinary reruns. Retained reports are indexed in the
[verification history](verification-history.md) and describe their original revisions.
Report the commands actually run, binary/revision, fixture and executor. A passing
storage or private-candidate diagnostic is not published geometry; a rejected
construction leaves its downstream quality/export stages unexecuted. Separate
coverage, target fidelity, topology validity and backend agreement in the result.

## Modeling task notes

Resolve every primary and secondary target against the current revision. Program
regeneration must independently resolve each count-checked target: side faces,
reference faces, second/third loops, seeds, pins, handle groups and closed components.
The examples and contracts below describe their distinct request shapes.

### Local topology and shaping

For low-level mesh edits, use [edge subdivision and vertex welds](edge-split-merge.md),
[vertex bevel](vertex-bevel.md), and [segmented extrusions](extrusion-primitives.md).
`vertex_bounds` queries select corners by inclusive represented coordinates. Target
welds accept a separately count-checked vertex target in programs. Vertex bevel
`segments` refines a planar cut cap, not a rounded fillet. Split fractions follow each edge's stored endpoint order.

Use [face conversion](face-conversion.md) to publish existing polygon triangles or
join explicitly selected triangle pairs into quads retaining their original diagonal.
[Vertex slide](vertex-slide.md) moves selected vertices along adjacent unselected
rails; semantic direction resolution must identify one unique rail per vertex.
[Edge and vertex rip](rip.md) require a second explicit side-face selection: direct
operations take face IDs, selection operations name a face selection, and programs
use a separate count-checked face `Target`. A rip opens boundaries without adding
closing walls or caps.

For position-only shaping, use [shrink/fatten](shrink-fatten.md) with an explicit
normal weighting rule, or [loop shaping](loop-shaping.md) for circles, ellipses and
arc-length spacing. Closed-loop spacing requires at least one pin; selection edits
name a vertex selection and programs use a separate count-checked vertex `Target`.
[Spin/screw extrusion](spin-extrude.md) extends an existing boundary and publishes
frontier edges for subsequent edits. These operations retain ordinary polygon
planarity and reject invalid results atomically.

For local topology work, use [selective face subdivision](face-subdivision.md) for
conforming triangle/quad grids and [individual faces](individual-faces.md) for
independent inset panels and signed normal extrusion with area-centroid scaling.
[Dissolve](dissolve.md) removes redundant collinear vertices or merges compatible
coplanar edge/face regions while preserving the documented corner fields.
[Knife paths](knife-path.md) cut simple surface-space polylines with shared boundary
samples; a noncoplanar transition requires an explicit path point on the shared
edge. Explicit `knife_vertex_path` permits exact source vertex endpoints and transverse
crossings; `connect_vertex_path` uses an ordered list of independently count-checked
vertex targets. `subdivide_surface_faces` refines explicit quad physical triangles
without bilinear smoothing. Historical `knife_path` and `subdivide_faces` retain
their earlier rejection contracts. Discover each ordinary operation separately;
these are not precise feature-stack commands.
For [physical surface cuts](surface-triangle-cutting.md), discover
`split_surface_edges`, `knife_surface_path` or `cut_surface_loop`. Only affected
explicit faces convert through their stored triangles; author bends at every
physical fold. Closed loops publish `inside`, `outside` and
`edges.boundary`. Native recovery requires `surface_triangle_cutting_v1`.
These are bounded atomic polygon operations, separate from triangle/candidate
experiments. Consume count-checked named outputs; individual source-indexed roles
are ordered by the current source FaceIds and are revision scoped.

### Boundary connections and support cuts

Use [internal support offsets](internal-edge-offset.md) to split a planar quad
collar without moving its existing surface: `side_faces` is a separate face target.
[Boundary resampling](loop-connections.md) takes an explicit one-vertex `seed`
and nonempty `pins` target; consume its new `edges.loop` output after reconstruction.
[Curved bridges](loop-connections.md) use a second edge target and geometric anchors
for correspondence. [Surface wireframes](surface-wireframe.md) support developable
faceted cages with bounded junction angles, not arbitrary doubly curved meshes.

### Bevels, patches and shells

Use [branching quad relief graphs](quad-detail-junctions.md) for connected T/Y/X
channels and ribs on a bounded planar quad disk. The whole component is refined;
outer boundary geometry is fixed but its topology changes. Width is blended field
support, and node depth is a control rather than an exact pin under overlapping
support. Resolve each node through an exactly-one-vertex target; use `faces` for
subsequent bending and shelling. Native recovery requires `quad_detail_junctions_v1`.

Use [all-quad bevel routes](quad-bevel-routes.md) for bounded nonbranching paths
with multiple turns or closed loops. Open routes require both progressive endings;
closed routes reject endings. Keep corner stars disjoint and pole transitions clear
of corners. Use semantic width/pole anchors and generated corner/rail roles. The
all-quad result can feed `quad_shell` when the complete component is an open quad
sheet; source planarity, precision and contact bounds still apply.

Use [tapered bevels](tapered-profile-bevel.md) for shared zero-width endpoints on
open convex rim chains; the original variable-width operation remains positive-only.
[Quad transitions](quad-transition-bridge.md) join explicit 2:1 boundary counts without
resampling their endpoints. [Quad resampling](quad-resample-boundary.md) instead rebuilds
one regular collar, retaining pins and the opposite ring; `seed` and `pins` are separate
vertex targets. [Faceted support offsets](surface-support-loop.md) use separate side-face
targets and preserve source triangles by partitioning them, so their output contains
triangles as well as quads. Use a complete-component variable shell after these cuts.
All four expose direct, selection, scalar-program and JSONL APIs, guarded by
`wrist_topology_primitives_v1`. See the [wrist workflow](wrist-housing.md).

Use [variable-width bevels](variable-profile-bevel.md) with a separate exactly-one-face
reference target and disjoint vertex width groups covering all selected edge endpoints.
[Surface blends](surface-blends.md) derive slopes from adjacent source triangles;
`max_boundary_angle_radians` bounds the actual sampled join, not an analytic smooth surface.
[Quad shells](quad-shell.md) reuse the variable-shell thickness-group interface but
require one complete connected open quad sheet. [Branch surfaces](branch-surface.md)
use separately count-checked second and third edge targets and three explicit shared-endpoint
junction paths.

Use [attached multi-section lofts](attached-loft.md) to connect existing endpoint
loops through authored world-space guide rings and a separate `second` edge target.
[Nonplanar quad patches](nonplanar-quad-fill.md) retain
spatial boundaries and require an explicit positive projection normal.
[Variable shells](variable-shell.md) consume complete open components, triangulate
skins and support polygon holes. Thickness groups use count-checked vertex targets
in programs and named vertex selections in selection edits; overlaps reject.
[Angled profile bevels](angled-profile-bevel.md) use a separate exactly-one-face
reference target and measure width as signed plane offset, with bounded convex
trivalent neighborhoods. All four expose typed operations, selection edits, scalar
programs and JSONL discovery.

### Boundary extrusion and integrated details

Use [attached curve extrusion](attached-curve-extrude.md) to extend an existing
closed planar boundary through sampled cubic spans with scale/twist controls.
Use [open-chain offsets](open-edge-offset.md) for physical parallel strips with
explicit butt or tangent-extension ends. Both publish `edges.frontier` for continuation.
[Custom profile bevel](custom-profile-bevel.md) takes authored monotone samples
on a convex reference-face rim: direct operations use one `reference_face` FaceId,
selection edits name a separate face selection, and programs use a separate
exactly-one-face `reference_face` target. [Guided quad fill](guided-quad-fill.md) takes
a closed edge boundary
and four geometric corner anchors; opposite side counts must match. Its additive
side-tangent and center-bulge controls preserve all boundary samples and do not
implicitly match adjacent surface derivatives.

Use [boundary edge offsets](edge-offset.md) for connected parallel mitered strips;
consume `edges.frontier` for continuation. [Wireframe](wireframe.md) replaces one
complete connected planar surface component with a closed grille, keeping one
aperture per source face. It does not convert arbitrary curved cages.
[Rounded vertex bevels](rounded-vertex-bevel.md) replace isolated convex trihedral
corners with quadratic sampled patches; width is edge setback, not sphere radius.
[Spherize](spherize.md) projects vertices radially onto an explicit world-axis
ellipsoid. Position-only edits retain polygon planarity requirements.

For integrated enclosure features, consult [closed path features](closed-path-features.md),
[edge flanges](edge-flanges.md), and [feature patterns](feature-patterns.md). These
edit the existing surface with shared topology and explicit bounds. They do not
implicitly Boolean-union separate parts. [Live component selections](live-component-selections.md)
provide current whole-component faces for subsequent operations.

### Character state and derived data

For characters, start with the [character API/state guide](character-api.md).
`character_shape` has separately resolved seed/pin targets and disjoint mask groups;
program scalar controls and symmetry constraints replay without stored generated IDs.
`quad_rotate_edge` and `retopo_extrude_quad` take exactly one edge, while `retopo_relax`
takes vertices and `retopo_draw_quad` is a constructor. Reference snapshots explicitly
scope their own face IDs. Read-only `character_surface` and `character` requests
require `expected_revision` and identify CPU-derived execution. Save the native cage,
character definition and optional multires hierarchy as explicit related artifacts;
source changes require validated rebind/rebuild/transfer. Discovery lists their typed
schemas and contracts. No topology-unsafe automatic correspondence repair is implied.

### Organic character continuation

Use [connected retopology](character-retopology.md) for boundary-attached projected
strips, equal-count loop bridges and four-sided fills. Use [local triangle remeshing](character-remesh.md)
for explicit triangle patches; call `character_surface` / `inspect_remesh` when the
remaining edge-length violations matter. Its report is planning evidence, not a GPU
execution receipt. `converged: false` can be a valid constrained result.

[Character APIs](character-api.md) expose explicit `transport_detail`,
`reproject_detail`, weight brushes and `corrective_from_pose`. Skin/detail values
remain separate revision-scoped derived JSON. Obtain ordered vertex indices or
derived-level face IDs from the matching bound snapshot; use named/count-checked
targets for document edits. A successful corrective solve certifies requested sample
reconstruction only; inspect `pose_report` and author activation explicitly.

### Anatomy modeling

[Surface traces](surface-trace.md) take ordered triangle corridors: each route entry
is an exactly-one-face target, independently resolved on program regeneration.
[Curve sculpting](curve-sculpt.md) uses those paths with width/depth controls and
separate vertex pins/masks. [ARAP](arap-deform.md) uses disjoint hard handle groups
and pins; inspect its solver report before committing an expensive edit.
[Quad junctions](quad-junction.md) replace a bounded quad disk using named templates
or authored connectivity and explicit interior guides. The boundary is retained.
All four have direct, selection and scalar-program wrappers and native guard
`anatomy_modeling_tools_v1`. The [runnable example](examples/anatomy-modeling.jsonl)
exercises handle deformation and parameter regeneration.

`character_surface` kinds `inspect_surface_trace` and `inspect_arap` require
`expected_revision`, return CPU-derived reports and leave the document unchanged.
Reports do not certify GPU execution. Paths require authored corridors; pole
templates require authored guides. These APIs do not infer anatomy or rigging.

### Facial modeling controls

Use [physical surface bands](surface-offset-band.md) on explicitly developable
triangle patches. Their `curve` uses the same independently resolved face corridor
entries as `surface_trace`; distances are signed physical supporting-line offsets.
Consume `band`, `band_N`, `edges.loop_N` or `edges.loops` outputs for continuation.
Use [irregular quad fills](irregular-quad-fill.md) for an even boundary with authored
quad indices and interior guides; use its `fill` or `patch` face roles.

[Density remeshing](variable-density-remesh.md) takes a face target and a field of
disjoint vertex groups. Selection `params.groups` entries use `target` as a named
vertex selection and `target_length`; program groups use a count-checked `Target`
and `Scalar`. Their union must cover every selected patch vertex exactly once.
The read-only `inspect_density_remesh` report retains unmet protected-edge targets.
Its new vertex IDs are private candidate IDs, not live references or guaranteed
IDs for the next commit; resolve actual published outputs before continuing.

[Volume ARAP](volume-arap.md) takes a main vertex target, optional pins, hard handle
groups, and separate `params.components` vertex targets covering complete closed
components. Selection components are names; program components are count-checked
targets. Resolve all secondary targets again after regeneration. Its read-only
`inspect_volume_arap` reports constrained stationarity and mathematical/represented
signed volume. Both inspections use `character_surface` with `expected_revision`.
Discover full contracts through `describe_operation`; native replay requires
`facial_modeling_tools_v1`. See the [facial plan](facial-modeling-plan.md).

### Subdivision-ready topology

Use [mixed-face patch replacement](quad-patch-replace.md) to replace one disk with
explicit authored quads while retaining its boundary. [Quad inset bands](quad-inset-band.md)
consume exactly one quad; `fraction` measures a bilinear chart coordinate, not world
width. Each `normal_offset` is absolute from that original chart. Named `cap` and
`edges.loop_N` outputs support continuation. [Strip removal](quad-strip-remove.md)
consumes one count-checked closed interior edge loop, preserves both outer boundaries
and rejects incompatible fields or protected retired edges. Its error bound applies
to represented triangle surfaces. Consume new outputs after topology changes.
The [scalar example](examples/subdivision-topology.jsonl) exercises all three and
regeneration. Native recovery requires `subdivision_topology_tools_v1`.

### Curved character regions

Use [curved region extrusion](curved-region-extrude.md) on a quad disk facing an
explicit frame direction. Taper and twist act in that frame; they do not follow
each face's own normal. Consume `cap` and `edges.top` for continuation.
[Multi-face inset rings](quad-region-inset.md) take world-space points in oriented
boundary order starting at a uniquely matched geometric anchor. They retain the
cap graph; cap interior positions stay fixed, and incompatible ring guides reject.
[Curve fitting](fit-loop-curve.md) takes a closed authored polyline and ordered
landmarks using exact represented source positions. Resolve the current loop
before authoring those anchors; upstream geometry changes require updated anchors.
Pinned landmarks must equal their authored target points. Uniform spacing applies
to source vertices between landmarks along the authored polyline, not final chord
lengths. All three expose selection and scalar-program wrappers; discover each
schema rather than assuming a shared `params` envelope.


### Surface-following regions

Use [normal region extrusion](extrude-normal-region.md) for signed movement along
frozen selected-face-area vertex normals. Its scalar taper scales the source
patch about its unique-vertex centroid, including curved depth; distance is a
pure normal offset only when taper is one. Use `cap` for continuation.

[Width-driven curved inset](inset-curved-region.md) consumes a quad disk and an
explicit `projection_normal`. Each ring has an absolute increasing `chart_width`
and signed `depth`. Width is a supporting-line distance in the projection chart;
depth follows the chart normal after lifting onto source triangles. The tool
redistributes interior cap vertices and publishes the authored inset's named roles.
It does not measure geodesic widths or preserve the complete interior surface.

[Boundary-driven patch fitting](fit-patch-boundary.md) consumes a face disk, closed
polyline points and exact source landmarks. Boundary constraints drive the
existing ARAP interior solver; separate optional vertex pins stay fixed. Selection
edits take solver settings in `params`, while programs take `iterations` and
`tolerance` directly. Resolve secondary pins again on regeneration. Existing
loop-only fitting remains available when no interior solve is wanted.

Use [local surface-region insets](curved-modeling.md#surface-region-inset) for
width-driven rings without an authored projection frame, including concave quad
disks. Width controls boundary tangent miters before bounded triangle tracing;
it does not guarantee constant geodesic boundary distance. Cap interior vertices
keep their source tangential positions. Use `cap`, `band_N` and `edges.loop_N`
outputs; `band_N` starts at one and `loop_0` is the retained boundary.

[Local profiled quad junctions](quad-profile-graphs.md) use two semantic selections:
a local planar face disk and a three- or four-edge star. Width/floor-width are
physical half-widths. One genuine boundary leaf can infer an open mouth; other
leaves receive closed caps. The face output `faces` covers the replacement patch,
so query the full component separately before whole-body bending or shelling.
Programs preserve f64 controls and independently re-resolve both targets. Native
history requires `quad_profile_graphs_v1`. This bounded one-junction template is
separate from whole-component sampled relief and nonbranching bevel routes.

[Connected profile networks](quad-profile-networks.md) add multi-segment tree runs
and multiple branch nodes. Face and graph targets remain separate; station
width/floor-width/depth overrides use independently resolved exactly-one-vertex
targets. Unspecified graph nodes use the global controls. The new operation has
its own `quad_profile_networks_v1` native capability and keeps the older single-star
operation available. Discover cap and boundary requirements before building a
network; downstream shell and subdivision limits remain independent.

[Refined profile transitions](profile-transition-controls.md) retain those original
rails while adding independent floor/shoulder collars and optional taper pole
placement. Use `floor_collar`, `shoulder_collar`, `shoulder_transition` and
`vertices.cap_poles` outputs. Whole collars are annuli and combined end-cap roles
can be disconnected; select a bounded single disk before crease-aware patch
fairing. `subdivision_crease_fair` protects crease endpoints and fractional/dart
supports while reducing the finite smooth-region objective. Both new operations
require `profile_transition_controls_v1`; old operations retain their replay behavior.

[Curved profile sections](curved-profile-sections.md) add sampled wall cross sections,
Hermite taper depth and multirow quad end blends for one straight interior rib or
channel. Require an exactly-one-edge program graph target. Branches, stations,
mouths and legacy support fractions reject. New intent requires
`curved_profile_sections_v1`; geometric controls retain f64 through Scalar edits.

[Connected curved profiles and directional shells](modeling-composition.md) add a
separate bounded tree policy and authored-direction skin separation. Use
`quad_profile_network_blended` for supported turns/branches with uniform section
controls and disjoint leaf tapers; `vertices.end_grid_controls` exposes its cap
controls. `directional_quad_shell` measures thickness along the normalized direction,
not surface normals, and requires every source triangle to face that direction.
Both require `modeling_composition_v1`. Existing field, precision and downstream
subdivision limits still apply; follow the composed example before adapting dimensions.

[Extended profile networks](extended-profiles.md) use the separate
`quad_profile_network_extended` operation and `flexible_profile_networks_v1`
capability. Its `params.section` wraps the curved controls, and
`params.shoulder_spacing` authors fractions across the shoulder collar. Wall knots
are normalized to the default section and scaled at each station. Resolve every
station through an exactly-one-vertex target. Trees use a selected planar disk;
closed convex circuits use a selected annulus and preserve the unselected island.
The source selection and graph selection have separate topology requirements.
Consult the feature guide for end-control semantics and downstream shell limits.

[Surface-following profiles](surface-profiles.md) use `surface_profile_network`
and `surface_profile_networks_v1`. Supply the extended profile under
`params.profile`, an explicit projection `direction`, a
`max_normal_angle_degrees` bound and `max_source_deviation`. Widths measure the
projected footprint; depth follows interpolated source normals. Build the curved
source before detailing, keep graph/station targets count-checked, and use the
feature guide to distinguish surrounding-surface preservation from profile relief.

[Quad-chain bevels](curved-modeling.md#quad-chain-bevel) accept two-sided quad
collars through valence-four interior vertices. Width measures physical setback
along existing transverse source edges; profile coefficients retain authored
f64 values. Open chains taper to unchanged zero-width tips over their first and
last selected segments. Use `bevel`, `shoulders`, `edges.rail_left` and
`edges.rail_right` after replacement; left/right follows deterministic topology
orientation. Branching junctions and marked retired selected edges reject. Both
operations put controls in `params`, support count-checked scalar program edits,
and require native capability `curved_modeling_tools_v1`.

[Controlled curved bevels](controlled-curved-bevels.md) add explicit taper lengths,
full-width boundary caps and three-sample quad transitions. Width stations address
existing chain vertices: use exactly-one-vertex semantic targets, ordered along
the deterministic chain, and re-resolve on regeneration. Taper attenuates the
authored baseline widths. `bevel_quad_corner` takes exactly two adjacent edges of
a complete four-quad star with explicit `miter` or `patch`; it does not join
arbitrary long chains. Both require `controlled_curved_bevels_v1`.

[Connected curved bevels](connected-curved-bevels.md) extend the corner to two
multi-edge arms around exactly one topological turn. The separate
`bevel_quad_chain_terminated` uses odd profile counts and authored distance or semantic vertex pole
anchors to distribute endings over quad rows; opposed pole pairs need two full
profile stations between them. It does not attach those endings to the connected
corner operation. `insert_quad_chain_stations` creates actual arclength samples by
propagating conforming cuts through convex planar quad strips. Use it before bending
when a curved collar needs more stations. Consume `edges.chain` and exactly-one
`vertices.station_N` outputs; propagation can replace faces outside the immediate
collar. All three require `connected_curved_bevels_v1` for native replay.

### Local quad contours

Use [open-chain fitting](fit-edge-chain.md) for an authored polyline with exact
endpoint landmarks; both endpoints must be pinned. Its optional `deformation`
region is a separately resolved vertex selection/target containing the entire
chain. Retain enough fixed exterior constraints for the bounded ARAP solve.

[Solving a junction](quad-junction.md#solved-preset-placement) chooses one supported
pole-quartet layout and computes its nine interior positions with a fixed boundary.
The final represented fixed-point residual must satisfy the requested tolerance.
This does not infer topology or anatomy.

[Partial strip removal](partial-quad-strip-removal.md) accepts an explicit local
replacement and endpoint transitions, or a generated five-by-four grid template
with six solved transition vertices and four fixed core rail vertices. Use its core and transition outputs after
retired IDs change. See the [combined workflow](local-quad-contour-modeling.md).

Use [local pole relocation](quad-pole-relocate.md) to move a supported 3/5 pair
one explicitly selected diagonal step, with fixed vertices and a conservative
represented-surface distance bound.

[Partial support-row insertion](partial-quad-strip-insertion.md) includes an array-free
two-quad harmonic template, preserving the boundary and adding one short open row.

### Quad shape control

Use [atomic pole routes](quad-pole-route.md) for an explicit two-to-sixteen-hop
corridor moving the same supported 3/5 pair. Later invalid hops reject the whole
route; consume the final pair/path roles after publication. This does not search
for a route automatically.

[Longer generated support rows](quad-support-rows.md) consume a count-checked
three-to-sixteen-face strip with geometric endpoint anchors. Their `edges.row`
output can feed `profile_quad_row`, whose physical distance profile and source
arclength taper preserve automatic endpoint pins and authored interior landmarks.
Rail and landmark anchors resolve again on regeneration; upstream changes may
require new anchors. Both operations require `quad_support_rows_v1` for native
replay; routes require `quad_pole_route_v1`.

[Finite subdivision patch fairing](subdivision-patch-fairing.md) preserves cage
topology, boundary fields and an optional separately resolved vertex `pins` target.
Its objective measures one-pass Catmull–Clark samples, not a limit surface.
Use revision-guarded `character_surface` kind `inspect_subdivision_patch_fair` for
CPU-derived prospective measurements. Native replay requires
`subdivision_patch_fair_v1`. The [combined overview](quad-shape-control.md) separates
these contracts and the planned connected acceptance workflow.

### Subdivision surface controls

Use [finite subdivision surface controls](subdivision-surface-control.md) to move
evaluated samples through their cage, fit authored contour correspondences or fit
selected reference triangles. A sample addresses a source quad, child corner,
child triangle and barycentric weights; it never requires a generated subdivision
face ID. Selection wrappers resolve each sample's named exactly-one-face selection;
programs re-resolve each count-checked face target on regeneration. Pins are a
separate vertex target. An embedded reference surface remains immutable and its
face IDs belong to that reference mesh.

The three `inspect_subdivision_*` requests described in the guide require
`expected_revision` and return CPU-derived prospective reports. Publication uses
the configured recipe executor. The common solver preserves topology, fields,
patch boundaries and pins; target and motion limits apply to represented samples
and cage positions respectively. These finite sampled constraints are not analytic
limit-surface or continuous contour guarantees. Native recovery requires
`subdivision_surface_control_v1`.


### Directional, frame and view controls

Use [finite subdivision form controls](subdivision-form-controls.md) for source-normal,
authored-axis or tangential-plane motion, geometric triangle-frame fitting and
orthographic contour correspondences. `sample_subdivision_frames` reads the current
represented sample point, child triangle, geometric normal and oriented tangent;
supply named exactly-one-face samples and `expected_revision`. These CPU-derived
frames are revision scoped and are not shading normals or analytic derivatives.

Frame and view authored values remain f64 through selection and scalar-program
wrappers; solver settings and sample barycentric values remain f32. Directional
handles use f32 authored motion controls. Do not pre-round f64 view axes, origins,
polyline coordinates, frame directions or error bounds in a client. View points are
in model units, not pixels. Explicit correspondences do not automatically select
silhouette edges. `max_depth_displacement` audits every cage vertex and addressed
sample, independently of projected contour error.

Each operation has a prospective `inspect_subdivision_*` request. Inspect angular,
forbidden-motion and depth errors as applicable, then use revision-guarded private
previews and publication. Typed programs re-resolve every sample face and pin target;
all three operations require `subdivision_form_controls_v1` for native replay.
See runnable examples for [directional handles](examples/subdivision-directional-handles.jsonl),
[frame fitting](examples/subdivision-frame-fit.jsonl) and
[view fitting](examples/subdivision-view-contour-fit.jsonl).

### Joint constraints, brushes and rim gaps

Use [constrained subdivision modeling](constrained-subdivision-modeling.md) to solve
position/frame/multiple-view targets together, or to fair a patch while retaining
those targets within their explicit tolerances. Fairing must reduce the documented
finite subdivision bending measure; its weight cannot override the error bounds.

Quad-cage curve brushes take an authored local sample curve and a separate list of
influence samples. Scalar curve masks control the brush profile; they are not exact
cage pins. Paired contour spacing takes two explicitly matched connected sample
chains with positive gaps, and audits frozen midpoint/direction errors. Sampled gaps
are not continuous surface clearance. Both use separately resolved cage pins.

All four have revision-guarded prospective inspections and direct, named-selection,
Scalar-program and JSONL interfaces. Preserve authored f64 values and resolve every
sample face independently on regeneration. Native recovery requires
`subdivision_constrained_form_v1`; the feature guide contains runnable examples.

### Authored surface paths

Use [authored surface paths](authored-surface-paths.md) to build profile strips from
projected world-space controls without selecting a pre-existing edge graph. Node
indices refer to the authored recipe, not generated entity IDs. The source face
target still resolves and count-checks on every regeneration. Discover
`surface_profile_paths` for the supported chain or cycle-plus-branch layout,
perimeter sampling, section, radius and source-deviation bounds. Projected widths
and radii are chart distances; depth follows the represented source normal field.
The selected disk interior is remeshed, including the area inside a closed border;
consume named output roles instead of retaining interior references. Native
recovery requires `surface_profile_paths_v1`.

For additional shaping, discover `surface_profile_paths_finished` and read the
[finishing contract](authored-path-finishing.md). Its `base` contains the original
path controls; additional controls address recipe-local nodes and interior stations,
not generated IDs. The separate native capability is `authored_path_finishing_v1`.
Finishing controls have narrower topology and placement requirements than an
unmodified path. Check the feature guide before choosing a boundary outlet or
interior fill, and inspect the regenerated named roles after each parameter edit.

### Flexible quad connections

[Adaptive bridges and generated fills](flexible-quad-connections.md) retain existing
boundary vertices. Bridges support same-parity counts with a ratio at most 2:1;
`transition_starts` controls transition-sector placement in anchored coarse order.
Generated fills use three through five spoke lengths and an optional hard center;
boundary count must equal twice their sum. Use separate count-checked bridge targets
and consume the named center/pole roles after regeneration. Discover each operation
schema: both put geometric controls inside `params`. Native recovery requires
`flexible_quad_connections_v1`.

### Surface topology transitions

[Generated pole patches, shoulder strips and tangent junctions](surface-topology-transitions.md)
use `surface_topology_transitions_v1`. Discover each operation before selecting:
`generated_pole_patch` and `tangent_junction_patch` replace count-checked quad disks;
`controlled_shoulder_transition` consumes two separately count-checked boundary
loops. Omit `replace_faces` to bridge exposed loops; provide a nonempty,
count-checked annulus target to replace an existing strip atomically, including
when a rail lies on the sheet perimeter. Anchors determine traversal, while station,
row and cell indices address recipe-local topology. Preserve authored f64 controls
and consume regenerated `vertices.poles_3`, `vertices.poles_5`, numbered row or
tangent-guide outputs.
The junction boundary-angle audit measures represented triangles. The explicit
`allow_sheet_boundary` mode compares free-edge slope against the original selected
surface; shared edges still compare against their exterior neighbors. It does not
promise analytic continuity or automatically improve a chosen quality target.


### Profile junction cores and joining rows

Discover `profile_junction_patch` and `boundary_row_control` before constructing
requests; both require `full_profile_junctions_v1` for native recovery. The
[feature guide](full-profile-junctions.md) distinguishes the full selected profile
from the smaller core whose topology changes. A larger full-profile face target
does not increase the existing limits of row control or constrained fairing.

Joining rows use directions and physical boundary-to-control spacing at every
station of a connected span. Their station indices address oriented boundary
order from a geometric anchor. Resolve optional cage pins separately, and use the
returned `vertices.controls` as pins when composing existing fairing. Preserve
f64 authored values through programs. Row controls retain fields and topology;
warped results require explicit source quad diagonals. Boundary-angle and finite
surface-distance audits do not establish analytic continuity or a quality gain.

### Dimensional junctions and multiple blending rows

Discover `dimensional_profile_junction` and `boundary_blending_rows`; native usage
requires `dimensional_junction_modeling_v1`. The [feature guide](dimensional-junction-modeling.md)
states their supported topology and separates construction from quality acceptance.
The junction requires a complete even central fan, an interior collar and three
or four disjoint physical boundary sections. Width, signed depth, shoulder radius
and blend length affect interior geometry while incoming mouths stay exact.
These are target controls, not exact final dimensions where branch influences overlap.
Preserve authored f64 values; the coarse shaping and generated core each undergo
precision checks, followed by the composed source-to-result distance audit.
With both optional fields omitted, legacy straight-lip semantics still reject
mixed signed section heights. Curved mode supplies an immutable `background`
reference and nine contiguous physical `bands.spans` on every incoming section;
it requires `curved_dimensional_sections_v1`. Width then measures virtual sharp
wall corners at `spans[2][0]` and `spans[6][1]` before the physical circular
shoulder fillets. Preserve full bands, signed relief and fixed mouths; these are
sampled interior target dimensions, not guarantees of exact final sections after
branch blending or subdivision.

`background_normal` defaults to `hit_triangle`. Explicit
`area_weighted_geometric` derives oriented triangle-area vertex normals from the
unchanged represented reference independently of shading. Its entire authorized
reference chart must have no seams or nonzero creases and connected vertex fans,
including reference regions away from the nearest hit. Hit and feature ambiguity
still reject; do not rewrite reference shading or triangulation to bypass guards.
An explicit `background_mapping: "normal_offset"` opts into bounded inverse
normal-offset coordinates and requires the geometric policy, a background and
`dimensional_normal_charts_v1`. Its width uses baseline transverse coordinates in a frame fixed by the immutable
reference's total oriented triangle-area normal and first oriented boundary
edge. The source normal is only an orientation guard; there are no fallback
axes. Legacy `nearest` mapping is default and omitted. Solver residual, convergence,
authorized triangle coverage, distance and ambiguity can still reject.
The reference's projection search distance is separate from candidate motion and
source-distance bounds. A valid junction does not guarantee shell feasibility:
retain strict placement bounds and inspect downstream rejection diagnostics.
The retained frozen workflow has unresolved original-panel, angle-edit and shell
failures; new API support alone does not clear its quality or finishing gates.

Blending-row spacing is incremental physical distance at each depth and station.
Use `vertices.row_I_depth_D` or `vertices.controls` as count-checked pins for
downstream fairing. Depth indices start at zero; `vertices.row_I` aliases depth
zero. Resolve the row subdisk independently: the junction's 256-face bound does
not enlarge the row operation's 64-face/81-vertex bound. Recheck physical rows and
fields after composition, and retain the distinction between finite sampled
quality, valid construction and analytic continuity.


### Shared curve and profile recipes

Use [reusable curves and profiles](reusable-curves-profiles.md) when multiple
program consumers need the same authored centerline or section. Discover
`define_curve`, `define_profile`, `sweep_resources` and `append_profile_resource`;
these have program-action schemas but no direct or selection operation forms.
Definitions publish no mesh entities or output roles. References name earlier
steps in the same scope; body definitions cannot capture outer resources.
`inspect_program_curve` accepts a complete program and definition name, returning
CPU f64 samples without changing the document. Mesh consumers keep the existing
ordinary f32 geometry boundary. Native recovery requires `reusable_resources_v1`.


### Derived curves and construction consumers

[Curve-driven modeling](curve-driven-modeling.md) extends named resources with
`derive_curve` (trim, one side of a split, or reverse) and `define_closed_curve`.
Addresses are recipe-local span indices and f64 Scalar parameters. Split both
halves through two derived definitions; source definitions are immutable.
Closed sampling emits no duplicate endpoint. The inspector reports `closed` and
includes the closing chord in sampled length.

Discover `closed_sweep_resources`, `loft_resources` and the program edit
`curve_repeat_resource`; their independent schemas distinguish actions from edits.
These consumers retain the existing sample budgets and never silently downsample.
Closed sweep frames use averaged chord tangents with projected `initial_up` as
local Y; open cubic sweeps use cubic tangents with projected `up` as local X.
The direct `closed_curve_sweep` constructor takes an explicit sampled cyclic path.
Native recovery requires `curve_driven_modeling_v1`.


### Sampled path shaping

Use [sampled paths](path-shaping.md) for physical chord-distance edits, planar
offsets, exact endpoint joins, rounded corners and bending existing detailed meshes.
Discover `define_path`, `sample_curve_path`, `derive_path`, `join_paths`,
`sweep_path_resources`, `path_repeat_resource` and `path_deform_resource`.
`inspect_program_path` reads f64 stations, sampled length and distance samples
without publishing geometry. Consumers have their own smaller station budgets;
no implicit resampling occurs. Use complete count-checked face components and a
frozen source longitudinal domain for deformation. Inspect incoming tangents,
sweep averaged ring tangents and deformation outgoing segment frames are distinct
contracts. Native recovery requires `path_shaping_v1`.


### Rail-guided surfaces

Use [rail-guided surfaces](rail-guided-surfaces.md) for explicit corner-preserving
profile correspondence, physical-distance path lofts, two-rail sheets and open
section sweeps. Discover each direct operation or named-resource action before
authoring: profile seam offsets apply after winding normalization; two-rail
section X is a width fraction, while open-sweep section X is physical distance.
`inspect_program_profile` and `inspect_program_open_section` read f64 resources
without publication. Native recovery requires `rail_guided_surfaces_v1`.


If the guide already exists as a mesh boundary, use `edge_path_sweep`. A program
can select the rim through `boundary_edges` on a named face and retain a seam and
direction through singleton vertex targets. Editing the face rebuilds the trim
along its new boundary. [Ordering, controls and hatch example](edge-path-sweep.md)

For a symmetric part modeled as one half, select the complete component and its
single boundary loop. `mirror_weld` reuses the seam IDs, reverses copied face
winding, and exposes the mirrored faces for subsequent edits. [Exact plane controls and closed housing example](mirror-weld.md)

For a planar housing mouth with ports, use `cap_boundary_region`: one outer
edge target and an ordered list of separately named, count-checked hole targets.
It creates one holed polygon, retaining every rim coordinate and source field.
[Two-port fixture, UV policy and recovery](cap-boundary-region.md)

To join two already published open rims, use `stitch_boundary_loops` with a
fixed primary rim, a separate moving rim, singleton semantic starts and an
authored f64 displacement bound. It reuses the primary topology and preserves
source corner fields. [Fine-collar fixture and exact pairing](stitch-boundary-loops.md)

For a closed attributed triangle/quad component, use selected ordinary
`plane_trim` with an authored f64 plane and explicit binary32 rounding-error bound.
It preserves uncut records and interpolates clipped physical-triangle fields;
[the supported domain, names and through-port fixture](plane-trim.md) define its
strict contact and conversion rejections.

### Connected surface modeling

Use [connected surface modeling](connected-surface-modeling.md) for opt-in quad
rail/open sheets, declared variable open-section rows and welded open boundary
chains. Discover `variable_open_sweep`, `variable_open_sweep_resources` and
`attached_chain_loft` independently. Variable sweeps place only declared rows
with outgoing knot frames; there is no implicit path-knot resampling. Chain lofts
reuse exact endpoint vertices, linearly interpolate authored guides, and resolve
a separate count-checked second edge target on regeneration. New operations and
quad output require `connected_surface_modeling_v1`; legacy triangle defaults
retain their existing serialized form. Preserve authored f64 values and consume
named boundary roles. Shell feasibility and frozen canopy workflow acceptance
remain separate from these bounded API contracts.

Use [extrude_perforated_region](extrude-perforated-region.md) to raise a curved
annular patch around existing openings. Supply each named inner rim as a separate
exact-count Edge Target; selected edits require `expected_count` on every named
rim selection. The retained cap keeps its fields and face IDs. The operation
reuses the existing represented f32 curved-frame controls and rejects folded
projections and intended or published contacts.

Use [parting_cut](parting-cut.md) to discard a physical-width strip and retain
both capped ordinary halves in their original coordinates. Its authored f64 plane,
joint conversion/kerf guard and two-sided source ancestry differ from composing
independent single-side trims. Count-check descendants after a named face or edge
fans out; generated caps do not inherit old surface names.

Use [shell_holed_sheet](shell-holed-sheet.md) for complete open sheets with
logical named apertures and profiled inward rims. It reuses the existing f32
shell parameters, retains front/back hole storage and exposes verified named
port walls. Existing `shell_finish` retains its original source domain. Use
`hole_rims.NAME` for declared ports and `other_rims` for all remaining boundaries;
intended and published contact checks both apply.

## Production geometry checks

Use `describe_command` for `verify_export` (exported f64 OBJ diagnostics) and
`measure_geometry` (identity/revision-guarded ordinary-document gates). The
[verification boundary](rust-geometry-checks.md) documents the CPU-only standalone
entry point and Python transport. Production acceptance uses Rust; the frozen
Python implementations under `scripts/oracles/python_export_checks` are test
oracles only. Python still authors intent and coordinates files.
