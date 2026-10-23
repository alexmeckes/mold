# Python JSONL client

No third-party packages are required. Add `sdk/python` to `PYTHONPATH` and import
`Client`, `KernelError`, and `RequestTimeout` from `mesh_kernel`.

```python
from mesh_kernel import Client

with Client("target/release/mesh-cli", reference=True) as client:
    print(client.describe_operation("extrude"))
    print(client.inspect())
```

Omit `reference=True` for actual GPU execution. It never falls back to CPU.
`call(request)` returns the success result or raises `KernelError`, whose `response`
retains the diagnostic and revision. Python integers preserve u64 IDs. Do not convert
IDs to floats or reuse revision-scoped entity references after an edit.

`apply(commands, goals=..., request_id=...)` and `prepare(...)` use the observed
revision. A preview context discards unless committed or a response is pending.
After recovering a pending response, explicitly discard any still-live preview.
`preview.inspect()` returns
candidate differences; `preview.commit()` consumes its token even on stale rejection.
Use `resolve_target`, `inspect_region`, `preflight`, and focused discovery to avoid
routine whole-mesh downloads. No method automatically retries a mutation.

On a response timeout, `pending_request` identifies what was sent. Call `recover()`
to receive the outstanding response before another request. This sends no new bytes.
The timeout covers waiting for a response; the child must keep reading stdin for
request writes to finish. If the process dies, restart and reload explicitly.

See the [runnable guarded example](../../docs/examples/agent-workflow.py) and
[protocol guide](../../docs/agent-workflow.md). Run transport checks from the workspace
root with `python3 -m unittest discover -s scripts -p test_mesh_client.py`.
