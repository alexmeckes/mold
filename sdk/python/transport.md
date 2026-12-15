# Ordinary and precise JSONL transport

Omit `reference=True` for actual GPU execution. It never falls back to CPU.
`call(request)` returns the success result or raises `KernelError`, whose `response`
retains the diagnostic and revision. Python integers preserve u64 IDs. Do not convert
IDs to floats or reuse revision-scoped entity references after an edit. Prefer
named outputs or count-checked targets; resolve them again after the revision changes.
Keep authored f64 values without intermediate f32 rounding.

The convenience methods (`inspect`, `apply`, `prepare`, target resolution,
preflight, preview helpers and `save_current`) target the **ordinary document API**.
They do not switch to precise commands after `precise_begin`. The generic
`call(request)` and `recover()` transport can carry explicit `precise_*` requests.
Successful `precise_begin`, `precise_load`, `asset_begin` and `asset_load` responses
invalidate cached operation contracts, including responses received through `recover()`. Rediscover shared
operations after entry because precise constraints can differ.
For that path, read the revision from `precise_begin`/`precise_load` or
`precise_inspect`, send it as required, and manage `precise_prepare` tokens with
`precise_commit`/`precise_discard` explicitly. Do not wrap a precise preview in
this client's ordinary `Preview` helper. See the
[interface guide](../../docs/agent-guide.md) and
[precise feature-stack example](../../docs/examples/precise-feature-stack.jsonl).

`apply(commands, goals=..., request_id=...)` and `prepare(...)` use the observed
ordinary revision. A preview context discards unless committed or a response is pending.
After recovering a pending response, explicitly discard any still-live preview.
`preview.inspect()` returns
candidate differences; `preview.commit()` consumes its token even on stale rejection.
Use `resolve_target`, `inspect_region`, `preflight`, and focused discovery to avoid
routine whole-mesh downloads. No method automatically retries a mutation.

`ProgramDocument(client).load(path, detail="compact")` requests the compact
ordinary load response and guards replacement with `client.revision`. If that
revision is unknown, it first inspects the current ordinary document. A known
revision avoids that extra inspection; a stale guard rejects without retry.
Omitting `detail`, or using `detail="full"`, preserves the fresh inspection and
full load response. Compact detail changes the returned report only: native
validation and history recovery still run in full. On timeout, use `recover()`
to receive the exact pending load response before sending another request.

Use `ProgramDocument(client).set_parameter_values(mapping, detail="compact")`
to edit retained numeric controls with a compact native receipt. For example:

```python
doc.set_parameter_values({"length": 2.35, "detail": 0.12}, detail="compact")
```

Every mapping key is a program parameter name; `detail`, `values` and `request_id`
are valid keys. The keyword `detail` selects only the returned report. Omitting it
preserves the full native response and calls `Client.apply` without an extra
keyword, including for older adapters. Existing `doc.set_parameters(**values)`
keeps its original behavior: all keywords are numeric parameter names, including
`detail`. Both methods retain ordinary revision guards, receipts and timeout
recovery without mutation retries. A known client revision avoids an extra
inspection; invalid response detail rejects before sending a request.

For a guarded ordinary edit, request compact discovery and preparation independently.
The preview inherits the requested detail for commit. Use
`preview.commit(detail="full")` when you need its complete receipt.

```python
arc = client.describe_operation("define_arc", detail="compact")
edit = {"command": "set_parameters", "values": {"angle": 90}}
with client.prepare([edit], goals=[topology_goal], detail="compact") as preview:
    if preview.result["goals"]["passed"]:
        publication = preview.commit()
```

Here `topology_goal` is the expected topology for the edited program.
`preview.result["goals"]` is `None` when no goals were supplied. Role and
measurement lists include totals and truncation flags. Use `preview.inspect()`
before commit when a decision needs a closer look at the candidate.

`client.inspect_face(target, expected_document_id=..., expected_revision=...,
token=None, max_corners=256)` reads one complete count-checked ordinary face.
`preview.inspect_face(target, expected_document_id=..., max_corners=256)` supplies
the live token and base revision. Both issue one request. Results contain stored
oriented outer/named-hole rings with corner IDs, positions, UV0 and optional UV1/RGBA,
material and shading. Presence flags and null channel values distinguish absence.
The whole face must fit 1–256 corners; the server rejects oversize rather than
truncating. Candidate IDs are scoped to the echoed token, not publication references.
These helpers inspect data; native preservation goals remain the acceptance checks.

`inspect_surface_support(target_selection, params)` returns a read-only report for
placing finite local support samples over selected terrain. Its axes are columns;
transpose them for assembly rotations. A pass covers the samples only. See the
[terrain guide](../../docs/terrain-modeling.md) for bounds and placement semantics.

On a response timeout, `pending_request` identifies what was sent. Call `recover()`
to receive the outstanding response before another request. This sends no new bytes.
This differs from request-ID replay of an already recorded mutation. After recovery,
inspect the current revision before planning another edit. The timeout covers
waiting for a response; the child must keep reading stdin for request writes to
finish. If the process dies, restart and reload explicitly.

See the [runnable guarded example](../../docs/examples/agent-workflow.py) and
[protocol guide](../../docs/agent-workflow.md). Run transport checks from the workspace
root with `python3 -m unittest discover -s scripts -p test_mesh_client.py`.

`client.save_current(path)` writes an explicit current-state snapshot while leaving
the live session unchanged. The saved copy retires old request IDs and omits their
replay receipts and undo/redo history; see [checkpoint semantics](../../docs/current-state-checkpoints.md).
