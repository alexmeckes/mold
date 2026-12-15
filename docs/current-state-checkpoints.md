# Current-state checkpoints

For a complete ordinary checkpoint with less JSON whitespace, use `save_compact`.
It preserves the full available undo/redo history and replay receipts, uses the
existing native schema/checksum and ordinary `load`, and keeps the **64 MiB** encoded
file bound. It removes indentation only; it does not bake programs or strip history.
Discover it with `{"command":"describe_command","command_name":"save_compact"}`.
It also preserves existing checkpoint-base and retired-request metadata; history
previously omitted by `save_current` is not reconstructed.

`save_current` writes an explicit current-state copy of an ordinary document. It
preserves the exact current mesh, attributes, program, named selections/outputs,
components, document ID, revision and allocator high-water mark. It omits the old
undo/redo snapshots and replay receipts from the saved copy. The live document,
its history and prepared transactions remain unchanged.

Discover its request and report with:

```jsonl
{"command":"describe_command","command_name":"save_current"}
```

After creating the parent directory, save and inspect the report:

```jsonl
{"command":"save_current","path":"artifacts/local/my-session/current.native.json"}
```

The response's `report` contains `history_policy: "current_state"`,
`historical_replay_retained: false`, the number of retired request IDs, discarded
undo/redo entries, saved bytes, document ID and revision. Ordinary `save` still
retains the full available history and receipts. `save_compact` retains that same
history without indentation. All three commands use the same atomic
write/sync/rename implementation and unchanged **64 MiB** serialized size bound.
A current-state copy can still exceed that bound; it is not unlimited storage.

Ordinary `inspect` also accepts `detail: "compact"` and shares the exact compact
load response shape. This provides current identity, revision and stored counts
without reopening a file or downloading geometry. Omitted/full inspection and
loading remain unchanged. Python `client.identity()` retains an authoritative
compact-load identity/revision pair; explicit guarded requests still supply both.

Reopen with the ordinary revision-guarded `load` command. Loading restores the
saved revision. Inspect it before issuing further requests. `inspect` exposes
`history_base_revision` and `retired_request_count`; `can_undo` and `can_redo` are
false immediately after loading a current-state snapshot. New edits establish new
undo/redo history, and subsequent full saves preserve that new history.

Consumed request IDs survive as rejection barriers, including IDs from undone or
abandoned branches. Reusing one returns `request_retired`; its historical receipt
is unavailable. Inspect current state before deciding whether a genuinely new edit
needs a new request ID. Blindly replacing an ID after this error can repeat an
already applied edit. The barriers also survive later full saves and further
current-state snapshots. Native files require `current_state_checkpoint_v1` when
checkpoint-base metadata or these barriers are present.

Rust clients use `Document::to_current_json` or `Document::save_current`; the Python
client exposes `save_current(path)`. These commands concern the ordinary document;
the separate precise session retains its own recovery API.
