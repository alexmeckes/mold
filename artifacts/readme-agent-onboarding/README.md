# README and agent onboarding review

This pass shortens the root README, introduces a focused current-status guide,
and clarifies ordinary operations/programs, precise documents and precise feature
stacks. It preserves current acceptance limits and historical evidence. Agent
instructions now distinguish operation discovery from JSONL command discovery,
modeling edits from history/recovery, and ordinary native capabilities from precise
checkpoint requirements. See the [final summary](summary.json).

The onboarding audit found one client bug: ordinary operation descriptions remained
cached after entering precise mode. The Python response receiver now invalidates
that cache after successful `precise_begin` or `precise_load`, including a response
received through `recover()`. Failed transitions retain their old cache. This does
not add precise convenience wrappers, automatic retries or new engine operations.

Verification:

- [346 Python tests](final/python.log), including nine client transport tests and
  new immediate/delayed discovery-cache regressions.
- [1,617 local link paths and 42 changed-document heading fragments](final/links.json).
- [Seven reference example sessions, 33 requests](final/examples.json), using the
  existing release executable. Every response is checked; process exit alone is
  not acceptance.
- [Fresh-agent audit](audit/audit.md): runtime discovery, the guarded client example,
  and a [30-request recovery sequence](audit/recovery.summary.json) with seven
  expected rejections. Raw before/after discovery contracts and source hashes are
  retained beside the audit.
- [Reference demo and README checks](readme/summary.json).

All geometry execution in this pass used explicit CPU reference. The existing
Rust binary is pinned by hash in the summary; no Rust rebuild, GPU run or full Rust
suite was performed. Python runner unit tests can print mocked GPU-smoke labels;
those labels do not establish GPU execution. Optimization remains paused. This is
an onboarding and protocol review, not an agent-success benchmark.

The README agent's checks preceded the final third discovery request; the final
example report covers that complete edited block. The agent's original read-only
audit was followed by the authorized SDK fix and new focused checks, all labeled
in its report. [Retention metadata](retention.json) records lossless gzip copies of
larger outputs. Existing retained artifacts were not modified.
