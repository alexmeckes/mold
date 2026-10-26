# Verification scope

Acceptance is partial: original construction, cage recovery and subdivision pass,
but the unchanged original surface-quality gate fails. Optimization is paused.

## Binary and executor distinctions

- Original construction and nominal synthetic control use the reviewed compensated
  snapshot `64deb3806edc0f0ad50abcfab6016bac05f1e26d59e5bc2136ff36f685801516`.
  It predates precise subdivision. Its unsupported-subdivision probe is a retained
  historical result, not the final capability set.
- Original quality uses subdivision-capable snapshot
  `b6e6766ff17f73314052c67b1745f730899800060e70a4781539cf2f6ddd2832`.
  It reopens the exact original candidate, verifies its authored parameter bits and
  all 208 coarse targets, then executes both subdivision passes. CC1 is the original
  comparison; CC2 is additional. Neither changes targets or gate thresholds.
- Both snapshots precede the final native allocator chronology hardening. That fix
  adds rejection of rechecksummed abandoned branches that reuse historical IDs.
  Geometry recipes and the shader did not change after the quality snapshot.
- All GPU workflow execution uses actual Apple M5 Pro/Metal, with no reference
  fallback. CPU topology/target planning and host validation are explicit. Native
  history validation regenerates plans on the CPU even in a GPU session.
- All Cargo checks are executed by the root reviewer on the host using the pinned
  Rust toolchain and `CARGO_PROFILE_RELEASE_LTO=off`. Sol 6.1 agents implement and
  inspect their assigned layers and run the recorded Python driver checks.

## Workflow results

The original source retains 242 selected faces, 45 fixed mouth positions, nine
physical bands per mouth and 208 bit-exact canonical targets. Construction produces
an identical 1,068-vertex/1,023-face cage on CPU and Metal. Both native cage save/load
checks pass. Source/exterior fields, count-checked selections, private previews and
atomic unsupported requests are verified.

The nominal blend-2 synthetic control passes on both executors. Width regeneration
from 1.6 to 1.616 changes physical positions, not just IDs; field preservation,
preview/commit/replay, undo/redo, native continuation and allocator highwater checks
pass. The intended chart miss rejects atomically. This control does not establish
original-panel fidelity.

The original cage, 4,092-face CC1 mesh and 16,368-face CC2 mesh match exactly between
CPU and Metal, as do the numerical quality reports. Every level retains all 2,890
samples. CC1 fails six bounds across the two junction target definitions; CC2 also
fails. See the [result table](README.md#original-surface-quality) and complete
reports for improvements and regressions. These failed gates intentionally produce
nonzero workflow exit statuses; they are not reported as passed integration tests.

The native bound remains 64 MiB. Original recovery covers the editable cage, not
the larger subdivided histories. Precise shelling, game export and scalar programs
remain unsupported. No timing or scaling claim is inferred from these runs.

## Regression checks

The root workspace gate (`integration-5`) passes **1,883 Rust tests**, with six
existing diagnostic tests ignored, strict workspace Clippy, formatting, release
CLI build and reference/actual Metal protocol smoke. Its reference and GPU smoke
meshes match exactly. The runner snapshot executes 133 Python tests; the later
complete Python suite executes **136 tests**, all passing.

After the final allocator-history hardening, the root reruns all **seven precise
document tests**, including the new rechecksummed abandoned-branch regression.
All pass. Six of those overlap the workspace run; this is **1,884 distinct Rust
tests executed successfully** across the workspace and final focused check.
The full workspace suite was not repeated after that document-only guard change.
Final-tree Clippy and formatting also pass in `final-quick`.

Focused actual-GPU tests exercise positive and negative nonzero compensation,
cancellation, translated coordinates, two analytical cube subdivision passes,
complete CPU/Metal payload equality, fields and crease/seam rules. They use the
actual adapter, not a reference substitution. The complete workspace run includes
these tests; their separate logs provide focused diagnostics rather than additional
distinct-test counts.

The final quick gate passes formatting, 136 Python tests, strict workspace Clippy,
release CLI build and reference protocol smoke. Final CLI SHA-256:
`b0df52176d04cd89ee7ad458334bb07e850d3de78945ebc309b1af473351ee80`. The documented four-request precise import example
also passes on that binary with the explicit reference executor. All 496 changed-
document local file link targets and the new quality-result anchor resolve.
