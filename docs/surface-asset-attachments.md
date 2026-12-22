# Surface-driven asset instances and sockets

[Local assets](local-parts.md) can retain rigid instance placements and local
sockets derived from explicit selected surfaces. A `surface` pattern places one
reused source part at each authored sample's projected hit. `set_surface_sockets`
derives named sockets from a part's own geometry for existing assembly snaps.
Geometry and placement changes publish together through one atomic `asset_apply`
batch. Optimization remains paused.

Discover `asset_apply`, `asset_preview`, `asset_inspect_surface_pattern` and
`asset_inspect_surface_sockets` through `describe_command`. The complete typed
bundle is available through `schema`. These are ordinary local-asset commands;
precise documents and feature stacks remain separate interfaces.

## Surface patterns

`set_patterns` replaces the full retained [pattern list](asset-patterns.md). Each
surface pattern keeps the common `name`, instanced `part`, immutable `base_frame`,
optional common `rotation`/`translation`, and explicit conversion `tolerance`.
Its `pattern` object has these fields:

| Field | Meaning |
| --- | --- |
| `kind` | `"surface"` |
| `target` | `{part, target, frame}`; an explicit source part, count-checked face `program::Target`, and ordinary rigid frame defaulting to identity |
| `samples` | 1..16 finite authored f64 origins in target-part local coordinates |
| `projection` | `{kind:"nearest"}` or `{kind:"directional", direction:[f32;3]}` |
| `max_distance` | Finite f32 distance in `(0,1000000]` |
| `normal_policy` | `"hit_triangle"`, `"interpolated_smooth"` or `"logical_face"` |
| `ambiguity` | `"reject"` or `"canonical"` |
| `anchor` | Finite f64 source anchor |
| `source_forward`, `source_up` | Finite f64 source alignment directions |
| `target_forward` | Finite f64 tangent guide in target-part local coordinates |
| `normal_offset`, `roll` | Asset expressions for signed normal distance and radians |

Resolve targets semantically by named outputs or selections with explicit count
bounds. The target resolves again after all candidate part edits, including new
part definitions in the same batch. Missing parts, empty or wrong-kind targets,
count mismatches and projection failures reject atomically. Each selected target
must triangulate to 1..2048 physical triangles. The selected surface preserves
source face and vertex identities and its represented geometry and attributes;
projection and shading context use that explicit face domain.

Projection runs in target-part local coordinates. Nearest queries find a closest
represented point; directional queries follow the supplied local ray direction.
Origins remain f64, while directional controls and `max_distance` use the existing
f32 projection types. A miss within the supplied distance always rejects; there
is no keep-unplaced member. The normal policy chooses physical hit-triangle or
crease-aware interpolated shading normals. Existing feature ambiguity rules still
apply: samples near triangle features compare incident normals, and `reject`
rejects ambiguous normals while `canonical` uses the deterministic incident
normal choice. Neither policy supplies an analytic surface normal.

`target.frame` maps the final target-local attachment into assembly coordinates.
It is explicit and independent of all instances of the target part. Moving or
snapping an instance of that part does not move the surface pattern; author its
target frame separately. Generated names are `NAME[0]`, `NAME[1]`, and so on in
the sample list's order. Structured `pattern_membership` exposes those indices.
Direct bindings to generated instance names reject.

## Alignment and arithmetic

The source up axis aligns with the selected normal. Source forward is projected
perpendicular to source up; `target_forward` is projected into the hit's tangent
plane. Finite directions are normalized, and collapsed or parallel alignment
directions reject under the existing `1e-12` length guard. Signed `normal_offset`
moves the anchor along the selected oriented unit normal. Positive roll rotates
forward toward `cross(normal,forward)`: with normal `+Z` and forward `+X`, a
positive quarter-turn points forward toward `+Y`. This is rotation about the
surface normal, distinct from [path-pattern roll](curve-asset-patterns.md).

The local alignment maps `anchor` to `contact.point + normal_offset*normal`.
The immutable common base adjustment composes after that alignment. If alignment
is `(t,R)`, evaluated base is `(tb,Rb)` and `target.frame` is `(tt,Rt)`, final
components are `(tt + Rt*(t + R*tb), Rt*R*Rb)`. Optional common rotation evaluates
from the retained base, and optional common translation then replaces its
translation. A nonidentity base can move the final anchor away from the offset
contact point.

Authored sample origins, expressions, source directions, projection geometry,
normal offset, roll and composition retain f64 arithmetic. Final components
undergo one checked conversion to an ordinary f32 rigid frame under the explicit
finite nonnegative absolute per-component `tolerance`. Base and target frames are
already ordinary represented frames. Existing finite/range, nonzero-underflow,
proper-rotation and placed-geometry guards remain. A conversion tolerance does
not certify continuous contact or downstream engine arithmetic.

