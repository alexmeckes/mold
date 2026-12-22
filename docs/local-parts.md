# Local parts and persistent assemblies

`asset_*` sessions own named **ordinary mesh documents in independent local
coordinates**. Parts can occupy the same source coordinates and use the same
numeric entity IDs without sharing topology or an intersection-validation domain.
Each part retains its own program, selections, outputs and document history.
Instances place and reuse those sources; no temporary staging offsets are needed.

This is a separate authoring mode. Begin in a fresh ordinary session with no
geometry, history or pending previews. An active precise document cannot enter
asset mode. While an asset is active, use `asset_*` commands; ordinary and precise
session routes reject. Discovery remains available. Precise parts and cross-part
welding/Booleans are outside this interface.

## Discover and create

Run `describe_command` for each `asset_*` envelope; `schema` includes the complete
typed request and nested command shapes. Active `capabilities` reports asset
scope and nests the ordinary part catalog under `ordinary_part_capabilities`.
`describe_operation` describes ordinary geometry inside a part; it does not make
ordinary top-level requests valid in the asset session.

The [small example](examples/local-parts.jsonl) creates two local parts and
overlapping instances, resolves a named face role and edits one part's parameter:

```sh
target/release/mesh-cli run --reference < docs/examples/local-parts.jsonl
```

`--reference` explicitly uses CPU construction. Without it, ordinary part recipes
use the configured GPU executor and fail if no compatible adapter is available.
Topology planning and publication validation remain CPU work. Assembly resolution,
native recovery and GLB conversion are CPU utilities.

## Atomic edits and addressing

`asset_apply` takes an asset `expected_revision`, a stable `request_id`, and a
nonempty list of these commands:

| Command | Behavior |
| --- | --- |
| `define_part` | Creates a named local document from an ordinary `program`, with optional local `sockets`. Duplicate names reject. |
| `edit_part` | Applies ordinary document `commands` to the named part. Existing program/bake, target, attribute and geometry rules still apply. |
| `remove_part` | Removes a part; any remaining instance dependency must be removed in the same batch. |
| `set_instances` | Replaces authored instances. Frames and snap dependencies are validated after the entire batch. |
| `set_patterns` | Replaces retained linear/grid/radial/path/surface [instance patterns](asset-patterns.md); generated instances share their source parts. |
| `set_surface_sockets` | Replaces explicit [geometry-derived local socket definitions](surface-asset-attachments.md); sockets regenerate from each part's selected surface. |
| `set_parametric` | Installs explicit shared controls, derived expressions and bindings; see [parametric assets](parametric-assets.md). |
| `set_asset_parameters` | Updates shared controls and their dependent part parameters, instance translations and sockets atomically. |

Each batch permits at most one modifying command per named part. Put multiple
ordinary edits inside one `edit_part.commands` list. A failure publishes none of
the part or placement changes. Successful batches advance the asset revision
once; unchanged part documents retain their geometry, IDs and revisions and do
not regenerate. Every instance of an edited part sees the new source.

To couple a wall-height edit and a cornice placement, either submit the wall's
`set_parameters` edit and the updated instance list in one asset batch, or retain
explicit [shared parameter bindings](parametric-assets.md). Bound translations
and sockets follow their expressions; unbound socket frames remain authored local
values. Geometry-derived relationships require explicit
[surface attachment definitions](surface-asset-attachments.md).

`asset_inspect` exposes part names, document identities/revisions, geometry counts,
program definitions/parameters, selections, named outputs, components, sockets,
instances and undo/redo availability. `asset_get_mesh` takes a `part` and returns
its local mesh and physical triangulation. `asset_resolve_target` takes `part`,
`target` and the current asset revision; its result includes both asset scope and
the ordinary part's revision-qualified resolution.

