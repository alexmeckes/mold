# Precise junction finishing

**Bounded operation support is implemented; surface-fidelity acceptance remains
partial. Optimization is paused.**

The precise path now supports physical multi-depth blending rows, position-only
finite-subdivision fairing, exact f64 spatial selections and read-only fairing
diagnostics. Geometry and authored position targets remain f64. Configured GPU
execution uses the existing compensated local recipes; topology planning and
publication validation remain on the CPU. Frame/view constraints, precise shelling,
exports and construction programs remain unsupported.

## Outcomes

| Fixture/check | Result |
| --- | --- |
| Bounded operation, transaction and actual Metal regressions | Pass; see [verification](verification.md) for exact checks and binary scope |
| Original panel, authored composed finishing | CPU and Metal reject at the strict quad-fold guard before publication |
| Original panel, phase diagnosis | Blending rows plan and decode; the proposed fairing geometry rejects |
| Original panel, smaller-motion private candidates | Valid reference geometry, but the unchanged one-pass quality gate still fails; previews are discarded |
| Independent Y, finishing and recovery | Pass: preview/commit agreement, replay, undo/redo, native recovery, named-output continuation and exact CPU/Metal meshes |
| Independent Y, frozen fidelity gate | Fail: all 1,156 samples measured after exactly one subdivision pass; all 16 domain metrics exceed their unchanged limits |
| Independent Y, fixed-support diagnosis | Failing samples on every branch depend entirely on fixed source vertices outside the retained 30-face finishing domain |

The original smaller-motion radii `0.005`, `0.0025`, `0.001` and `0.0001` fail
4, 5, 6 and 6 gate comparisons respectively. The `0.005` candidate passes the
normal-variation RMS comparison but still exceeds maximum normal variation and
the independent target's height-error limits. Finite bending reduction is not a
substitute for those surface-fidelity requirements.

The Y result is a scoped limitation of that local finishing setup. It does not
exclude a successful broader dimensional reconstruction. At the worst junction
sample, the target height is `0.009` while both the unmodified-source subdivision
control and finished result have height `-0.30544385199144347`. The contributing
source controls and resulting child coordinates are unchanged. See the exact
[diagnosis](independent-y/diagnostic-verified/diagnosis.json) and
[manifest](independent-y/manifest.json).

The original construction-only gate remains the
[previously retained result](../precise-modeling-boundary/README.md): all 2,890
samples are covered, but normal variation and worst height error fail. A rejected
finishing attempt does not supply a replacement quality result. The smaller-motion
probes have separate quality reports, with composed native recovery and Metal
agreement unexecuted for those variants. No second
subdivision pass substitutes for the primary one-pass gate.

## Evidence and reproduction

The [independent Y package](independent-y/manifest.json) includes frozen inputs,
authored stages, exact reports, protocol records, compressed meshes/checkpoints,
the unmodified-source control and source-support diagnosis. Its manifest records
original and retained hashes. Large JSON artifacts use gzip; decompress into a
fresh ignored directory before passing a native checkpoint to the CLI.

The [original-panel package](original/manifest.json) retains the composed rejection,
sample localization, all four smaller-motion private previews, final-code model
probes and their explicit physical correspondence checks. The quality reports were
measured on the actual private reference previews. Three final-model results have
matching physical geometry and oracle traversal order; their quality attribution
is explicit. The `0.005` final-model result was independently remeasured because
serialization changed traversal order: all 2,890 samples remain covered and its
quality report matches the private preview exactly.

Current maintained drivers live in `scripts/`; snapshots retained here identify
their scope and are not editable replacements. Run from the repository root with
the pinned toolchain, committed lockfile and a fresh `artifacts/local/` output.
Use each driver's `--help` for its exact arguments:

- `prepare_precise_panel_finishing.py` / `prepare_precise_y_finishing.py`: author
  count-checked semantic targets and finishing stages.
- `verify_precise_junction_finishing.py`: CPU/Metal composition, one-pass quality
  and native continuation. A failed quality gate produces a nonzero exit status.
- `localize_precise_panel_quality.py`: attribute original frozen samples and
  normal-variation neighborhoods without dropping uncovered samples.
- `diagnose_precise_y_finishing.py`: validate exact child correspondence and
  conservative fixed source support against the actual control.
- `probe_precise_panel_finishing.py`: private discarded candidates, with no
  publication or native-recovery claim.
- `cargo run --release -p mesh-model --example precise_finishing_probe -- INPUT`:
  isolate model planning/decoding phases from a diagnostic mesh and resolved
  operations. Direct IDs here describe a fixed diagnostic snapshot only.

Later work must address valid shape construction and adequate editable domains
before production shelling/export can be accepted. These results make no GPU
scaling, latency or cross-backend portability claim.