## Geometry-derived local sockets

For a socket on a polygonal end cap, choose `normal_policy: "logical_face"`
to align its axis with the area-weighted normal of the complete represented
face. This uses the outer ring and the oriented hole boundaries. The hit point
and barycentric coordinates still describe the triangle actually intersected.
The contact's `normal_face` identifies the polygon used for alignment. On a
flat cap this keeps a ferrule's direction stable across the triangles used to
draw the cap. The [mounted cable workflow](../scripts/review_mounted_cable.py)
measures the seat position, axis and cable-to-ferrule clearance after a mount moves.

`set_surface_sockets` replaces all retained surface-socket definitions. Each
definition has `part`, socket `name`, count-checked face `target`, one f64 `sample`,
`projection`, f32 `max_distance`, `normal_policy`, `ambiguity`, f64 `forward`,
expression `normal_offset`/`roll`, and explicit `tolerance`.

The target is geometry of that same named part, not an assembly instance. Sample,
normal and forward use part-local coordinates. Local `+Z` aligns with the
selected normal and local `+X` follows projected forward plus roll. The socket
origin is the normal-offset contact point. Derived sockets become ordinary local
socket frames and support existing `snap` placement without an additional
geometry-derived placement envelope.

Definitions must have distinct `(part,name)` pairs. They cannot overwrite authored
sockets or compete with a `socket_translation` binding. Old evaluated derived
sockets are cleared before candidate edits and regenerated after geometry edits.
Replacing definitions with an empty list removes their evaluated sockets; any
remaining snap dependency on a removed socket rejects the whole batch. Remaining
authored sockets retain their definitions. One `set_surface_sockets` command is
permitted per batch, with at most 128 definitions total and 128 authored plus
derived sockets per part.

## Complete reference example

Run these requests in a fresh `target/release/mesh-cli run --reference` session.
The box target's top is local `Z=1`. The explicit target frame places one stud at
assembly `(10.5,0.25,1.25)`, independently of the host instance at `X=30`.
The local derived socket is `(0.2,0.1,1.1)`; its snapped copy follows the host.

```jsonl
{"command":"asset_begin","expected_revision":0}
{"command":"asset_apply","expected_revision":0,"request_id":"surface-attachments","commands":[{"command":"define_part","name":"host","program":{"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[4,4,2]}}]}},{"command":"define_part","name":"unit","program":{"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[0.2,0.2,0.2]}}]},"sockets":{"base":{"translation":[0,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]}}},{"command":"set_patterns","patterns":[{"name":"studs","part":"unit","base_frame":{"translation":[0,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]},"tolerance":1e-05,"pattern":{"kind":"surface","target":{"part":"host","target":{"source":{"kind":"output","step":"body","role":"faces"},"entity_kind":"face","min_count":6,"max_count":6},"frame":{"translation":[10,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]}},"samples":[[0.5,0.25,3]],"projection":{"kind":"directional","direction":[0,0,-1]},"max_distance":10,"normal_policy":"hit_triangle","ambiguity":"reject","anchor":[0,0,0],"source_forward":[1,0,0],"source_up":[0,0,1],"target_forward":[1,0,0],"normal_offset":{"kind":"literal","value":0.25},"roll":{"kind":"literal","value":0}}}]},{"command":"set_surface_sockets","sockets":[{"part":"host","name":"mount","target":{"source":{"kind":"output","step":"body","role":"faces"},"entity_kind":"face","min_count":6,"max_count":6},"sample":[0.2,0.1,3],"projection":{"kind":"directional","direction":[0,0,-1]},"max_distance":10,"normal_policy":"hit_triangle","ambiguity":"reject","forward":[1,0,0],"normal_offset":{"kind":"literal","value":0.1},"roll":{"kind":"literal","value":0},"tolerance":1e-05}]},{"command":"set_instances","instances":[{"name":"host_instance","part":"host","placement":{"kind":"frame","frame":{"translation":[30,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]}}},{"name":"snapped","part":"unit","placement":{"kind":"snap","target_instance":"host_instance","target_socket":"mount","source_socket":"base"}}]}]}
{"command":"asset_inspect_surface_pattern","expected_revision":1,"pattern":"studs"}
{"command":"asset_inspect_surface_sockets","expected_revision":1}
```

## Inspection and witness scope

`asset_inspect_surface_pattern` requires `expected_revision` and `pattern`.
`asset_inspect_surface_sockets` requires `expected_revision`. Both return complete
reports directly inside JSONL `result`, execute as read-only CPU diagnostics,
and reject stale requests without returning witnesses. This remains true when
part construction uses a GPU executor.

