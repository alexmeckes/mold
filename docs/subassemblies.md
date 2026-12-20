# Reusable subassemblies

An ordinary [local-part asset](local-parts.md) can retain a named group of instance
and pattern prototypes, then place that group repeatedly. All copies share the
same part documents and programs. A shared parameter edit updates their source
geometry once and regenerates their dependent placements atomically. Groups add
rigid hierarchy; they do not merge geometry or create separate modeling documents.
Optimization remains paused.

## Definitions and placement

Discover `asset_apply`, `asset_preview`, `asset_inspect_subassemblies`,
`asset_assemble` and `asset_export_glb` with `describe_command`; `schema` contains
the complete nested shapes. Group commands belong inside `asset_apply.commands`:

| Command | Replaces |
| --- | --- |
| `set_groups` | Named definitions containing `name`, authored f64 `origin`, local `sockets`, `members` and explicit conversion `tolerance`. |
| `set_group_instances` | Top-level copies with `name`, source `group` and `placement`. |
| `set_group_patterns` | Linear, grid or radial group-copy patterns with `name`, source `group`, `base_frame`, expression controls and explicit `tolerance`. |

A group member has `kind:instance` and an instance prototype `name`,
`kind:pattern` and an existing part-pattern `name`, or `kind:group_instance` and
an embedded group `instance`. A part pattern is consumed as a whole. Consumed
prototypes remain editable definitions and are omitted from root placement;
including them in a group does not leave an extra visible copy at the root.
Separate groups may reuse the same prototypes.

A group's `origin` is expressed in the prototype coordinate system. Resolution
maps member frames and authored group sockets through its inverse to obtain
coordinates relative to that origin, then applies each placed group frame.
Source meshes remain in part coordinates. The origin is a full proper rigid
frame, so it can establish both the group's pivot and axes. Nested groups retain
their own origin and placement.

Group placements use `kind:frame` with an authored f64 `frame`, or `kind:snap`
with `target_instance`, `target_socket` and `source_socket`, plus an optional
proper rigid f64 `offset` (identity when omitted). The resolved frame composes
target frame, target socket, offset and inverse source socket in that order.
Group sockets provide explicit attachment frames. Snap targets must be earlier
visible siblings in the same scope. Hidden prototypes and cross-scope snap
references reject. There is no inferred geometric mating, cross-part welding or
clearance guarantee.

Group patterns use the same bounded expression vocabulary and shared asset
parameters as [part patterns](asset-patterns.md). Supported kinds are `linear`
(`count`, `spacing`), `grid` (`counts`, `spacing`) and `radial` (`count`, `pivot`,
`axis`, `angle_step`). Optional common `translation` and pivoted `rotation`
controls apply to every copy from the immutable `base_frame`. Counts must evaluate
to exact integers in 0..1024; fractional values reject. Zero-copy patterns and
empty authoring states can be staged, inspected, previewed and saved. Assembly
resolution and GLB export require at least one visible leaf. A group can contain existing closed
curve or surface part patterns without changing their independent contracts.
Per-copy source geometry overrides and per-group parameter namespaces are outside
this interface.

Authored group arithmetic and hierarchy composition use f64 before converting
resolved ordinary leaf frames with the explicit absolute per-component tolerance.
Frames require finite translations and proper orthonormal rotations. Radial axes
must already be unit length; conversion range and nonzero-underflow guards remain.
The conversion tolerance does not certify world-space surface distance after
transforming ordinary f32 mesh coordinates. Existing part geometry, parameter,
pattern and expression-resource bounds continue to apply.

Limits are 128 group definitions, 128 group patterns, 1,024 members per group,
128 sockets per group, 1,024 root placements, 1,024 final leaves, eight nested
groups and 9,216 hierarchy nodes. Group-pattern expressions share the existing
4,096-node and depth-32 budget with other asset expressions. Names retain the
local-asset limit of 1–128 UTF-8 bytes without control characters. Each batch
permits at most one command of each group replacement kind.

## Small reference session

From the workspace root, this complete session creates one box program, groups a
prototype around an origin at X=1, and places two copies at X=10 and X=14. Their
source mesh stays centered at zero. A width edit changes the shared source and
both placed copies.

