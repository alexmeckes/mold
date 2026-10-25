# Inverse profile charts: partial milestone

Optimization remains paused. Explicit `normal_offset` mapping adds a bounded
inverse normal chart and topology-qualified dimensional-delta guides. This is
not a completed original-panel or closed-solid workflow. The original panel
still rejects at world-f32 placement, its unchanged strict 2,890-sample fidelity
gate is unexecuted, and production higher-precision storage remains unfinished.

The chart frame comes from the immutable reference's total oriented triangle-area
normal and first oriented boundary edge. The source normal is only an orientation
guard. A conservative f64 contraction certificate with residual bounds, reference topology, signed-depth envelope,
convergence, Jacobian and reconstruction checks remain distinct from independent
numerical agreement; no nearest fallback or tolerance relaxation was introduced.

## Recorded results

- `source/fixture.json.gz` preserves the exact original source, 242 selected faces,
  all 45 physical mouth stations, full nine-band spans, 384-face background,
  unchanged dimensions and bounds. `source/provenance.json.gz` hashes the prior
  source inputs. The new mapping is explicit; the legacy nearest default is unchanged.
- `mouths/kernel.json.gz` records 45 successful inverses and passing band validation.
  `mouths/independent.json.gz` and `mouths/comparison.json.gz` retain every independent
  numerical solution and exact-source comparison. Maximum baseline disagreement is
  approximately 8.9e-16, depth disagreement 1.67e-16 and reconstructed-source residual
  4.58e-16. Independent bounded-seed solutions do not constitute the kernel's
  root-exclusion certificate.
- `coarse/catalog.json.gz` retains all 208 ideal controls. The independent audit
  reproduces all 484 triangles from the 242 explicit-diagonal source quads and detects
  ten targets outside the unchanged world-f32 placement bound of about 1.836e-8.
  Source and ideal minimum feature scales agree; neither ideal nor represented
  triangles show orientation/degeneration failures. Anchored residual arithmetic
  is diagnostic storage evidence, not a published precise model or contact proof.
- `original/summary.json` and both actual protocols/reports record atomic coarse
  placement rejection on explicit reference and Apple M5 Pro / Metal. Exact prepared
  source meshes and attempted programs match. No original candidate, quality mesh,
  shell or candidate backend parity is claimed.
- `synthetic/precision-diagnostic.json.gz` distinguishes the nominal blend-2 synthetic
  rejection (two targets violate its result-feature placement bound) from the
  predeclared blend-1024 small-motion control (zero violations). Only the latter
  is the passing API workflow; these are different explicitly labeled controls.
- `synthetic/summary.json.gz` records passing reference and actual Metal runs for
  `--normal-offset --small-motion-control`. Complete indexed meshes and GLB bytes
  match. Private preview/commit, request replay, undo/redo, native reopening with
  exact parameters/new capability, exact boundary/outside fields and atomic
  background-miss rejection pass. Native sizes are 4,649,007 bytes (reference)
  and 4,649,247 bytes (Metal), within the unchanged 64 MiB bound. This limited
  small-motion control is neither nominal shape fidelity nor original acceptance.

The original and synthetic actual workflows use executable SHA256
`7bb010927bd8bbb036a10504a77a1a0170e4482d3fe5489e34f703b1aae41eac`.
The final verification executable has SHA256
`54661994cc2d0bfa97249d3ca0b69e188382977951df58991a99ce62ec29113d`.
`synthetic-final/` repeats the complete small-motion API workflow on both actual
executors; its meshes and GLB bytes exactly match the earlier snapshot. Shared
candidate payloads remain stored once under `synthetic/`. Final kernel-mouth and
coarse-catalog reports also match the earlier JSON exactly; their comparison and
execution logs are under `verification/`. No binaries are retained.

## Portable evidence and reproduction

`manifest.json` records compressed and uncompressed SHA256 hashes and source
provenance. Gzip is transport only; native serialization is unchanged. Identical
large candidate mesh/GLB payloads and original prepared source/program are stored
once. Both backend protocols, reports and native candidates remain separate.
GLB checks use the repository's independent importer; no external validator is
claimed for these runs.

Use the checked-in scripts from the repository root with the pinned toolchain;
script snapshots here identify the recorded implementation. Decompress fixture,
catalog and native inputs into a fresh ignored `artifacts/local/` directory.
Run `scripts/diagnose_dimensional_normal_chart.py --out FRESH_DIRECTORY` for the
independent frozen-mouth diagnostic. Use `scripts/compare_dimensional_normal_chart.py`
with `--kernel`, `--independent`, `--fixture` and another fresh `--out` to reproduce
all 45 correspondence checks. `scripts/audit_dimensional_coarse_targets.py` takes
`--fixture`, `--catalog` and a fresh `--out`; its retained comparison verifies all
non-provenance fields against the initial independent audit.

Run `scripts/probe_original_dimensional_junction.py --normal-offset --binary CLI
--out FRESH_DIRECTORY`; add `--gpu` in another fresh directory for Metal. Expected
exit status is failure while the unchanged placement obstruction remains.
Run `scripts/verify_curved_dimensional_control.py --normal-offset
--small-motion-control --fixture INPUT_FIXTURE --native SOURCE_NATIVE --binary CLI
--out FRESH_DIRECTORY` for both synthetic backends. The unmodified input fixture
and effective explicit mapping/1024 fixture are both retained. Never rerun a
recorded driver over this evidence directory.

Final focused checks and their executor/scope are summarized separately in [verification.md](verification.md).
