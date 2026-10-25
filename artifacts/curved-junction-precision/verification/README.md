# Focused verification

The root orchestrator reviewed the Sol 6.1 implementation, owned Cargo execution
and reran the final Metal control. The pinned Rust toolchain and lockfile were
used with `CARGO_PROFILE_RELEASE_LTO=off`. Optimization remains paused.

| Check | Result and executor |
| --- | --- |
| Model dimensional, physical-band and precise-projection unit tests | 14 passed, CPU reference/arithmetic |
| Existing projection integration tests | 21 passed, CPU reference |
| Native checkpoint regression tests | 107 passed, CPU |
| Dimensional document tests | 10 passed, CPU reference; three also appear in the native group |
| Python suite | 104 passed |
| Explicit diagnostic exports | Three passed: coarse targets, positive model fixture and native source |
| `scripts/check.py quick` | Formatting, strict workspace/all-target Clippy, release build and reference protocol smoke passed |
| Final synthetic API control | Actual Apple M5 Pro / Metal passed; complete indexed mesh and GLB bytes exactly match the retained reference result |

There are **149 distinct focused Rust tests**, excluding the three explicit
diagnostic exports. Two model exporters and one document exporter remain ignored
in ordinary test discovery and were invoked explicitly for this evidence.
The earlier workspace-wide test count is not a new result: the full workspace
runtime suite was not rerun. No external GLB validator or game-engine import was
run in this slice; the repository's independent GLB geometry check passed.

The final CLI hash is recorded in [summary.json](summary.json) and the
[final Metal comparison](final-metal/final-comparison.json). The earlier complete
reference/Metal control and original-panel probes used the separately recorded
binary in their own manifests. After those runs, a private projection tuple became
a named struct without changing arithmetic; final model checks and the final Metal
workflow cover that readability refactor. A type alias and descriptive label in
the private precision example likewise change no numerical experiment.

The [quick summary](quick/summary.json), individual logs and complete compressed
final Metal protocol are retained with hashes in [manifest.json](manifest.json).
CPU topology planning and validation still surround actual GPU recipe execution;
none of these results establish resident GPU topology or a scaling advantage.

Passing code checks does not complete the modeling milestone. The original
curved panel rejects atomically, all twenty retained Y quality reports fail the
adopted fidelity policy, and production precise-coordinate shelling remains
unimplemented. See the [milestone report](../README.md).
