# Cleanup verification

Recorded 2026-10-22 on Apple M5 Pro / Metal with Rust 1.98.1. Sol 6.1 agents handled
CLI discovery, native persistence and documentation; the root agent reviewed the
refactors, added the verification runner and checked compatibility. Optimization
remains paused.

## Changes reviewed

- CLI requests, framing and diagnostics moved to `protocol.rs`; readable discovery
  metadata moved to `capabilities.rs`. `main.rs` shrank from 840 to 571 lines.
- Native serialization, migration guards and tests moved to `native.rs` and
  `native/tests.rs`. `lib.rs` shrank from 4,710 to 2,207 lines. An append-only table
  centralizes the 29 capability additions, their diagnostics and usage guards.
- `describe_operation` returns one authoritative contract and self-contained direct/
  selection schemas with only reachable definitions. Unknown names produce a
  structured error; discovery does not mutate published or pending state.
- Advertised direct-operation membership derives from the typed schema while
  preserving the established presentation order.
- README shrank from 255 to 98 lines; historical evidence moved to its own index.
  New repository instructions and an agent guide explain layers, lossless IDs,
  selection cardinality, revision guards, previews, retries and fresh outputs.
- `scripts/check.py` provides explicit quick/reference/GPU checks with retained logs,
  machine-readable results, failure status and no automatic backend fallback.

## Compatibility evidence

The [differential report](verified/compatibility01/report.json) compares the old
release CLI (`33e6d02`) and the reviewed build. Existing capability values/order,
all pre-existing schemas and semantic contracts match exactly; only the new
request variant and discovery hint are additive. All 64 focused contracts match
the original catalogue. Four historical checkpoints—from the original demo,
parameterized programs, shaped openings and the armored hatch—produce identical
meshes, histories and saved checkpoint bytes with both binaries.

All 47 moved native detector helpers are unchanged apart from formatting. Ordered
capability names/diagnostics, checkpoint/envelope structures, checksum and save/load
bodies were compared with the baseline. The migration tests cover all 30 released
prefix lengths, 140 invalid lists, 50 placements of early features in current/history/
retained-command ledgers, and provenance-only receipts. Existing feature-specific
current/history/abandoned-receipt checks remain in place. The native test group
passes all 31 tests.

The focused `extrude` description is 1,367 JSON bytes and `connected_bevel` is 2,537,
versus 572,691 for the complete schema bundle in the comparison's serialization.
This reduces discovery context; it is not a measured agent-success or runtime
performance claim. Direct/selection schemas remain distinct, and game suboperations
continue to use the full bundle and their game contracts.

The [initial documentation audit](verified/docs-initial.json) checks 131 links and
fragments. The discovery example, six-request reference guide example, README
JSONL example and foundation example all succeed. The guide's box extrusion has
one top/cap face, revision 3 and signed volume approximately 12.

The [independent discovery audit](verified/discovery.json) validates all 118 focused
direct/selection schemas, 64 direct examples and the 19-schema full bundle.

## Validation history and limits

`check01` stopped at strict Clippy's `let_and_return` diagnostic in the extracted
program guard. The redundant binding was removed without changing the expression.
The fresh `check02` passed against the final Rust workspace source. The failed attempt is retained to
show that the runner stops and records failure rather than continuing to report pass.

A read-only peer review also caught two verification-runner defects: a partial
stdout line could bypass the response deadline, and a passing smoke subreport could
be written before process shutdown succeeded. The final runner bounds the complete
line read and publishes success after clean shutdown. Seven failure-path tests
cover timeout/reaping, shutdown failure, protocol failure, existing-evidence
preservation, fail-fast checks, missing GPU and dangling schema references. Actual
reference/GPU smoke passed again with the reviewed runner. Rust source did not
change during these Python fixes.

The final quick runner is [check03](verified/check03/summary.json), including all
seven runner tests, strict Clippy, formatting, build and reference smoke. The
[reviewed GPU smoke](verified/runner-review/gpu/report.json) and its
[reference counterpart](verified/runner-review/reference/report.json) each pass
22 requests; all corresponding mesh reads match exactly. The full Rust suite in
`check02` began before the Python-only failure-path fixes; its runner input hashes
are retained separately. [Source hashes](verified/source-hashes.json) identify the
final code, scripts and release binary.

The [final validation summary](verified/summary.json) records **582 Rust tests
passed, zero failed and one existing manual Metal diagnostic ignored**. Formatting,
strict workspace Clippy, the release build, seven Python runner tests and reference/
GPU integration smoke all pass. Both runner builds use the same release binary;
the final source and binary hashes were rechecked after testing. The
[documentation examples](verified/docs-final.json) all pass in reference mode;
the [release documentation audit](verified/docs-release02.json) checks the final local
links and anchors after this record was completed.

No geometry algorithm, numerical tolerance, GPU shader, native format or dependency
changed. This pass does not add an MCP server or claim broader modeling coverage.
The instructions describe currently supported interfaces and explicit limitations.
