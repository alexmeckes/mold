# Verification scope

Root ran all Cargo checks with the pinned Rust 1.98.1 toolchain and committed
lockfile. Release builds/tests used `CARGO_PROFILE_RELEASE_LTO=off`; no production
optimization was undertaken. Sol 6.1 agents implemented and reviewed bounded
subtasks, authored fixtures and ran Python diagnostics.

## Final source checks

**44 distinct focused Rust tests pass:**

| Command scope | Tests | Executor |
| --- | ---: | --- |
| `cargo test --release -p mesh-model -p mesh-document --lib precise::` | 30 model + 7 document | Root CPU reference |
| `cargo test --release -p mesh-cli --bin mesh-cli precise_session::tests` | 4 | Root CPU reference |
| `cargo test --release -p mesh-document -p mesh-gpu --test precise_finishing -- --nocapture` | 1 document + 2 GPU | Root CPU; actual Apple M5 Pro / Metal for GPU |

The integration tests check composed rows/fairing, exact reference/Metal payloads,
attributes and pins, private preview/commit agreement, replay, undo/redo and native
continuation. The added no-op regression checks signed-zero preservation, zero GPU
work and retained validation. Fairing regressions reject inconsistent serialized
error bounds and a forged movement audit, and recheck decoded target errors below
the recipe placement budget.

`python3 scripts/check.py quick` passes formatting, **145 Python tests**, strict
workspace/all-target Clippy, release CLI build and the reference protocol smoke.
After extending only the diagnostic example, formatting and strict Clippy were
rerun. Final logs are in [checks](checks/manifest.json). The complete workspace
runtime suite was not rerun; previous milestone totals are not counted here.
Local-file link checks pass for 317 links across eight updated documents.
No alternate GPU backend, Blender comparison or performance benchmark was run.

## Binary and workflow distinctions

- Final CLI and quick smoke:
  `49bf5c0ec255b7a5087da970f0b3e5c6e890b918733a7a8112c463069fd6fb64`.
- Original composed rejection, private original quality exploration, and complete
  independent Y CPU/Metal workflow:
  `28db3487a0983d0c7207723bea6facf834c9c9fc33108d6740d8b5fb64c8d913`.
- Y source preparation through the existing legacy dimensional operation:
  `39d2758cd0ab1297214054b86936922ae83745cb1ceb0870831e7e70215d0ccd`.

The final code adds zero-work GPU handling and tighter serialized fairing checks
after the retained full workflows. The focused final regressions cover those
changes; the earlier workflow snapshots are not mislabeled as final-binary runs.
Model-only original-panel probes also exercise final production code and retain
their own executable/source hashes. They do not establish document recovery or
actual GPU execution.
The [original manifest](original/manifest.json) identifies the standalone probe
executable separately from the CLI; exact physical correspondence relates its
results to the measured private previews. Three variants also preserve oracle
traversal order. The `0.005` final-model variant was remeasured over all 2,890
unchanged samples to check a serialization-order difference; its complete quality
report equals the private preview. Other attributions do not claim another oracle
run.

## Acceptance remains partial

The original authored composed transaction rejects before publication on both
CPU and Metal. Smaller-motion reference previews validate but fail the unchanged
one-pass gate. They are discarded; those variants have no composed native or Metal
verification claim.

The Y workflow passes actual CPU/Metal execution, exact mesh and quality-report
comparison, all recovery checks and continued use of recovered named outputs.
Its checkpoint is 39,254,315 bytes, below the existing 64 MiB bound. The frozen
fidelity gate still fails all 16 domain metrics across 1,156 samples. The separate
fixed-support diagnosis applies only to the retained 30-face finishing domain.

No source rounding, wider tolerance, changed target domain or second subdivision
pass was accepted as a substitute for either primary quality gate.
