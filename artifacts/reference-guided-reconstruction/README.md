# Reference-guided precise reconstruction

**Bounded operation support is verified separately; fixture fidelity remains unfinished. Optimization is paused.**

This package declares broader editable domains before running either fixture. It
retains independent source-quad reference controls, named/count-checked requests,
read-only sample influence and actual configured CPU/Metal attempts. No acceptance
sample, threshold, source coordinate, incoming mouth or original authored parameter
was changed to produce a passing result.

## Declared controls and preservation

| Fixture | Editable face domain | Vertices | Fixed boundary controls | Position/frame targets |
| --- | --- | --- | --- | --- |
| Independent Y | `junction.patch`, exactly 256 faces | 273 | 32, including all 27 incoming mouth controls | 256 / 64 |
| Original panel | Contained f64 bounds X `[-6,0]`, Y `[-3,3]`, Z `[-2,2]`, exactly 163 faces | 201 | 74; all 45 incoming mouth controls are on the boundary or outside the domain | 163 / 55 |

All exterior controls remain fixed. The broader domains explicitly authorize
formerly fixed interior controls: 241 on Y and 127 on the original panel. These are
new reconstruction authorizations. They do not assert that every current output
position of the original 208-control construction remains pinned. The original
208 authored coarse targets, scale, source and history remain unchanged.

One position target addresses each source quad's one-pass Catmull–Clark face
point. Frames address every fourth coordinate-ordered Y quad and every third
original-panel quad. Frame directions come from secants on the independent
reference surface and have explicit independently lifted centers. The Y reference
is the unchanged baseline compact cubic channel union over the quadratic sheet.
The original reference is the immutable authored analytic shared-branch recipe,
extended over the declared source domain. Acceptance-grid errors never rank or
choose these fitting controls.

Both attempts predeclare regularization `0.001`, 256 iterations, solver tolerance
`0.0001`, maximum position error `0.01`, maximum frame angle `0.1` radians and
bending weight `0.001`. The Y displacement bound is `1.0`; the original bound is
`0.1`. Their minimum selected edges are `0.15271300008101268` and
`0.06796725619268956`, respectively; both radii satisfy the unchanged ten-edge
normalization bound. These are newly authored reconstruction limits, not relaxed
versions of the older finishing controls.

## Recorded outcomes and binary scope

| Check | Status |
| --- | --- |
| Original model-only planning | Rejects: reference frames disagree at a shared refined corner |
| Original explicit CPU and Apple M5 Pro/Metal configured wrappers | Same read-only fit-inspection and private-prepare rejection; geometry/revision remain unchanged |
| Original candidate 2,890-sample fidelity gate | **Unexecuted**: no reconstruction candidate was accepted |
| Independent Y preliminary model/CPU/Metal fit attempts | **Cancelled as a superseded solver**, without publication or a gate result |
| Final corrected solver original model diagnostic | Same pre-solver shared-corner frame rejection; exact source and authored f64 controls unchanged |
| Final coupled Y private model diagnostic | Timed out at a 1,800-second wall budget assigned during the run before any result; no model response, cage or CC1 output |
| Final coupled Y CPU/Metal configured workflows | Both timed out waiting 1,800 seconds for read-only fit inspection; prepare was not reached |
| Independent Y candidate 1,156-sample fidelity gate | **Unexecuted** |

The completed original wrapper records use preliminary CLI SHA-256
`615473200045f7160dd9ad3373f6ab305c2ee17271198bec03bf70154d9c4280`.
The preliminary model-only probe uses SHA-256
`afa772b9ccfbc2099da75c3207890063402f4569bb52045c5cfb4d50a18a34aa`.
The final coupled model probe uses SHA-256
`91a69f6352b0a7cdf4c29e474defb539bcf06e309e4ec167444c6ea073faf49c`.
Its original-panel input comparison preserves the exact source hash and authored
operation f64 bits, and confirms the same rejection before the solver is reached.
The Metal adapter was actually initialized as Apple M5 Pro/Metal. Reconstruction
rejected during CPU planning before configured geometry recipe dispatch; this is
not successful GPU geometry evidence.

