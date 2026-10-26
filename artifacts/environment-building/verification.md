# Coupled building and assembly clearance verification

Date: 2026-10-26. Parent revision: `a3584a9`. Optimization remains paused.
Implementation used Sol 6.1 agents; the primary agent reviewed the geometry and
API, corrected findings, and ran the combined workflow and browser review.

## Execution boundary

Building controls are a Python authoring layer that emits existing native
programs and separate assembly manifests. They are not a new Rust building
operation or native `set_parameters` graph. Recipe regeneration replaces the
program; document publication and the external manifest are not one atomic asset.

The new Rust `inspect_assembly_clearance` command is read-only and always CPU
diagnostic, including in GPU-configured sessions. Exact predicates and rational
feature calculations operate on represented f64 placed triangles. The final
scalar distances are approximate; ambiguity never counts as a clear pair.
GPU modeling remains CPU planning/validation with GPU recipe construction.

## Final checks

The [final quick runner](checks/final-quick/summary.json) passes formatting, all **203 Python
tests**, strict workspace Clippy, release CLI build and reference protocol smoke.
The Python total includes **24 environment tests**. All commands use the pinned
Rust toolchain; release checks use `CARGO_PROFILE_RELEASE_LTO=off` and the committed
lockfile. No engine optimization or performance claim is part of this change.

**33 focused Rust tests pass:** [12 model integration and 3 private regressions](checks/model/commands.json),
executed by the Sol 6.1 geometry agent on CPU; [2 CLI integration tests](checks/cli-final/test.log),
executed by the primary agent, include explicit reference clearance discovery/read-only
checks and actual GPU/reference agreement. The primary agent also reran all
[12 model integration tests](checks/exact-gap-final/test.log) after tightening the
thin-triangle regression to require distance exactly 1 and a definite failed
clearance, rather than allowing indeterminacy. This is a repeat, not 12 additional
distinct tests. After the shader correction, the primary agent also ran
[16 GPU tests across 11 suites](checks/gpu-regressions/test.log), covering ordinary
recipes, primitives, constructors, sweeps, curved edits, extrusion, profile solids,
repetition, subdivision and game attributes on actual Metal. The focused shader
test appears in that total once. The combined workflow is the separate fixture
acceptance gate.

The [final-binary old-door regression](old-door-final/report.json) reproduces
the original jamb contact with unchanged document state. Its protocol is retained
compressed; the earlier discovery probe is separately labeled preliminary.

The first post-shader quick check hit an existing subprocess-deadline test timing
failure under concurrent compilation: its child had not emitted the expected
partial byte before the deadline. [The failed runner log](checks/quick-timing-failure/runner.log)
is retained. The unchanged full Python suite passes on rerun in the final quick
check. No deadline, geometry guard or comparison was loosened.

## Accepted three-case workflow

The primary agent ran:

```sh
python3 scripts/check.py quick --out artifacts/local/environment-building-final-quick
python3 scripts/verify_environment_building.py --out artifacts/local/environment-building-final-3 --mode both
```

[The final summary](summary.json) reports explicit-reference CPU and actual
**Apple M5 Pro / Metal**, using binary SHA-256
`33c863618da20241ca8e6a12678df93d101f77ad4dbd4e7cf3f0cbcb131f6209`.
All three source meshes, all six GLB byte streams and the complete per-case
verification reports agree exactly between executors. The sloped case passes
the same exact-comparison gate that failed before the shader correction.

| Case | Parts | Instances | Displayed triangles | Entry steps | Tree anchor XY |
| --- | ---: | ---: | ---: | ---: | --- |
| Baseline | 43 | 155 | 4,530 | 1 | 4.8, 3.8 |
| Resized | 43 | 154 | 4,486 | 1 | 5.8, 4.5 |
| Sloped | 47 | 156 | 4,446 | 5 | 5.8, 4.5 |

The unchanged controls enlarge width/depth from 6/4.5 to 7.5/5.5, raise wall height
from 2.76 to 3.26, increase pitch from 0.5 to 0.65, and change window width/spacing
from 1.2/3.6 to 1.4/4.6. The final case adds slopes 0.08/0.04. Its level floor is
0.665 above the world origin, with five entry rises of approximately 0.15636.
The original tree anchor fails five requested pairs for the resized house;
the next authored anchor passes. All attempts are retained in the case reports.

The driver verifies:

- Analytic foundation corners/volume, level top, roof centerlines, window openings,
  sloped ground vertices and supported level stair treads/rise limits.
- Closed, consistently oriented, positive-volume individual parts.
- Nine finite doorway probes, plus all 65 door/cottage clearance pairs at both
  authored poses; all 90 tree/shell pairs pass at the selected anchor.
- Private prepare/commit, idempotent request replay, replacement, undo/redo,
  native reopening, and exact mesh/assembly recovery.
- Unchanged meshes/revisions after read-only queries and failed diagnostics.
- GLB structural checks, reusable meshes, named instances and exact CPU/Metal bytes.

The position tolerance remained 0.0002; foundation volume error must stay below
0.001. Source coordinates, controls, frozen pair policy and exact executor
comparisons were not rounded or relaxed. Final [source hashes](source.sha256.json)
and [verified compressed records](archives.json) are retained. GPU checkpoints
contain the accepted native history; reference checkpoints are reproducible from
the same controls and exact source agreement. Protocols retain original run paths;
use the driver with a fresh output directory rather than replaying those paths.

The primary agent reviewed the accepted geometry in the browser, including the
resized open door from the front and the sloped isometric scene. The six case/pose
buttons work. See [preview](preview.png) and [open doorway](open-door-front.png).
Both documented building authoring CLI examples also [emit valid JSON](checks/doc-examples/commands.json).

## Review corrections

- The frozen full-scene comparison caught five sloped-ground vertices that
  differed by about 3e-8 between CPU and Metal, despite both individual geometry
  gates passing. [Exact pre-fix differences](checks/gpu-rounding-before-fix/report.json)
  and a [failing GPU regression](checks/recipe-rounding/before.log) are retained.
  The ordinary shader now uses the existing precise shader's runtime-zero bit
  materialization pattern at f32 multiply/add boundaries. The unchanged CPU
  oracle, source coordinates and targets remain authoritative; nothing is
  rounded after construction. The [focused Metal regression](checks/recipe-rounding/after.log)
  now agrees bitwise on the original slope points and weighted cancellation.


- The old cottage's 90-degree-open door intersects its jamb. Earlier retained
  doorway rays did not test this contact. The new recipe narrows the leaf and
  moves its hinge, preserving a real gap; prior cottage evidence is unchanged.
- Near-parallel edge distances and thin-triangle projected region calculations
  could overestimate a gap. The accepted thin-triangle regression reproduces a
  false pass before the fix: actual gap 1, reported 1.0307764064, threshold 1.005.
  [Failed regression evidence](checks/thin-triangle-before-fix/test.log) is kept.
  The final inspector uses exact feature classification and rational squared
  feature metrics before scalar conversion. The shared nearest-point query is
  unchanged; this correction is local to assembly clearance.
- Local closed-solid certification alone is insufficient at huge translations.
  The inspector rejects world triangles that collapse or acquire illegal
  self-contact, including a nested-shell regression at 2^54.
- A partly buried tread on a steeper cross-slope now rejects. Site bounds also
  reject excessive stair counts, flights outside the yard, and missing approach
  space. The three authored workflow controls and acceptance tolerances did not
  change to accommodate these fixes.
- The workflow now reads the loaded document revision instead of assuming that
  native reopening increments the current revision. The preliminary run stopped
  at its resulting stale-revision rejection; it is not the accepted full run.

## Limits

The scene is an assembly with intentional overlaps at timber, fence and branch
joints, not a mesh union. Tree clearance covers 90 explicit pairs against the
roof/side/back shell, not every scene pair. Door clearance covers the closed and
90-degree-open endpoints against 65 other cottage instances; no continuous swept
motion is certified. The three tree anchors are an explicit ordered policy,
not automatic packing. Clearance is bounded by the published API work limits.

The foundation conforms to an authored plane and its top remains level. Props
use ground anchor heights, not automatic full-surface terrain fitting. The site
has no arbitrary terrain, procedural species system, wind, finished interior,
texture authoring, LOD or game-physics output. Windows remain colored inserts.

GLB checks cover structure, instance names and mesh reuse. The browser renders
kernel-derived source triangulation through resolved assembly frames; it is not
an independent GLB importer. No Khronos validator or external game-engine import
was run. The full workspace runtime suite was not rerun. Existing profile-solid
precision and surface-fitting acceptance gaps remain unresolved.