```sh
target/release/mesh-cli run --reference <<'JSONL'
{"command":"asset_begin","expected_revision":0}
{"command":"asset_apply","expected_revision":0,"request_id":"group-source","commands":[{"command":"define_part","name":"box","program":{"version":1,"parameters":{"width":{"value":1.0,"min":0.5,"max":3.0}},"steps":[{"name":"body","action":{"kind":"box","size":[{"parameter":"width"},1.0,1.0]}}]}},{"command":"set_instances","instances":[{"name":"prototype","part":"box","placement":{"kind":"frame","frame":{"translation":[1.0,0.0,0.0],"rotation":[[1.0,0.0,0.0],[0.0,1.0,0.0],[0.0,0.0,1.0]]}}}]},{"command":"set_groups","groups":[{"name":"module","origin":{"translation":[1.0,0.0,0.0],"rotation":[[1.0,0.0,0.0],[0.0,1.0,0.0],[0.0,0.0,1.0]]},"sockets":{},"members":[{"kind":"instance","name":"prototype"}],"tolerance":0.000001}]},{"command":"set_group_patterns","patterns":[{"name":"copies","group":"module","base_frame":{"translation":[10.0,0.0,0.0],"rotation":[[1.0,0.0,0.0],[0.0,1.0,0.0],[0.0,0.0,1.0]]},"pattern":{"kind":"linear","count":{"kind":"literal","value":2.0},"spacing":[{"kind":"literal","value":4.0},{"kind":"literal","value":0.0},{"kind":"literal","value":0.0}]},"tolerance":0.000001}]}]}
{"command":"asset_inspect_subassemblies","expected_revision":1}
{"command":"asset_preview","expected_revision":1,"commands":[{"command":"edit_part","part":"box","commands":[{"command":"set_parameters","values":{"width":2.0}}]}]}
{"command":"asset_apply","expected_revision":1,"request_id":"resize-source","commands":[{"command":"edit_part","part":"box","commands":[{"command":"set_parameters","values":{"width":2.0}}]}]}
{"command":"asset_assemble"}
JSONL
```

`--reference` explicitly chooses CPU recipe execution. Omitting it uses the
configured GPU executor for ordinary part construction. Dependency evaluation,
hierarchy resolution, validation and export are CPU work.

## Inspection, preview and recovery

`asset_inspect` retains authored `groups`, `group_instances` and `group_patterns`
alongside part programs and prototype instances. Its `instances` describe part
prototypes; they are not a list of all visible grouped copies. Use
`asset_inspect_subassemblies` with the current `expected_revision` for resolved
hierarchy, sockets and structured leaf paths. The report declares `entity_scope`,
`coordinate_space` and `dependency_graph`. `part_sources` maps each part name to
its source `document_id` and `revision`. These describe the report's published or
candidate snapshot; a private preview leaves the published source fields unchanged.
Inspect definitions and dependency information instead of reconstructing them
from flattened names.

`asset_assemble.assembly` is the flat resolved leaf assembly used for clearance;
its additional `hierarchy` retains the group nodes and their parent relationships.
Each node has a `path` array of tagged `named` or `pattern_member` segments;
pattern members include the pattern name and integer index vector. Preserve these
segments directly instead of parsing joined strings. A leaf node's `instance`
field maps its structured path to the flattened instance name accepted by
`asset_inspect_clearance`. Generated flattened names are diagnostic labels, not
stable hierarchy addresses. A leaf path identifies its hierarchy location, while
its source part identity and revision scope geometry IDs.
Changing a name, parent or pattern index can change the corresponding path.
After any revision change, inspect again and re-resolve count-checked source
geometry targets. Preserve lossless u64 IDs in clients.

`asset_preview` executes the same candidate commands and reports source and
resolved placement changes, with candidate hierarchy under
`changes.subassemblies`, including explicit candidate scope and source identities.
`changes.moved_paths`, `added_paths` and `removed_paths` contain structured leaf
paths. Movement compares only surviving equal paths whose world frame or source
part changes; additions and removals are separate. Use these paths to compare
corresponding copies. The older `moved_instances`, `added_instances` and
`removed_instances` contain opaque diagnostic names that can be reassigned when
pattern counts change.

Check `valid`: a successful response envelope can contain a rejected candidate.
Candidate hierarchy, frames, paths and entity IDs are unpublished diagnostics; they cannot stand in for current published
references. A preview leaves asset/part revisions, history and request records
unchanged and supplies no commit token. Apply the commands with a current revision
and a request ID to execute and publish them. Cycles, missing members, invalid
sockets, resource excesses and failed source geometry reject the entire batch.

`asset_save` stores group definitions, sockets, shared sources, patterns and
history in the native asset. Retained group state or commands require
`asset_subassemblies_v1`, including undone states. Older local-part checkpoints
remain readable. Recovery validates the full candidate before replacing live
state. Undo/redo and identical-request replay retain the existing asset semantics.

`asset_export_glb` retains group nodes and local transforms, emits one mesh per
source part and reuses it across every leaf. Source mesh coordinates are not
baked into group placements. Sockets remain named nodes. The flat assembly and
hierarchy describe the same placed leaves; overlapping copies remain permitted.

The [three-hatch wall fixture](examples/subassemblies/README.md) checks a
multi-part hatch with a closed clip pattern, shared resize, group movement,
preview isolation, nesting, native recovery and decoded GLB hierarchy. Its acceptance is limited to
the recorded fixture and executor; API support alone makes no performance or
cross-backend claim.

Run its driver into a fresh ignored directory:

```sh
python3 scripts/verify_subassemblies.py --out artifacts/local/my-subassemblies
```

The retained reference acceptance (`artifacts/subassemblies/README.md`, archived) records
focused tests, the three-hatch workflow, exact source/geometry checks and limitations.

Placement-only batches can reuse current-document preparation and regenerate affected
root subtrees; see [incremental placement](incremental-placement.md) for cache
lifetime, cold-call costs and measured scope. Request and native formats are unchanged.
