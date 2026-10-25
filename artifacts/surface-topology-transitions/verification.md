# Generated surface topology transitions

Three bounded modeling primitives are available through Rust, JSONL, named
selection operations and parameterized programs:

- `generated_pole_patch` replaces a quad disk with a generated grid containing
  two valence-three and two valence-five interior vertices.
- `controlled_shoulder_transition` constructs a bridge or atomically replaces a
  shoulder annulus using explicit rail correspondences and row spacing.
- `tangent_junction_patch` adds three or four authored continuation frames and
  checks actual represented-triangle angles across every patch boundary edge.

The [feature guide](../../docs/surface-topology-transitions.md) records resource,
precision, field and topology limits. Optimization remains paused. CPU planning
and publication validation accompany configured recipe construction; the GPU run
uses Apple M5 Pro through Metal, without silent fallback.

## Review and contracts

Sol 6.1 agents implemented the geometry and acceptance workflow. Root reviewed
integration and final source; an additional Sol 6.1 read-only review found no
material blocker. Root fixed explicitly empty replacement selections so they
reject instead of falling through to bridge construction. Discovery now includes
the inherited `faces` role and distinguishes bridge-chart seams from continuous
replacement-annulus fields. A harness correction handles two regions covering
all source faces while still enforcing exact protected perimeter and profile
geometry; its regression test also rejects incomplete coverage.

The generated disks use fixed-boundary harmonic placement and conservative
bidirectional whole represented-surface distance certification. The tangent
operation audits finite boundary-triangle angles; it does not promise analytic
G1 continuity. Explicit free-sheet mode compares each free edge against its
original owner triangle and still checks shared edges against exterior owners.
Optional reference projection does not certify a continuous underlying surface.

New native histories require `surface_topology_transitions_v1`. The recursive
usage guard covers direct/selection requests, history and current/historical
programs. Authored scalar controls remain f64; entity references remain
revision-scoped u64. The original precision, shell source-face ceiling, source
projection bound and 64 MiB native-document limit are unchanged.

## Build and test evidence

The [workspace gate](checks/workspace-gate/summary.json) passed formatting, strict
workspace Clippy, the locked release build, **1,788 Rust tests**, and reference
and actual Metal smoke with exact complete-mesh agreement. One pre-existing
manual diagnostic remained ignored; no Rust test failed. Rust 1.98.1 and
`CARGO_PROFILE_RELEASE_LTO=off` were used.

The final discovery-only correction followed that gate. The
[catalog review](checks/catalog-correction-review.json) verifies unchanged runtime
request schemas and the three corrected contract fields. The final release build
and [eight document tests](checks/metadata-document-tests.log) passed. The final
[Python suite](checks/python-final-3.log) passed **82 tests**. Independent
[JSON Schema checks](checks/request-schema-final/summary.json) passed, including
unknown-field and direct Scalar-object rejection.

The [final CLI manifest](checks/final-cli-manifest.json) records SHA-256
`0a3db57ad7f29e076676f7a6bd8dd1af588a720d7acce75f6492e77dc32b89cd`.
The paired workflow uses this executable and the pinned prior-milestone CLI for
the unchanged baseline. The focused reference probe used the preceding build;
its only compiled difference is the documented discovery metadata correction.
Schema validity does not prove geometric feasibility: the compact JSONL example
is a recipe template that requires the driver to embed the original source
reference before execution.

## Native reference size correction

The first full-reference paired run passed both cages, shells, subdivisions and
committed spacing edits, but saving revision two rejected at the unchanged native
limit. [The rejection and exact meshes](checks/full-reference-native-limit/summary.json)
are retained. No history-pruning API exists, and baking would remove editability.

The fixture now embeds exact original source subsets: 256 faces for the pole
patch, 128 for the shoulder and 50 for the tangent patch. The full source remains
in acceptance evidence and supplies every frozen quality target. An independent
[reference review](checks/reference-compaction-review/report.json) checks exact
IDs, coordinates, represented triangles, corner fields, used-edge policies and
indexed closure, as well as the recipe-specific projection domain.

