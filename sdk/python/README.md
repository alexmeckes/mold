# Python JSONL client

Build `mesh-cli` from the [workspace root](../../README.md#start-here) first.
No third-party packages are required. Run examples from that root, add `sdk/python`
to `PYTHONPATH`, and import `Client`, `KernelError`, and `RequestTimeout` from
`mesh_kernel`.

```python
from mesh_kernel import Client

with Client("target/release/mesh-cli", reference=True) as client:
    print(client.describe_operation("extrude"))
    print(client.inspect())
```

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
Successful `precise_begin`/`precise_load` responses invalidate cached operation
contracts, including responses received through `recover()`. Rediscover shared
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
