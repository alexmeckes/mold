# Precise solid detailing verification

Optimization is paused. The [final paired workflow](summary.json) passes all five
cases on explicit CPU reference and actual Apple M5 Pro / Metal. It checks bounded
planar pockets, parallel-exit openings, integrated pads and physical detail/rim
chamfers, including the original enclosure's combined wall/height/draft cycle.
The original fixture coordinates, authored arithmetic, fixed mounting domains and
2e-6 position/volume gates remain unchanged.

| Case | Baseline expected volume | Changed expected volume | Worst canonical volume error | Worst decoded GLB position error |
| --- | ---: | ---: | ---: | ---: |
| triangle-pocket | 396.934895833 | 395.727333333 | 1.137e-13 | 2.384e-07 |
| triangle-through | 383.934895833 | 383.427333333 | 5.684e-14 | 2.384e-07 |
| triangle-pad | 402.940104167 | 403.948666667 | 1.137e-13 | 2.384e-07 |
| quad-pocket | 398.950520833 | 398.329833333 | 1.705e-13 | 2.384e-07 |
| enclosure | 134.795669271 | 171.6557435 | 1.705e-13 | 3.725e-07 |

Both executors agree exactly on all stage meshes/IDs, attributes, named roles,
immutable sources, GLB bytes and normalized requests. Baseline restoration is
exact by geometry/field/output membership despite fresh IDs. Independent checks
cover prism/frustum and rim-band volumes, authored coordinates, oriented closed
edge incidence, connected vertex fans, Euler characteristic, materials/colors,
valid UV charts, role partitions and physical wall/chamfer loops. Decoded GLB
triangles retain represented winding/connectivity and the frozen position gate.
Exported f32 volume remains a separate diagnostic; some exported volumes exceed
the canonical 2e-6 volume gate and do not count as canonical fidelity acceptance.

The enclosure keeps a connector opening, recessed label, two attached mounting
pads and outer rim chamfer. Its boss targets remain `floor.triangle_30`
(outer corners 5/0 and hole corner 0) and `floor.triangle_3` (outer corners 1/2/3)
at both source parameter sets. Source-only private previews verify those exact
normalized corner domains. Cap triangle numbers are sparse combinatorial ranks,
so changes in triangulation emission order cannot silently reassign a target.

The coupled source/detail/rim update is one bounded `edit_batch` with the original
six individual parameter payloads. Each batch regenerates the full stack once;
individual action semantics are unchanged. Complete history remains retained.
All final checkpoints stay within 67,108,864 bytes; the largest is 25,092,680 bytes.
Returned checkpoints reopen and save byte-identically on both executors. Recovery
also checks preview privacy, discard, commit, replay, invalid apply/prepare
atomicity, changed-state reopening, continued edits and undo/redo.

[Focused checks](checks/publish-coverage-summary.json) pass 56 Rust tests, strict
release workspace/all-target Clippy, eight old precise profile checkpoint
reopenings with exact native bytes, and reference/actual-Metal smoke. The
[current Python log](checks/python-tests.log) records 363 passing tests; the
[seven-request example](example-report.json) passes explicit reference execution.
The full workspace runtime suite was not rerun. CPU topology planning, native
validation/inspection and export remain CPU work; actual GPU recipes construct
geometry before CPU publication validation. No performance or cross-backend claim
is made, and earlier ordinary-f32 and original-panel/Y fidelity gaps remain open.

The [static decoded-export preview](viewers/enclosure-preview.png) was reviewed by
the coordinating agent separately from the numerical checks. Its
[renderer and input hashes](viewers/provenance.json) record the two-view,
baseline/changed provenance. The self-contained [baseline](baseline-viewer.html)
and [changed](changed-viewer.html) viewers embed only decoded GPU GLB triangles.
Their display palette is illustrative. Browser visual acceptance and material/UV
appearance acceptance are unexecuted.

Earlier attempts are preserved with their status distinctions:

- [Pad winding](attempts/pad-winding.json): pads initially rejected oriented-edge incidence; production winding was corrected and independent outward-normal tests pass.
- [Triangle role order](attempts/triangle-role-order.json): a valid fixed mounting domain was reassigned by geometry-dependent triangle emission order; sparse normalized-corner ranks fix the names without changing geometry or footprints.
- [Provenance oracle](attempts/provenance-oracle.json): the verifier incorrectly expected one chain for six individual actions. It now checks every chain against retained commands, including batch and reset/backend negative controls.
- [Sequential return size](attempts/sequential-return-budget.json): exact baseline geometry returned, but saving exceeded the unchanged 64 MiB cap. The typed batch API solves this by retaining one complete regeneration per coupled action; no history was pruned or limit raised. The [publish-binary batch return probe](checks/batch-return-probe.json) saves/reopens 25,090,790 bytes exactly.

The sequential reference preflight was intentionally interrupted after that
separate resource rejection; its terminal shutdown timeout is not a new geometry
result. The later batch reference preflight passes fully, but final acceptance
comes from the publish-binary paired run linked above. Early winding/role-order
attempts retain exact diagnostics and metadata where available, but their full
historical source bytes were not snapshotted; no full historical-source
reproducibility claim is made. Later failed/source snapshots are preserved in the
archive where captured.

[Runtime metadata](metadata.json) pins executable SHA-256
`cecaba05121be1aa5735ea2258ef9b495673014dd6d7db142d4d4d3fd006a8cf`, Git base `9536ee24bd460c552b7bb1f84767af290e60b3f0`,
1355 source hashes and the original fixture manifests. The
hash scope is `crates/`, `scripts/`, `docs/`, Cargo manifests/lock and the pinned
toolchain file. All hashes were verified before/after the final run. The
[source overlay index](source-snapshot-index.json) binds 22 modified/untracked
source files captured at launch to that metadata. Git base plus the archived
`source/` overlay reconstructs the attempted implementation. The
[post-run audit](checks/post-run-source-audit.json) records eight Markdown-only
acceptance updates and unchanged Rust/Python/examples/config, executable and
fixtures. No executable is retained.

The [lossless evidence archive](workflow-evidence.tar.gz) is 9,982,025
bytes, with 213 indexed members and 149 distinct
content blobs. Byte-identical files use standard tar hardlinks. Every regular
member and hardlink target passed independent streaming SHA-256 readback; see
[archive-index.json](archive-index.json) and the coordinating agent's
[independent archive audit](checks/root-archive-audit.json). It contains full final protocol traces,
normalized requests, all baseline/changed/returned precise checkpoints (including
canonical meshes, fields, source and history), GLBs, source overlays and useful
failure/check traces. Duplicate pretty protocol and stage mesh/report JSON are
omitted where checkpoints/summary retain the same information.

Complete raw task-local inputs are separately preserved under ignored
`artifacts/local/precise-solid-detailing-archives-20261030/` as
`attempts-and-checks.tar.xz` and `accepted-workflow.tar.xz`. Its `archive-index.json`
records streaming SHA-256 readback for every member. The adjacent
`prune-manifest.json` lists only this task's captured files, with hashes and
explicit usable-output exceptions; the archiver deletes nothing. These local
forensic archives are optional and are not required to audit the committed
acceptance evidence above. The coordinating agent independently verified both archives
and every candidate file before removing 2,012 redundant task-local files
(4,678,369,212 logical bytes; 4,699,676,672 allocated bytes reported before
unlinking). See the [cleanup audit](checks/root-prune-audit.json). Usable retained
outputs and prior evidence were preserved.

Extract into a fresh directory to inspect the exact checkpoints and requests:

```sh
mkdir artifacts/local/my-detail-evidence
tar -xzf artifacts/precise-solid-detailing/workflow-evidence.tar.gz -C artifacts/local/my-detail-evidence
```

The optional static-preview renderer uses installed NumPy and Pillow; neither is
an acceptance dependency. It requires explicit input/output paths and refuses an
existing output. A fresh rerender matched the retained PNG byte-for-byte:

```sh
python3 artifacts/precise-solid-detailing/viewers/render_export_preview.py --glb-dir artifacts/local/my-detail-evidence/workflow/gpu/enclosure --out artifacts/local/my-detail-evidence/preview.png
```

For a new run, use the current [driver](../../scripts/verify_precise_solid_detailing.py)
and a fresh ignored path, preserving all recorded outputs:

```sh
python3 scripts/verify_precise_solid_detailing.py --mode both --out artifacts/local/my-solid-details
```
