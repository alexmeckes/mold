# Modeling foundation

The modeling path implements a bounded polygon editor with explicit document
transactions. It is separate from the triangular candidate-scoring experiments;
no performance claim or GPU adoption conclusion follows from these capabilities.

The end-to-end demo creates a box, selects its upward-facing polygon, extrudes
that selection, insets the resulting cap, rejects an oversized inset without
publishing changes, checks undo/redo and stale references, then saves and reopens
the document. It exports a checkpoint, OBJ, report and a standalone snapshot viewer.

```sh
cargo run -p mesh-cli -- demo --out artifacts/local-demo
```

Open `artifacts/local-demo/viewer.html` to inspect the resulting snapshot.
`document.json` preserves the editable document and history; `model.obj` is a
geometry interchange export; `report.json` records the workflow checks and actual
backend. The demo also checks the expected positive signed volume of 12.

A compatible GPU is required by default. `--reference` explicitly selects the CPU
oracle for debugging, for example:

```sh
cargo run -p mesh-cli -- demo --out artifacts/local/reference-demo --reference
```

GPU initialization or execution failure does not silently choose the CPU executor.

## Execution and publication

The public layers have distinct responsibilities:

| Layer | Responsibility |
| --- | --- |
| `mesh-model` | Logical polygons, typed IDs, attributes, bounded operation planning, independent CPU recipe oracle and deterministic triangulation |
| `mesh-gpu::modeling` | GPU position evaluation and polygon/corner construction, compact extrusion cap/wall recipes, resident output snapshots and actual-result readback |
| `mesh-document` | Named selections/outputs, private prepared transactions, revision guards, provenance, history, request IDs and checkpoints |
| `mesh-cli` | JSONL protocol, normal-based selection, inspection, export, snapshot viewer and demo |

`mesh_model::plan(&source, &operation)` validates the source, prepares topology and
construction recipes, and independently evaluates candidate geometry as a CPU
preflight check. The production `GpuModelExecutor` evaluates those recipes on GPU.
It emits positions and logical polygon corners rather than accepting a CPU-expanded
triangle output. Extrusion caps map a source face; walls derive four corners from
a source edge and two new vertex IDs. GPU output is read back and independently
validated before publication. Triangulation and document orchestration remain CPU
work. GPU snapshots can retain constructed data for another supported edit, but
this is not a universal GPU-resident workflow: publication still includes readback
and CPU validation, and document history is held on the host.

`OperationPlan::topology` is an expected identity/metadata template. Its new vertex
positions may be placeholders. It is not executed geometry. Both executors require
exact output recipe coverage and reject duplicate/missing IDs, invalid coefficients,
invalid source references and construction that disagrees with planned corners.
The CPU oracle is explicitly selected for diagnostic execution. Planning uses it for
preflight; Boolean program operands also use it for CPU scratch construction before
the final result is dispatched to the configured executor.

The lower-level GPU API is `GpuModelExecutor::evaluate(&context, &plan)` followed
by `ModelCandidate::finish(&context)`, which returns a validated `ModelSnapshot`.
`execute` combines these steps and returns the logical mesh. A compatible retained
snapshot can be supplied to `evaluate_from_snapshot`; the executor checks its
context and exact source identity/attributes before reusing resident data.

## Logical model and identity

`PolyMesh` stores `BTreeMap`s of `VertexId`, `FaceId` and `EdgeId`. These are distinct
Rust types with 64-bit values drawn from a shared monotonic allocator. Removed IDs
are never recycled. Faces store ordered polygon boundaries, per-corner UVs and a
material ID. Edges store seam and crease metadata. Rendering triangles are derived
from polygons and retain a triangle-to-face mapping; triangle ordinals are not
persistent face identities.

Unchanged entities retain IDs. Extrusion and inset retain the selected cap's face
ID as intentional semantic continuity and create new surrounding faces/vertices.
A face split retires its parent and creates two fresh descendant face IDs. Face
ancestry is always **output face → source faces**, not the reverse. A modified face
in a supported edge flip retains its face ID. Retained boundary edges keep their
IDs and metadata; new extrusion/inset cap edges inherit source seam/crease flags.
Unsupported protected collapse neighborhoods are rejected rather than losing flags.