Both `asset_load` and `asset_inspect` accept `detail:"compact"`.
Omitting detail or explicitly requesting `"full"` retains the complete existing
response. Compact returns the same bounded shape on both commands: asset identity,
revision, undo/redo, geometry/backend, counts for parts, stored expanded instances,
patterns, groups, group instances and group patterns, plus a map of all part names
to document identity/revision and vertex/edge/face counts. An active part program
adds only `program:{step_count,parameter_count}`; that key is omitted without a
program. Parameters, arrays, frames, graphs, selections and mesh data are excluded.
To read one source, call `asset_inspect_part_program` with the published
`expected_asset_id`, `expected_revision` and part name. Its compact default
returns that part's parameter values and bounds, ordered step names and resource
kinds. Use `detail:"full"` for the complete authored program. The nested
`source` carries the part document identity and revision. Its `program` is
null for a baked part. Prepared edits become visible after commit.

`instance_count` matches the full response's stored expanded `instances` list;
group counts remain separate and do not claim a flattened hierarchy leaf count.
Compact reads the validated stored snapshot directly without evaluating geometry
or expressions. Load still performs all native validation and the same scope and
stale-revision checks before replacement. `asset_begin`, undo and redo retain
their original full responses.

Always identify the part explicitly. Entity IDs are lossless u64 values scoped to
that part document and revision; the same number in another part is unrelated.
Resolve count-checked semantic targets again after edits. Part failures include
`asset_part_failed`, the part name and the nested existing diagnostic.

## Placement and persistence

An instance names a source `part` and uses the existing rigid `frame` or `snap`
placement. Rotations are proper row-major orthonormal matrices; translations are
ordinary f32 values. Parts have zero source pivots. Snap targets must be earlier
instances and refer to existing local sockets; forward references and cycles
reject. Instances may overlap. Placement does not weld surfaces or certify
inter-part clearance automatically. Use `asset_inspect_clearance` for explicit
revision-scoped pair checks; see [patterns and clearance](asset-patterns.md).

`asset_assemble` returns the resolved parts and instances. `asset_export_glb`
exports them with ordinary GLB material options, retaining one mesh per source
part and reusing it across instance nodes. It does not bake placements into the
source mesh. The export's global pivot must remain zero.

`asset_save` writes **one native asset file** containing every part document,
program, socket, instance definition, asset history and request ledger.
`asset_save_compact` takes the same `{path}` request and saves that complete native
envelope without indentation. It preserves the payload checksum, capabilities,
undo/redo and replay; ordinary `asset_load` reads either encoding. `asset_save`
keeps its original pretty bytes. Both use atomic checkpoint writes and the same
64 MiB bound on the actual outer encoding; embedded ordinary document validation
and encoded-size guards remain unchanged. This changes file encoding, separately
from `detail:"compact"` status responses, and never discards history or changes the
live asset. Discover either command with `describe_command`.
`asset_load` validates a complete candidate before replacing the current asset;
its `expected_revision` guards the currently active asset, or the empty ordinary
session when entering from a fresh process. There is no separate manifest to
restore. Failed loads leave published state unchanged.

The separate `mesh_local_parts` native format has schema 1. Ordinary assets require
`local_parts_v1`; retained parametric definitions or commands additionally require
`parametric_local_parts_v1`, including historical states. Retained instance patterns
or pivoted rotation bindings additionally require `asset_patterns_v1`. Retained
curve/path patterns additionally require `curve_asset_patterns_v1`; retained
surface patterns or geometry-derived socket definitions additionally require
`surface_asset_attachments_v1`. Closed-loop patterns require
`closed_asset_patterns_v1`, and [subassembly groups](subassemblies.md) require
`asset_subassemblies_v1`, including undone state and commands. Older local-parts files
remain readable. Embedded ordinary documents keep their existing capability
contract. Native recovery verifies typed commands against retained operation plans
and actual executor outputs, preserving recorded arithmetic without running the
historical GPU again. It rejects mismatched recipes, receipts, dependencies and
incoherent history. Files are bounded to 64 MiB and written by a same-directory
temporary file, flush/sync and rename.