A focused checkpoint proof reproduces the original preview/discard/apply/replay
sequence and requires literal complete-mesh equality for both baseline and changed
cages. Both pass. Revision-one and revision-two checkpoints are **32,843,260** and
**65,261,803 bytes**, below the unchanged **67,108,864-byte** limit. The edited
checkpoint remains close to that cap; arbitrary additional full-history edits
are not promised to fit. An earlier diagnostic omitted preview allocator
consumption: its geometry and fields matched, but raw IDs differed. That diagnostic
is preserved separately and is not the accepted literal-equality proof.

## Same curved-panel workflow

The original 16-by-24 physical panel, source curvature, profile dimensions,
rounded/tapered endings, outlet, shell thickness 0.0625 and ten quality domains
remain fixed. The generated interior replaces 48 faces with 48, the shoulder
annulus replaces 126 with 126, and the local tangent disk replaces 33 with 32.
The tangent disk lies in the zero-depth outer shoulder adjacent to the branch;
it does not redesign the original junction floor or wall.

| Stage | Vertices | Edges | Logical quads |
| --- | ---: | ---: | ---: |
| Original finished cage | 1,069 | 2,092 | 1,024 |
| Transitioned cage | 1,068 | 2,090 | 1,023 |
| Directional shell | 2,136 | 4,268 | 2,134 |
| Subdivided finish | 8,538 | 17,072 | 8,536 |

The [original pole topology audit](checks/original-pole-topology.json) records
17 extraordinary interior vertices with maximum valence 16 in the old fill.
The generated fill has four extraordinary interior vertices with maximum
valence five. This is a topology result, not proof of improved surface quality.
The shoulder replacement has six interior three/five pairs.

The independent [shell audit](checks/final3-shell.json) checks every represented
vertex offset exactly and retains the original signed-volume tolerance. The
24-edge tangent boundary audit covers 20 shared and four free edges; its maximum
angle is 0.0170001812 radians against the authored 0.25 bound. The independent
[guide audit](checks/independent-tangent/report.json) checks all three physical
continuations at extent 0.5 within the original per-coordinate precision bound.
A smaller tested extent rejected at the existing precision guard; that guard
was not relaxed.

[Visual review](review/README.md) includes final Metal cage, wire and shaded
captures. Long, skewed quads remain. These views do not establish global
smoothness or continuous extrema.

## Recovery result

The final paired run passes preview/discard without publication, idempotent replay,
physical parameter-change witnesses, invalid-edit rollback of the complete native
payload except allocator advancement, exact undo/redo, native reopening with
parameters intact, and deriving the full shell/smooth finish from both saved
cages. Baseline reopened finish geometry matches a fresh full-recipe derivation.

| Editable checkpoint | CPU reference bytes | Metal bytes |
| --- | ---: | ---: |
| Baseline | 32,843,260 | 32,847,420 |
| Changed row spacing | 65,261,803 | 65,270,123 |

Every checkpoint stays below 67,108,864 bytes. These results establish editable
cage-plus-recipe persistence; they do not promise that arbitrary longer histories
or saved high-detail derived histories fit the bound.

## Exact backend and export comparison

[The complete paired workflow](workflow/summary.json) reports structural acceptance.
All **12 complete mesh pairs and 12 GLB byte pairs** match between explicit CPU
reference and actual Metal recipe construction. The [independent Khronos check](checks/final-gltf-validation.json)
validates all **24 GLBs with zero errors and zero warnings**. Each export also has
a decoded GLB-to-mesh geometry check from the same revision.

[Retained-file readback](checks/retained-readback.json) verifies every archived
workflow/probe file against its original and retained hashes, rechecks all backend
pairs, confirms the original ten baseline metric rows exactly, and checks all
three variants' full coverage, protected physical faces and native bounds.
[The retention manifest](workflow/retention.json) records 305 source files retained
losslessly, using deterministic gzip for large JSON; original bytes total
1,630,852,694 and retained source-file bytes total 130,210,838.