Pattern reports contain `entity_scope: "published_asset"`, asset identity and
revision, pattern name and target definition, `source_document_id` and
`source_revision` for the target, and `instance_part`, `instance_document_id` and
`instance_revision` for the reused geometry. Each sample gives its `index`,
generated `instance`, authored `origin`, `contact` and final `frame`.
Report/sample `coordinate_space` is `"target_part_local"` for origins and contact
geometry; sample `frame_space` is `"asset"`.

The socket aggregate contains asset identity/revision, published scope and
`sockets`. Each socket inspection retains its definition, target source document
identity/revision, contact and frame, with published `entity_scope`,
`coordinate_space: "target_part_local"` and `frame_space: "part_local"`.

Contacts include the actual hit face, point and barycentric coordinates, chosen
normal face and normal, triangle indices and feature ambiguity diagnostics.
`contact.face`, `normal_face` and feature vertex IDs retain source document scope.
`triangle` and `normal_triangle` index the **selected target's triangulation**,
not the full source mesh triangulation. Explicit `contact_vertices` and
`normal_vertices` triples identify the hit and chosen-normal triangles in source
vertex IDs; the hit triple order matches the contact barycentric weights. Preserve all u64 IDs losslessly and pair them with the source part
document identity/revision and current asset identity/revision. Re-resolve after
edits; witness IDs do not become persistent attachment identities.

`asset_inspect` additionally exposes `surface_patterns`, evaluated
`surface_sockets`, retained `surface_socket_definitions` and each part's resolved
socket frames. `asset_preview.changes` includes candidate `surface_patterns` and
`surface_sockets` alongside affected parts, moved members, membership changes and
changed sockets. Candidate reports and each candidate socket inspection carry
`entity_scope: "unpublished_asset_candidate"`. They describe discarded private
state; their witness IDs and candidate part revisions must not be presented as
current published references.

Preview validates the full candidate through the configured ordinary executor,
leaves published geometry, placements, history and request ledger unchanged, and
returns no commit token. Invalid or stale previews return `valid:false`, no
changes and a diagnostic. Submit the same commands with a current revision and
request ID through `asset_apply` to publish atomically.

## Bounds, recovery and clearance

Surface patterns share the existing limits of 128 patterns, 1,024 authored plus
generated instances, and 4,096 expression nodes at depth at most 32. Socket
expressions use the same shared expression budget. Part, command, name and native
file bounds remain those of [local assets](local-parts.md).

Native state retains target definitions, samples, socket definitions, expressions,
expanded frames and history. `surface_asset_attachments_v1` is required whenever
surface definitions occur in current or retained state/commands, including undone
history. Recovery re-derives geometry-dependent frames and sockets and compares
retained snapshots, then verifies transaction recipes. Earlier assets without
surface attachments retain their previous capability requirements.

Valid attachments preserve independent source meshes and permit intentional
instance overlap. They do not weld parts or certify a footprint, collision-free
placement, continuous contact, all-pairs clearance or clearance during motion.
Use the existing optional revision-guarded `asset_inspect_clearance` for explicit
selected static pairs under its [clearance contract](assembly-clearance.md).
These diagnostics do not imply GPU execution or a performance improvement.

## Curved-cover workflow

The [cover fixture](examples/surface-asset-attachments/cover.json) defines a capped
swept cover, one fastener source reused six times, and a bracket snapped through
a geometry-derived socket. Its [workflow guide](examples/surface-asset-attachments/README.md)
specifies the frozen dimensions, independent contact/frame arithmetic, selected
clearances and one edit/recovery cycle. Run with a separately built current CLI:

```sh
python3 scripts/verify_surface_asset_attachments.py --out artifacts/local/my-surface-attachments
```

The driver uses explicit CPU reference construction and a fresh output directory.
The cover's bow changes while both detail source documents remain exact. Positive
stand-off is intentional; this fixture tests placement dependencies and selected
clearances, not joined construction or a finished mechanical fit.

The retained report and gallery (`artifacts/surface-asset-attachments/README.md`, archived)
record 52 passing focused Rust tests and the first-attempt CPU reference workflow.
Both detail source documents remain exact through the bow edit, preview and native
recovery. The earlier curve-pattern checkpoint resaves byte-exactly. An initial
CLI test revision-scope assertion and its test-only correction are retained;
the engine, authored fixture and frozen tolerances were unchanged. Actual exported
geometry was visually reviewed; material/UV appearance, GPU execution and
performance were not evaluated.

## Ferrules on a hanging cable

Use `logical_face` for a ferrule that mates to an entire planar cable cap. In the
[mounted harness example](../scripts/review_mounted_cable.py), each socket
targets a named cap. Lifting the mount and changing the cable length moves both
ferrules through their snap constraints. The CPU reference and wgpu runs
produced identical socket transforms before and after the edit. The reference
clearance query measured gaps of 0.00892 model units at both seats. The
workflow report (`benchmarks/agent-modeling/hanging-cable-development/mounted-harness.json`, archived)
includes both poses and the native reopen checks.