The preliminary solver was superseded after an independent unchanged moving-frame
regression did not converge. Root requested termination of the owned Y model and
CLI processes. Their retained status is `cancelled_superseded_solver`; it is neither
a geometry rejection nor a passing result. The subsequent coupled solver passes
the focused capability checks linked below. Both broad Y wrappers still exceeded
the predeclared 1,800-second response window during `precise_inspect_surface_fit`.
The driver then also exceeded its ten-second shutdown wait. These are execution
timeouts, not geometry rejection or infeasibility evidence. The raw driver reports
retain `status: unexecuted` and `stage: surface_fit_inspection`; normalized terminal
status records and verbatim terminal output establish the timeout classification.
No post-timeout state was observed, so no post-timeout atomicity claim is made.
Prepare, publication, native recovery and final subdivision were not reached.

These Y wrappers use immutable coupled CLI SHA-256
`9dfecc15e3b51bf6a1a5ff7e3b25c5b6096fde2b7ce5b82ed3a83316ee3c2012`,
before the later style-only RHS construction change. The private model probe
was assigned the matching 1,800-second wall budget while already running, before
any result (the first budget record observed 756 elapsed seconds). It was terminated
at exactly 1,800 observed seconds. Its timeout supplies no geometry
conclusion. All authored source/control payloads, solver bounds and frozen gates
are identical to the superseded attempt; input hash and f64-bit proofs are retained.

Influence is read-only CPU computation even in a Metal-configured session. The
original reports agree exactly between the two configured wrappers: 2 of 163
authored samples and 8 of 10 frozen worst-height witnesses are fully fixed. The
latter eight concern preserved, unrelated quality domains. Both selected junction
witnesses have free influence. Y's 256 authored samples and 20 independent frozen
worst-height/normal-stencil witnesses all have free influence through 241 controls.
This removes the older 30-face fixed-support witness, but **does not establish
simultaneous target feasibility, valid geometry or fidelity acceptance**.

Frozen diagnostic witnesses retain their original f64 targets. The sample contract
uses f32 barycentric coordinates, so represented diagnostic XY can differ slightly
from the frozen physical point. Invalid near-boundary hits are rejected rather than
clamped. The strict-hit proof confirms all recorded witness payloads remain exactly
unchanged and covered. These diagnostics never replace exact frozen-grid evaluation.

## Evidence

- [Original preliminary summary](original/preliminary-summary.json), with full
  compressed protocols and reports in `original/reference-preliminary/` and
  `original/metal-preliminary/`.
- `original/model/`: preliminary exact source-snapshot diagnosis.
- `original/model-final/`: final coupled-binary private diagnosis, exact input/f64
  comparison and matching pre-solver rejection.
- [Final Y summary](y/final-summary.json); `y/model-final/` contains the wall-budget
  termination record, and `y/reference-final/` and `y/metal-final/` contain raw
  reports, normalized terminal status and full verbatim terminal exception output.
- `y/model-superseded/`, `y/reference-workflow-superseded/` and
  `y/metal-workflow-superseded/`: retained partial runs and explicit termination scope.
- Per-fixture authored sources, typed operations, semantic requests, independent
  witness inputs, radius checks, frozen catalogs and input hashes.
- [Rust and backend verification](verification.md): root-owned focused suites and actual Metal checks.
- [Focused checks](checks/report.json): six Python tests and compilation of all four
  Python drivers, executed on the host CPU. Rust checks are owned and reported by
  the root task separately.
- `drivers/` snapshots the executed workflow driver; `final-drivers/` includes the
  corrected strict-barycentric diagnostic wording and validation.

Compressed JSON must be extracted into a fresh ignored `artifacts/local/`
directory for reproduction. Recorded absolute source paths identify the original
run; replace only transport paths when extracting, preserving the recorded payload
hashes. Maintained drivers are in `scripts/`; the direct Rust probe is diagnostic
only and never supplies native recovery or GPU publication evidence.

The unchanged prior [original and Y finishing gates](../precise-junction-finishing/README.md)
remain baseline failure evidence. No rejected, cancelled or unexecuted attempt in
this package supplies a replacement gate result. A valid future candidate must
measure all original 2,890 or independent Y 1,156 samples after exactly one
subdivision pass. A second pass cannot replace either gate. No broad-fixture native
recovery, continuation, undo/redo or final CC1 lifecycle was reached. The separate
small-fixture capability tests do not supply those broad-fixture results.