The [final tangent-patch comparison](checks/final-tangent-patch/report.json)
requires unchanged authored guide controls, exact original reference subsets and
exact coordinate-mapped oriented topology, diagonals, corner fields and edge
fields. Its output matches the independently audited standalone patch, so the
three physical guide proofs transfer to both final default cages. This does not
transfer a continuous-curvature guarantee or a proof for arbitrary parameter edits.
The [baseline comparison](checks/final-cage-reference-equivalence.json) and
[edited-cage comparison](checks/final-edited-reference-equivalence.json) separately
confirm literal full-reference versus compact-reference mesh equality on both
backends.

## Fixed quality results

All three finite open-subdivision variants use the same ten physical 17-by-17
grids, original source, target functions and coordinate frame: **2,890 of 2,890
samples**, with none moved or removed. The old finished cage is the baseline.
This quality geometry is the prescribed open finite subdivision, not the closed
shell used by the shaded viewer. The two same-named junction regions have distinct
legacy and independent target families and remain separate.

Each table entry is **baseline → default topology → edited spacing**. Height is
in model units and normal error in degrees. All mean/RMS/worst height and normal
errors, finite normal variation and per-metric regressions remain in the full
[quality comparisons](workflow/summary.json).

| Target family and region | Height RMS | Worst normal error (°) |
| --- | ---: | ---: |
| Legacy: border floor and walls | 0.01205055 → 0.01205122 → 0.01205122 | 12.79384 → 12.79384 → 12.79384 |
| Legacy: rounded convex turn | 0.01691773 → 0.01694724 → 0.01694724 | 15.87514 → 15.87514 → 15.87514 |
| Legacy: rounded concave turn | 0.01180932 → 0.01180945 → 0.01180945 | 11.02078 → 11.01715 → 11.01715 |
| Legacy: shared branch junction | 0.06736006 → 0.06736006 → 0.06736006 | 45.27192 → 45.27192 → 45.27192 |
| Legacy: straight groove floor and walls | 0.02490598 → 0.02487158 → 0.02486204 | 8.90227 → 8.90227 → 8.90227 |
| Independent: incoming profile | 0.01923792 → 0.01923792 → 0.01923792 | 17.17386 → 17.17386 → 17.17386 |
| Independent: zero depth interior | 0.00278002 → 0.00188017 → 0.00188017 | 0.94839 → 0.64489 → 0.64489 |
| Independent: shared branch junction | 0.01486189 → 0.01486186 → 0.01486186 | 15.06803 → 15.06803 → 15.06803 |
| Independent: rounded ending | 0.02311103 → 0.02310548 → 0.02310798 | 23.60971 → 23.64337 → 23.63221 |
| Independent: tapered ending | 0.02032338 → 0.02038547 → 0.02038161 | 21.42293 → 21.49734 → 21.46298 |

The independent zero-depth interior improves height RMS **0.002780023 →
0.001880169**, normal RMS **0.387708° → 0.305313°**, worst normal error
**0.948391° → 0.644886°**, and normal-variation RMS **0.049207507 → 0.025310595**
radians/unit. Both spacing variants share these interior results.

Junction normal-variation RMS changes only **1.319924734 → 1.319548708**
radians/unit (about 0.0285%), while its worst variation remains **4.434288595**.
Worst junction height and normal errors are unchanged. Junction normal RMS
increases **12.893386° → 12.894767°** against the legacy target and
**5.217898° → 5.221310°** against the independent target. There is no meaningful
general junction-waviness improvement demonstrated here.

Other regressions include convex-turn height RMS, rounded-ending worst normal
error and tapered-ending height RMS/worst normal error. Edited spacing changes
some ending metrics but does not eliminate these tradeoffs. The result establishes
bounded editable topology primitives and a local interior quality improvement;
it is not blanket smoothing, automatic retopology, analytic continuity, a
limit-surface quality result or a performance advantage.
