# Mechanical modeling execution state

Scope: Boolean reconstruction, connected coplanar region inset/extrude (including holes),
reusable counterbore/countersink/hollow-boss features, bounded connected rounded
fillets, machine-readable API schemas. Acceptance: enclosure + matching lid with
alignment lip, bosses and counterbored holes; regeneration, atomic errors, native
roundtrip, GPU API execution and exports. Optimization remains paused.

Baseline: f063864; 286 passed, 0 failed, 1 ignored.

- [x] Exact Boolean fragment reconstruction and retained failure regressions.
- [x] Region operations with holes and metadata contracts.
- [x] Mechanical feature constructors and named roles.
- [x] Bounded connected fillets with shared corner patches.
- [x] Rust/selection/program/native/JSONL integration and discoverable schemas.
- [x] Enclosure/lid workflow, independent geometry checks, actual GPU tests.
- [x] Full regression, strict checks, documentation and visual review.

Review caught regressions from unconditional planar merging. Final policy retains any
fully valid original fragment representation; one exact reconstruction attempt is
allowed on rejection, under the same work budget and unchanged validation. Both the
older bracket and the retained denser curved fixtures now pass.

Final validation: 302 passed, 0 failed, 1 ignored. Clippy, formatting, release build,
documentation links and schema validation pass. verified/ records 111 GPU API requests
with two intended rejections; 189 requests/examples pass schema validation. Final
exports were visually reviewed. Publication branch: codex/mechanical-modeling; Git
records the commit and remote state.
