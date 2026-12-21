# Agent modeling workflow

These interfaces help controllers discover, select, assess, preview and publish
bounded edits. They retain the existing geometry contracts, configured executor,
precision limits and atomic publication rules.
This guide covers ordinary documents. For the separate opt-in f64 document and
its explicit `precise_*` inspections and transactions, start with the
[interface chooser](agent-guide.md#choose-an-interface) and [precise guide](precise-modeling.md).

## Discover a focused contract

`describe_operation` returns direct and selection schemas, same-named program edit
and action schemas, and a matching `character_surface` inspection request when one
exists. Null means that form is not published by this lookup. The four constrained
subdivision operations also publish their inspection report schemas. A program
edit belongs inside an `edit` action with a `target`; it is not a direct operation.
The direct example remains illustrative: generated IDs require current resolution.

Start a known ordinary edit with compact discovery when the example and its
contract are enough. For example, `{"command":"describe_operation","operation":"define_arc","detail":"compact"}`
returns the arc controls, units, supported ranges and a link to the path inspector.
`example_fields` describes the example shape. Follow `full_description` for
the complete typed syntax, including other forms and optional fields.

`{"command":"describe_command","command_name":"resolve_target"}` returns the
focused JSONL request schema and, where published, the result payload schema and
its field within the success result. It does not claim a complete response schema
when that field is null. `schema` includes targets, goals, reports, receipts and
structured model diagnostics. `capabilities.agent_workflow` lists commands and limits.

For an ordinary edit, ask `describe_command` for `set_parameters` or `check_goals`
directly. The result identifies the surrounding `prepare` or `apply` request
and the location of the edit inside its `commands` array. Both lookups include
a runnable example for a box with an editable width. When a name has two forms,
such as `select_normal`, the default lookup returns the top-level request. Use
`client.describe_command("select_normal", scope="transaction")` for the nested form.
For a short field list, request `client.describe_command("prepare", detail="compact")`.
It describes required fields and links to related commands. Follow the returned
`full_description` to get the complete typed contract, including nested inputs.

## Resolve a count-checked target

Interactive reads and edits share the same `program::Target` resolver as programs:

```json
{"command":"resolve_target","expected_revision":1,"target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1}}
```

This is a complete request for a compatible current mesh at revision 1; its normal
query is not a universal definition of “top.” A successful result includes the
authored source, expected kind/count, actual count and revision-qualified candidates.
Wrong counts and ambiguous named sources reject. Never choose the first candidate
to hide ambiguity. Use `select_target` to store the resolved selection or
`apply_to_target` to resolve and edit within an atomic transaction.

Sources include the existing output, query and live component forms, plus:

| Source | Meaning |
| --- | --- |
| `named` | Existing named selection/output/component; any namespace collision rejects |
| `boundary_edges` | Edges with exactly one incident selected face, including hole boundaries |
| `adjacent_faces` | Seed faces plus faces reachable across polygon edges in 1–16 hops |
| `edges`, `vertices` | Project a selected face region, including its hole rings |
| `union`, `intersection`, `difference` | Compose individually count-checked targets of the same entity kind |

Use `difference` to exclude the seed from an adjacency result. Composition is
limited to depth 16, 256 nodes, 2–32 set operands and 100,000 resolved entities.
Targets require positive minimum counts. Empty expected sets are not supported.
Programs reject mutable `named` sources and persistent-ID queries at every nesting
depth; use prior outputs or semantic queries for regeneration. Interactive IDs and
reports remain scoped to their snapshot. Native use requires `semantic_targets_v1`.

## Assess the intended operation

`preflight` takes `expected_revision` and either:

- `request: {kind:"direct", operation:...}` for a direct model operation;
- `request: {kind:"target", target:..., operation:...}` for a selection operation.

It runs the actual planner, CPU reference recipe and represented-mesh validation
without publishing geometry. `report.status` is `ready`, `rejected` or `unsupported`;
`assessed_stages` records the stages entered. `executor_verified` is always false:
preflight does not certify the configured GPU or authorize publication. It can cost
as much as the operation's CPU oracle; it is not an approximate geometry checker.

For joint fitting, constrained fairing, curve brushes and contour spacing, the
report also includes patch/boundary/pin/fixed/free vertex counts when available.
Instrumented failures identify a stable code, field, observed value, required bound
and inspection hints. Unknown legacy details remain null with an explicit legacy
code in preflight. Ordinary legacy errors retain their existing JSONL representation.
No diagnostic guesses a safe parameter or silently changes a tolerance.

## Check goals before publication

Add a document command `{command:"check_goals", goals:[...]}` to `apply` or
`prepare`. Goals compare the original transaction base with the **final candidate**,
regardless of where the command appears. Invalid goal counts, scalar bounds and gap
sample budgets reject before execution. Failed goals publish neither geometry nor selections;
the existing allocator may still reserve IDs used while preparing a candidate.

| Goal | Checked condition |
| --- | --- |
| `pinned_vertices` | Base-resolved vertices still exist and stay within authored displacement, including exact zero |
| `topology` | Exact candidate vertex/edge/face counts and edge-connected component/closed-component counts |
| `preserve_attributes` | Base-selected face UV0/UV1/colors/material/shading/topology fields or edge seam/crease fields; vertex targets cover their base incident faces |
| `preserve_face_boundary` | Resolve one count-checked face on each side of an edit and require its outer loop and each named hole to retain the same oriented sequence of positions, allowing a different starting corner |
| `preserve_face_attributes` | Preserve the same oriented face boundary, material index, shading mode, and UV0, UV1 and RGBA values at corresponding corners |
| `sampled_gap` | Named, exactly-one-face finite subdivision samples have distances within the authored interval |
| `finite_bending_improvement` | Same selected face connectivity reduces the existing finite subdivision bending measure by the required absolute normalized amount |

Gap samples resolve against the base; changed source-face connectivity rejects.
They do not certify continuous contour clearance. Bending uses the base selected
edge scale for both measurements and is not a global aesthetic score. Goals are
checks, not a constraint solver; use the modeling operations to construct a candidate.
At most 128 goals are accepted. `goal_failed` includes the result for each evaluated
goal. Successful previews and receipts carry the report. Native receipts/history
require `guarded_transactions_v1`, including abandoned request receipts after undo.

Use `preserve_face_boundary` to protect a named pocket floor while editing the
surrounding housing. Regenerating a program can assign new face and vertex IDs.
For this goal, supply a semantic face target with `min_count` and `max_count`
both equal to one. The comparison uses exact represented coordinates. The five
measurements are the base and candidate ring counts, the base and candidate
corner counts, and the number of matching rings. Native checkpoints that retain
commands using this goal require `preserve_face_boundary_v1`.
The battery housing workflow (`benchmarks/agent-modeling/spring-discovery-development/battery-boundary.json`, archived)
compares the regenerated floor before publication, including an edit that changes
corners while preserving their overall bounds.

Use `preserve_face_attributes` with the same target when a game asset edit must
also keep the authored surface finish. The guard compares the UV and color bits
at each corresponding corner, including corners of named holes. Adding or removing
a UV1 or color channel fails the check. Its nine measurements start with the two
ring counts, two corner counts, and number of rings with matching geometry and
corner attributes. The remaining flags indicate equality of the material index,
shading mode, UV1 presence and color presence, in that order.
Native history containing this goal requires `preserve_face_attributes_v1`.

For example, to protect the battery program's `panel.floor` output during a
radius edit, use its producing step and role together.

```python
floor = output_target("panel", "floor", "face", count=1)
goal = {"kind": "preserve_face_attributes", "target": floor}
change = {"command": "set_parameters", "values": {"corner_radius": 0.4375}}
with client.prepare([change], goals=[goal], detail="compact") as preview:
    if preview.result["goals"]["passed"]:
        receipt = preview.commit()
```

The authored finish workflow (`benchmarks/agent-modeling/spring-discovery-development/battery-finish.json`, archived)
checks the regenerated floor on both executors and records which changes the
guard rejected before publication.

## Inspect and visualize the private candidate

`inspect_face` reads one complete semantically targeted ordinary polygon. Supply
`expected_document_id`, `expected_revision` and a face target with
`min_count=max_count=1`. Add a live preview `token` to read the private candidate;
omit it to read published content. The target resolves only in that requested
source, so candidate-only output roles work without a corresponding base face.
`max_corners` defaults to 256 and must be in 1–256. The entire outer boundary and
all holes must fit; oversize faces reject rather than returning truncated evidence.

The result retains the stored ring order, winding and cyclic starts. Its first
ring has `hole_name:null`; later rings retain their authored hole names. Every
corner contains its u64 `vertex_id`, represented `position`, `uv0`, and explicit
`uv1`/`rgba` values or null. The face includes its ID, material, shading label,
corner count and `uv1_present`/`rgba_present` flags. Preserve IDs losslessly.
`entity_scope` distinguishes published from unpublished candidate IDs; `revision`
is the published revision or the candidate's guarded base revision, and `token`
is echoed for candidate content. These are stored fields, not derived normals,
textures, interpolation guarantees or a preservation assertion.

```python
face = preview.inspect_face(floor_target, expected_document_id=loaded["document_id"])
assert face["entity_scope"] == "unpublished_candidate"
assert face["face"]["corner_count"] == 16
```

Use `client.inspect_face(target, expected_document_id=..., expected_revision=...)`
for the published counterpart. Both helpers issue one read-only request. Inspecting
a face does not rerun geometry, change history or consume a preview token. Identity,
revision, token lifetime and ordinary-session checks still apply. Discover the
complete typed request and result with `describe_command("inspect_face")`.

`inspect_region` takes `expected_revision`, `target` and `detail_limit` (0–256).
It returns counts, represented bounds and a bounded entity list without a mesh dump.
`prepare` now includes a difference and goal report. `inspect_preview` takes its
opaque `token`, optional `target`, and detail limit to inspect changed counts,
displacements, attributes and output roles. Region differences resolve the target
in both base and candidate; a changed cardinality can reject that inspection.
Ordinary `prepare` and `commit` each accept `"detail":"compact"`. Omit the field
for the existing full response. Compact preparation returns the same live token,
the base revision, candidate entity counts, named role sizes, provenance count
and guard measurements. Its difference reports how many entities were created,
removed or moved and how many output roles changed. Compact commit returns the
current revision, receipt identity, executor and guard results. Both cap lists
of roles, goals and measurements per goal at 64 and report totals and truncation.
Inspect the token for displacements, attribute changes or entity-level detail.
The goal's overall pass flag covers every submitted goal, including omitted rows.

The guarded coolant-elbow edit exercises both response modes on the reference
and wgpu executors. Reproduce the wire-size and saved-state comparison with
`python3 scripts/benchmark_compact_responses.py` using a current release build.
See the elbow measurements (`benchmarks/agent-modeling/compact-elbow-development/elbow-parity.json`, archived)
and the four-agent development pilot (`benchmarks/agent-modeling/compact-elbow-development/agent-pilot.json`, archived).

Global difference detail lists clamp the requested limit to 256; region inspection
rejects limits above 256. Newly created output roles can be visualized on the
candidate, but cannot name a difference region unless they also resolve in the base.

`view_preview` writes an HTML snapshot of the private candidate. Optional overlays
are `{label, target, role}`, with roles `pins`, `target` or `offending`. Face targets
are colored; vertices and edge endpoints are drawn as points. Up to 16 groups and
4,096 entities are accepted. Overlays are explicitly supplied, not inferred error
regions. Candidate pick results identify their unpublished scope and cannot serve
as publication references. Inspecting or exporting a stale preview rejects.

Previews remain process/document/base-revision scoped. A replayed prepare is marked
`replayed:true`; its candidate is current content, while its goal report belongs to
the original accepted request. Committing that replay performs no new edit. Reinspect
current state before continuing, and use a new request ID for a different intention.

## Save current content explicitly

[`save_current`](current-state-checkpoints.md) saves the current ordinary document
without historical snapshots or replay receipts in the file. Live history and
prepared candidates remain valid. After reopening, inspect the saved revision and
history base. A consumed old request ID returns `request_retired`; inspect current
content before deciding whether a new request is appropriate.

To resume a saved ordinary program, send `load` with the revision of the document
currently open in the session. For example, in a new ordinary session:

```json
{"command":"load","expected_revision":0,"path":"elbow.mesh.json","detail":"compact"}
```

Read the returned `document_id` and `revision` before editing. A saved program
exposes its editable controls by name in `program.parameters`, with each control's
current `value`, `min` and `max`. A document without a program returns
`"program":null`. The summary includes stored mesh counts, undo/redo availability
and the checkpoint's history base. A successful load replaces the document and
clears its pending previews. Use `inspect` for the full program steps, selections
and mesh details. The elbow reopen measurements (`benchmarks/agent-modeling/compact-elbow-development/load-parity.json`, archived)
record response sizes, reference timings and the subsequent guarded edit on both executors.

To find a published path by name after reopening, list the program steps and
look for `resource_kind` equal to `"path"`. The coolant elbow has one path.
Pin both reads to the identity and revision from the load response.

```python
doc = ProgramDocument(client)
opened = doc.load("elbow.mesh.json", detail="compact")
source = {"document_id": opened["document_id"], "revision": opened["revision"]}
steps = doc.inspect_program(**source)["program"]["steps"]
bend, = [step["name"] for step in steps if step["resource_kind"] == "path"]
path = doc.inspect_path(bend, **source, distances=[0.0])
points = path["report"]["points"]
```

`inspect_document_path` evaluates the published program on the CPU. It returns
the same path report as `inspect_program_path`, which takes an explicit program
and can be used to assess a prospective design before publishing it.
Use `doc.inspect_program(**source, detail="full")` for the complete authored
definition when you need to review step arguments or body-local resources.

## Python client and task baseline

The standard-library [Python client](../sdk/python/mold/_legacy/mesh_kernel.py) handles lossless
integer IDs, finite JSON, bounded requests, serialized calls, streamed responses,
stderr capture, revisions, focused discovery and preview cleanup. GPU is the default;
reference execution must be explicit. See its [usage guide](../sdk/python/README.md)
and [runnable example](examples/agent-workflow.py). Its edit, revision and preview
convenience methods target ordinary documents. Generic `call()`/`recover()` can
transport explicit precise requests, but provide no precise preview wrapper;
the caller must manage precise revisions, tokens and session-specific discovery.

`RequestTimeout` retains the pending request. `recover()` reads that response without
resending; the client will not submit another request while one is outstanding.
The timeout covers response waiting, not a child stalled while reading stdin.
After process death, restart/load explicitly; there is no hidden state recovery.
Stale errors update observed revision but never trigger an automatic edit retry.
If a preview context exits while a response is pending, cleanup cannot send a
discard. Recover the response first, then explicitly discard any still-live preview.

The [six-task manifest](agent-tasks.json) and
[runner](../scripts/verify_agent_workflow.py) exercise interface recovery on plate,
tube, doorway, forearm, head and precision fixtures. Programs are explicitly baked
for direct material-edit scenarios. The runner records invalid requests, recovery,
mesh reads, fixture/binary hashes, independent geometry checks and actual executor.
This is a **scripted contract baseline**, not a model-success benchmark, asset-quality
evaluation or measured advantage over Blender. A future agent comparison must pin
model, instructions, tool budget and grader; do not infer that result from these tests.
The recorded verification (`artifacts/agent-workflow/verification.md`, archived) retains the
fixture baseline, single exploratory agent trial, review findings and executor details.

Run with a fresh output directory:

```sh
python3 scripts/verify_agent_workflow.py --binary target/release/mesh-cli \
  --mode both --out artifacts/local/agent-workflow-new
PYTHONPATH=sdk/python python3 docs/examples/agent-workflow.py \
  --binary target/release/mesh-cli --out artifacts/local/agent-example-new
```
