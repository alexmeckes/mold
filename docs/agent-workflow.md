# Agent modeling workflow

These interfaces help controllers discover, select, assess, preview and publish
bounded edits. They retain the existing geometry contracts, configured executor,
precision limits and atomic publication rules. Optimization remains paused.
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

`{"command":"describe_command","command_name":"resolve_target"}` returns the
focused JSONL request schema and, where published, the result payload schema and
its field within the success result. It does not claim a complete response schema
when that field is null. `schema` includes targets, goals, reports, receipts and
structured model diagnostics. `capabilities.agent_workflow` lists commands and limits.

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
| `sampled_gap` | Named, exactly-one-face finite subdivision samples have distances within the authored interval |
| `finite_bending_improvement` | Same selected face connectivity reduces the existing finite subdivision bending measure by the required absolute normalized amount |

Gap samples resolve against the base; changed source-face connectivity rejects.
They do not certify continuous contour clearance. Bending uses the base selected
edge scale for both measurements and is not a global aesthetic score. Goals are
checks, not a constraint solver; use the modeling operations to construct a candidate.
At most 128 goals are accepted. `goal_failed` includes the result for each evaluated
goal. Successful previews and receipts carry the report. Native receipts/history
require `guarded_transactions_v1`, including abandoned request receipts after undo.

## Inspect and visualize the private candidate

`inspect_region` takes `expected_revision`, `target` and `detail_limit` (0–256).
It returns counts, represented bounds and a bounded entity list without a mesh dump.
`prepare` now includes a difference and goal report. `inspect_preview` takes its
opaque `token`, optional `target`, and detail limit to inspect changed counts,
displacements, attributes and output roles. Region differences resolve the target
in both base and candidate; a changed cardinality can reject that inspection.
The existing `prepare` response still includes its detailed candidate mesh snapshot;
the new focused reads do not yet make preparation a compact-response interface.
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

## Python client and task baseline

The standard-library [Python client](../sdk/python/mesh_kernel.py) handles lossless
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
The [recorded verification](../artifacts/agent-workflow/verification.md) retains the
fixture baseline, single exploratory agent trial, review findings and executor details.

Run with a fresh output directory:

```sh
python3 scripts/verify_agent_workflow.py --binary target/release/mesh-cli \
  --mode both --out artifacts/local/agent-workflow-new
PYTHONPATH=sdk/python python3 docs/examples/agent-workflow.py \
  --binary target/release/mesh-cli --out artifacts/local/agent-example-new
```