The plan exposes named face output roles such as `cap`, `top`, `side_faces`, `inset`,
`rim` and `faces`; vertex roles include `created` and `cap`; edge role `boundary`
identifies a cap perimeter or resulting open boundaries. Document commands can
prefix these names, then consume them in later commands without guessing numeric
IDs. A stored named selection follows surviving IDs. A retired face is removed
from that selection; descendants are available through explicit output roles and
ancestry. Revision-qualified references also include the document identity and are
rejected after the revision changes.

## Bounded operations

This table describes the original foundation slice. The current engine also includes
[profiles](profiles-and-holes.md), [revolve](revolve.md), [constructors/sweep](sweep-and-constructors.md),
[new modeling primitives](modeling-primitives.md),
[quad tools](quad-and-hard-surface-modeling.md) and [solid tools](solid-modeling.md).

| Operation | Supported contract |
| --- | --- |
| Plane, box, cylinder | Create in an empty scene; positive finite dimensions; cylinder has 3–64 segments |
| Transform | Finite affine matrix/offset applied to an explicit vertex selection; the resulting polygons must remain valid |
| Extrude | Translate a nonempty connected disk region by a finite nonzero offset; copy cap attributes and construct boundary walls |
| Inset | Positive-distance uniform inset of one strictly convex planar polygon; reject collapse, crossing or an inset beyond its interior |
| Bridge | Two disjoint, equal-count, explicitly ordered boundary loops with 3–64 vertices; resulting orientation and topology must validate |
| Delete faces | Delete selected faces and explicitly remove vertices that become unreferenced |
| Edge flip | Two coplanar triangles forming a strictly convex quadrilateral, same material and continuous shared UVs; reject seam/creased edges |
| Face split | Split one polygon across an interior diagonal between nonadjacent corners; retire the parent face and create two descendants |
| Edge collapse | Midpoint collapse in a triangle-only neighborhood; reject protected seam/crease neighborhoods, nonpositive old/new surviving-face normal dot products, and any invalid result |

There is no implicit repair, remeshing or permissive topology mode. Unsupported
inputs return an error and leave published content unchanged. Face boundaries must
be simple, have 3–64 corners and contain no repeated vertex. The model bounds are
100,000 vertices and 100,000 faces; position recipes contain at most 64 source terms.
Positions, UVs and crease values must be finite; crease is in `[0,1]`. Planarity
uses `1e-5 * max(face_extent, 1e-20)`. Deterministic ear clipping selects the first
valid ear in current boundary order using the independent exact orientation
predicate. Translated concave polygons have regression coverage.

Validation covers indices, attributes, degenerate/duplicate triangles, edge
incidence/orientation, isolated vertices and complete vertex fans. Polygon boundary
self-crossings are rejected. The subsequent [enclosure milestone](enclosure-workflow.md)
adds bounded exact global surface-contact rejection through an owned BVH and
integer/rational narrowphase. Shared topological simplices are allowed; overlapping
or unwelded contacts reject. This is not a general solid boolean or universal repair
system. The historical triangular benchmark validator remains a separate policy.

## Transactions, history and persistence

`Document::prepare_commands` executes into a private candidate and returns a
`PreparedTransaction`. Its preview and provenance can be inspected; commit checks
the owning document and base revision before publishing. `apply_commands` combines
prepare and commit. A failed command or stale transaction does not publish a
partial edit. Request IDs support matching replay and reject conflicting reuse.

Undo/redo uses full before/after content snapshots, including selections and output
bindings. It is not a compact inverse-operation log. Undo and redo advance the
revision, and allocator high-water state stays monotonic even when old content is
restored. Editing after undo truncates redo history. Checkpoints include operation
versions, capabilities, history/cursor, request receipts and allocator state. Loading
checks schema, integrity, IDs and history. Files are bounded to 64 MiB; saving writes
and syncs a same-directory temporary file before rename. The checksum detects
corruption; it is not an authentication mechanism.

Ordinary `save` writes indented JSON. Use
`{"command":"save_compact","path":"artifacts/local/my-session/full.native.json"}`
to retain the same complete history and replay receipts without JSON indentation.
The schema, payload, checksum, structural checks, atomic writer and **64 MiB encoded
file bound** stay the same; ordinary `load` opens either encoding. This changes only
JSON whitespace and preserves undo/redo, request identity and authored values.
Rust clients use `Document::to_compact_json` or `Document::save_compact`.

Use [`save_current`](current-state-checkpoints.md) for an explicit current-state
copy without historical snapshots or replay receipts. The live document stays
unchanged; consumed request IDs remain rejection barriers in the saved copy.
The same 64 MiB bound applies.