`asset_undo` and `asset_redo` restore a complete asset snapshot and advance the
asset revision. Known identical request IDs replay their retained receipt before
the stale-revision guard, without executing again or changing current state;
different commands under the same ID reject. The response envelope carries the
current asset revision even when its receipt describes an older commit. New
requests require the current revision. `asset_preview` privately executes and
validates the same nested commands and reports changes or diagnostics without
publishing. Applying those commands executes them again. For edits that need
review before publication, use a [prepared edit](#prepare-and-commit-an-edit).

Limits are 128 parts, 128 sockets per part, 1,024 instances, 128 outer commands
per batch, 128 undo entries and 1,024 successful request records, including
abandoned branches. Request/part names must occupy 1–128 UTF-8 bytes and contain
no control characters. Empty and part-only authoring states can be
saved; assembly resolution/export requires nonempty parts and instances. Existing
part geometry, program and precision limits remain in force.

## Prepare and commit an edit

Use `asset_prepare` when a client needs to inspect the geometry it will publish.
This example assumes a local-parts asset at revision 1 with a bound `width`
parameter. Send the first line, inspect `result.preview`, then substitute the
returned `result.token` string in the second line.

```jsonl
{"command":"asset_prepare","expected_revision":1,"commands":[{"command":"set_asset_parameters","values":{"width":2.7}}]}
{"command":"asset_commit","token":"<returned token>","request_id":"live-width"}
```

Prepare runs the same geometry and validation policies as apply. Success returns
the preview report and retains the candidate privately. An invalid prepare returns
a protocol error with a diagnostic. Inspect and save still
read the published revision. Commit takes a fresh request ID and publishes that
exact candidate, including recorded recipe outputs, in one history entry.
To abandon it, send `{"command":"asset_discard","token":"<returned token>"}`.

Each session holds one pending asset candidate. Commit or discard it before
preparing another. An intervening apply, undo or redo that advances the revision
makes the pending candidate stale. Discard the stale token and prepare again at
the current revision. A failed commit leaves the pending candidate available
for discard or a corrected request.

If a commit response is lost, retry with the same token and request ID in the
same live asset session. The response contains the original receipt and revision,
even after later commits. Query `asset_inspect` for the current revision.
A successful load or a new session requires fresh tokens. Native checkpoints
retain the published request ledger and geometry, while pending candidates and
token mappings live only in memory.

## Building and creature workflows

[Frozen fixtures and driver](examples/local-parts/README.md) rebuild the earlier
building module and creature head without source staging. The building uses
13 local parts, a wall-only parameter regeneration and a cornice instance update.
The head uses one local head document and one eye document referenced by two
instances. Original dimensions and final placements remain fixed; comparisons
separate removal of old staging roundoff from intended geometry changes.

Run focused acceptance into a fresh directory:

```sh
python3 scripts/verify_local_parts.py --out artifacts/local/my-local-parts
```

The driver checks physical dimensions, openings, pins, symmetry, source isolation,
retained geometry comparisons, GLB structure and one native reopen per asset.
Use `--asset organic --gpu` for the representative actual-GPU path. Optimization
remains paused; these workflows make no performance claim.

## Recorded acceptance

The local-parts report and gallery (`artifacts/local-parts/README.md`, archived) retain
14 passing focused Rust tests, the executed example, and both asset workflows.
The creature passes on CPU reference and Apple M5 Pro / Metal with exact final
source meshes and byte-identical GLB output. Building authored dimensions,
isolated height edits and native recovery pass. Its comparison to the old staged
artifact still fails the original `1e-5` gate: two old window rails already missed
the authored endpoints at that scale. New authored endpoint error is at most
`1.0579824438750052e-7`; no targets or bounds were changed to pass.

The default driver retains the strict comparison assertion. Explicit
`--record-comparison-differences` continues independent authored checks and reports
`authored_geometry_pass_comparison_difference`, not full acceptance. No full
workspace suite or performance run was performed for this addition.
