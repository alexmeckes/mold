# Curve-driven editable walkway verification

**Passed:** both frozen variants on explicit CPU reference and actual Apple M5 Pro
/ Metal, with exact source mesh content, entity IDs, assemblies and GLB bytes.
The [feature guide](../../docs/curve-driven-modeling.md) and
[program fixture](../../docs/examples/curve-driven-modeling/program.json) describe
the bounded authoring API. Optimization remains paused.

The fixture combines a shared cubic path, swept deck/handrails, an authored
trim/split/reversed rail opening, repeated posts, named-profile lofted/repeated
supports and a closed four-cubic curb/seal. Changing `bend: 1 -> 1.4` and
`rail_size: 0.06 -> 0.075` regenerates dependent coordinates. The unrelated sweep
keeps exact coordinates, connectivity, attributes and placement under fresh
allocation-ID offset **2508**. Components remain separate; this does not establish
welded contact, continuous-curve regularity or general collision clearance.

The [frozen run metadata](workflow/run-metadata.json) records **940 source hashes**,
the release executable hash and the unchanged **0.0002** position/volume bounds
before the first native request. The driver verifies all hashes again at exit.
The [summary](workflow/summary.json) records exact executor agreement.

| Independent check | Result |
| --- | --- |
| Cubic source/trim/split/reverse/closed f64 diagnostics | Pass, fixed 1e-12 position/tangent/length bound; closed length includes seam chord |
| Every sampled station, section and planar frame | Pass; maximum position error **7.735498286365328e-6** |
| Swept planar volumes and affine-section loft volume integral | Pass; maximum volume error **2.3228323956236974e-6** |
| Oriented edge incidence, component counts, Euler characteristics | Pass; closed curb has one component, no boundary and Euler characteristic zero |
| Right-post longitudinal opening clearance | Pass; baseline **0.2543548583984374**, changed **0.24174346923828116**, fixed minimum 0.2 |
| Sampled deck/post and deck/support vertical gaps | Pass; fixed authored 0.015 and 0.025 relations |
| Deliberate 0.01 vertex displacement | Rejected for every part in both variants/executors |
| Presentation frames | Every resolved frame matches nearest-even f32 of untouched authored f64, with exact axis basis; source Y becomes model Z |
| Actual GLB root and instance matrices | All four pass [independent matrix checks](workflow/glb-presentation-checks.json); exporter root maps model Z to glTF Y |

Each executor/case report records private preview publication, idempotent replay,
replacement regeneration, live undo/redo and replay after save, exact current-state
native reopening and GLB export. Current-state copies intentionally retire history;
focused document/native tests separately cover full-history recovery, future
parameter edits, stale/retired requests and invalid-edit atomicity. The source
geometry remains Y-up. One rigid assembly rotation `(x,y,z) -> (x,-z,y)` makes
presentation Z-up; the existing GLB root conversion presents glTF Y-up. No source
control was changed for this presentation correction.

| Focused verification | Retained evidence |
| --- | --- |
| 7 authored-curve model tests; 2 closed-sweep tests including holed full-turn seam/attributes | [model](checks/model-tests.log), [closed/holed](checks/model-holed-tests.log) |
| 5 curve-driven + 5 existing shared-resource document tests | [final checked-lowering run](checks/document-tests-checked-lowering.log) |
| 2 focused native tests + historical-prefix and capability-order tests | [native](checks/native-tests.log), [prefix](checks/native-prefix.log), [order](checks/native-order.log) |
| 2 CLI schema/diagnostic tests | [CLI](checks/cli-tests.log) |
| 2 final actual Metal GPU tests, including shared edit and nonplanar closed cubic | [GPU](checks/gpu-final.log): 2 passed in 54.12 seconds |
| Final full Python discovery: 311 tests | [Python](checks/python-final.log) |
| Format, strict workspace Clippy, release build and reference protocol smoke | [quick summary](checks/quick/summary.json), [quick log](checks/quick.log) |

The early quick run's Python step contains 310 tests; the later final 311-test run
includes the added nearest-f32 presentation-frame regression. The initial Clippy
attempt failed type-complexity lints; [its log](checks/clippy-1.log) and the
[passing correction](checks/clippy-2.log) are both retained. Final quick Clippy
also passes. Release build/tests use `CARGO_PROFILE_RELEASE_LTO=off`, preserving
repository profiles. The full workspace runtime suite was not rerun.

[Development evidence](development/README.md) retains the earlier failed closed-frame
oracle assumption, corrected bounded measurements, five-to-four right-post design
change and baseline-only source checks. Those attempts precede source freeze and
the final presentation correction. Earlier debug GPU execution also passed, but
the final acceptance above uses the final release fixture and final GPU tests.

Visual review was unavailable: computer-use inventory returned no browsers and
reported “Local browser use is disabled in Work settings.” No visual acceptance is
claimed. Inspect the retained assembled viewers and GLBs:

- [GPU baseline viewer](workflow/gpu/baseline/full-viewer.html), [GLB](workflow/gpu/baseline/full.glb)
- [GPU changed viewer](workflow/gpu/changed/full-viewer.html), [GLB](workflow/gpu/changed/full.glb)
- [Reference baseline viewer](workflow/reference/baseline/full-viewer.html), [changed viewer](workflow/reference/changed/full-viewer.html)

Reproduce in a fresh ignored directory from the repository root:

```sh
python3 scripts/verify_curve_driven_modeling.py --mode both --out artifacts/local/new-curve-driven-run
CARGO_PROFILE_RELEASE_LTO=off cargo test --release -p mesh-gpu --test curve_driven -- --nocapture
```