The `boundary_shape_primitives_v1` native capability covers
[attached curve extrusion](attached-curve-extrude.md), [open-chain offsets](open-edge-offset.md),
[custom profile bevels](custom-profile-bevel.md) and [guided quad fill](guided-quad-fill.md).
Its guard checks current programs, saved history and retained request receipts,
including an operation removed from current content by undo and branching.
An older valid capability prefix upgrades only when it contains no unmarked use
of these operations; removing the flag from newer content does not make it an
older checkpoint. Geometry and executor behavior remain governed by each operation.

## JSONL session

The [agent guide](agent-guide.md) provides a smaller CPU-only example and a practical
selection, revision and retry checklist. Discover one operation with
`{"command":"describe_operation","operation":"extrude"}`; use `schema` for the
complete input bundle and semantic contracts.

The session consumes one JSON object per line on standard input and emits one
JSON result per line. Ordinary request errors are returned as `ok:false` and the
session continues. The input bound is 1 MiB per line, with at most 32 pending previews.

```sh
cargo run -p mesh-cli -- run < commands.jsonl
# Explicit oracle session:
cargo run -p mesh-cli -- run --reference < commands.jsonl
```

A short `commands.jsonl` can use named selections and outputs. Its fixed revisions
assume every preceding edit succeeded; an interactive client must inspect each
response and verify selection kind/count before sending dependent edits:

```jsonl
{"command":"capabilities"}
{"command":"schema"}
{"command":"apply","request_id":"box","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}},"output_prefix":"box"}]}
{"command":"select_normal","request_id":"select-top","expected_revision":1,"name":"top","normal":[0,0,1],"min_dot":0.999}
{"command":"apply","request_id":"detail","expected_revision":2,"commands":[{"command":"apply_to_selection","name":"$top","operation":{"kind":"extrude","offset":[0,0,1]},"output_prefix":"extrusion"},{"command":"apply_to_selection","name":"$extrusion.cap","operation":{"kind":"inset","distance":0.25},"output_prefix":"detail"},{"command":"select_output","name":"cap","role":"detail.cap"}]}
{"command":"inspect"}
{"command":"resolve","name":"cap"}
{"command":"undo","expected_revision":3}
{"command":"redo","expected_revision":4}
```

For review before publication, replace `apply` with `prepare`, inspect the returned
preview/token, then send `{"command":"commit","token":"RETURNED_TOKEN"}` or
`{"command":"discard","token":"RETURNED_TOKEN"}`. Commands also include `history`,
`check_ref`, `save`, `load`, `export_obj` and `view`. File parent directories must
already exist for session exports. `demo --out` creates its output directory.

The HTML viewer is a standalone snapshot inspector with camera controls, polygon
inspection and revision-qualified selection information. Its displayed IDs remain
text to preserve 64-bit values in JavaScript. It does not itself run modeling
commands or commit edits; use the JSONL protocol for mutations.

Inspection reports bounds, area, signed volume for closed surfaces, connected
components, ordered open boundary loops, face neighbors and attributes. These
logical queries traverse host topology. The later enclosure milestone adds an owned
BVH for ray/nearest queries and exact intersection broadphase; these remain host
queries, with approximate `f64` hit coordinates and exact represented-`f32` contact
rejection. See the enclosure workflow for import, attributes and bounded bevel.
The viewer draws logical edges, normalizes coordinates for display, and picks
derived triangles back to persistent face IDs. Its reference panel emits the
`RevisionRef` JSON shape accepted by `check_ref` without rounding 64-bit IDs.

## Verification

```sh
cargo test -p mesh-model -p mesh-document
cargo test -p mesh-gpu --test modeling
cargo test -p mesh-cli
```

GPU tests require a real compatible adapter. Coverage includes CPU/GPU recipe
comparison, compact cap/wall construction, all bounded operation families,
malformed plans, stale references, atomic rejection, full-snapshot undo/redo and
save/reopen. The demo is the reviewable artifact loop; its report identifies the
actual backend rather than presenting reference execution as GPU execution.

Generated input schemas and operation contracts are available through `schema`; see
[mechanical modeling and API discovery](mechanical-modeling.md#discovering-the-api).

The `elbow_modeling_primitives_v1` native capability covers `attached_loft`,
`nonplanar_quad_fill`, `variable_shell` and `angled_profile_bevel`. It is appended
to the historical capability list. Its guard checks programs, history and retained
request receipts, including operations hidden by undo followed by a new branch.
Compatible older prefixes upgrade only when they contain no use of these operations.
