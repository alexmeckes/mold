# Mounting-plate verification

Verified 2026-10-20. Sol 6.1 agents implemented profile topology and triangulation,
closed extrusion and GPU integration, and the recorded CLI workflow. Root reviewed
and integrated the work, added consumer and persistence regressions, ran the full
suite and inspected the exported viewer. Optimization remains on hold.

## Results

- `cargo test --release --workspace`: **166 passed, 0 failed, 1 ignored**.
  The ignored test is the existing manual Metal timestamp diagnostic.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed.
- `cargo fmt --all -- --check`: passed.
- Additional debug checks: 2 workflow, 2 consumer and 8 document-review tests passed.
- One recorded [driver](driver.py) run: **68 API requests, 13 completed steps,
  3 intentional rejections, 0 unexpected failures**. See [report](report.json),
  [commands](commands.jsonl) and [responses](responses.jsonl).

The recorded run used the release CLI and actual GPU construction. Release mode
was used for correctness-test turnaround; these results make no performance or
scaling claim. The controller is deterministic Python using the JSONL API, not a
live-language-model success-rate evaluation. It uses no direct mesh APIs.

## Workflow and geometric checks

The program builds a rectangular profile with four named 16-segment circular holes,
extrudes closed thickness, bevels its exterior bottom perimeter, and assigns distinct
materials to the top, hole walls and bevel. Parameter regeneration changes width,
thickness, hole radius and hole spacing. Stale references, overlapping holes and
holes outside the plate reject; invalid parameter changes leave published state
unchanged, and valid subsequent changes recover.

Native save/reopen preserves the program and allows another thickness edit. Final
native revision is **5**. The report's `final_revision: 0` refers to the separate
OBJ-reimport document, not to a reset of the native document.

The final plate is 9 by 6 by 1.1 units, with hole radius 0.45, spacing 4.25 by 3.5,
and bottom bevel width 0.1. Its validated topology has:

| Property | Value |
| --- | --- |
| Vertices | 140 |
| Logical edges | 212 |
| Logical faces | 74 |
| Derived triangles | 292 |
| Boundary edges | 0 |
| Connected components | 1 |
| Euler characteristic | -6 (genus 4) |

Holed faces contribute `1 - hole_count` to Euler characteristic. All four
through-hole ray tests miss; the plate-center ray hits the top. Nearest-surface
checks from within the openings find the correctly materialed hole walls. Global
surface-intersection inspection reports no intersections.

The analytic volume uses regular polygon hole area, not pi times radius squared:

```
A_hole = (N / 2) * r^2 * sin(2*pi/N)
V = (W*H - 4*A_hole)*t - (b^2*(W+H) - 4*b^3/3)
N=16, r=0.45, W=9, H=6, t=1.1, b=0.1
```

Expected volume: 56.52356582743498. Observed volume: 56.5235645551048.
Absolute error: 0.000001272330180768222. This reflects represented floating-point
geometry; circles are inscribed polygon approximations.

OBJ export triangulates the holed caps because OBJ cannot encode face holes.
Reimport retains closed topology, four openings, volume and the exact set of
`(material, position, corner UV)` tuples. Logical cap identity and hole names are
retained in the native checkpoint; they are not promised by OBJ reimport.

## Viewer verification

The exported viewer visibly shows the four openings and distinct surface materials.
Selecting the top reports **68 corners · 4 holes · Material 2**, face 1958 at
revision 5. In top view, clicking within an opening clears selection, confirming
that the derived cap triangles do not fill that opening.

![Final mounting plate](viewer.jpg)

[Selected top-face evidence](top-selection.jpg)

## Evidence and scope

- [Full release test log](workspace-tests.log)
- [Strict Clippy log](clippy.log)
- [Debug workflow tests](debug-workflow-tests.log)
- [Consumer regressions](consumer-tests.log)
- [Document regressions](document-review-tests.log)
- [Native checkpoint](document.json), [program](plate-program.json),
  [OBJ](document.obj), [OBJ reimport](obj-reimport.json), [viewer](document.html)
- [API and implementation contracts](../../docs/profiles-and-holes.md)

CPU code owns boundary validation, triangulation and topology planning. GPU recipes
construct positions and corners; readback receives full validation before publication.
This milestone does not implement Boolean cuts into existing solids, curved surfaces,
general fillets, nested holes/islands or GPU profile triangulation. Unsupported
operations on holed target faces reject explicitly.
