# Revolve and flanged-bushing verification

Verified 2026-10-20. Sol 6.1 agents implemented geometry, document/GPU integration,
and CLI workflow fixtures. Root reviewed and integrated the work, added independent
regressions, ran the release workspace suite, and inspected both exported viewers.
Optimization remains paused.

Final validation: **185 tests passed, 0 failed, 1 ignored** in
`cargo test --release --workspace`. The ignored test is the existing manual Metal
timestamp diagnostic. Strict workspace Clippy (`-D warnings`) and formatting
checks passed. The five independent model review tests also passed separately.

## Recorded final workflow

The final [report](report.json) records **53 JSONL requests, 12 completed steps,
2 intentional rejections and 0 unexpected failures** on **Apple M5 Pro / Metal**.
Actual GPU construction is required; the driver rejects the explicit reference
backend. See [commands](commands.jsonl), [responses](responses.jsonl) and
[driver](driver.py).

The six-corner source section produces a bore, flange, body and shoulder. Named
surface outputs select the correct material after radius and height edits. The
workflow rejects a stale reference and an axis-crossing parameter edit, verifies
atomic failure, recovers, saves/reopens, edits again, and exports native/OBJ/viewer
artifacts. OBJ reimport preserves topology, volume, the open bore and the exact set
of `(material, position, corner UV)` tuples. A 180-degree parameter change then
produces a separately saved solid with two closed end caps.

The full bushing is native revision **4**; the partial bushing is revision **5**.
The separate imported OBJ document begins at revision 0. All final dimensions are
in model units: bore radius 0.55, flange radius 2.2, body radius 1.45, flange height
0.4, total height 2.4. Both use 16 angular intervals.

| Check | Full 360 degrees | Partial 180 degrees |
| --- | ---: | ---: |
| Vertices | 96 | 102 |
| Edges | 192 | 198 |
| Logical faces | 96 | 98 |
| Derived triangles | 192 | 200 |
| Boundary edges | 0 | 0 |
| Components | 1 | 1 |
| Euler characteristic | 0 (genus 1) | 2 (genus 0) |
| Analytic faceted volume | 16.57784629005569 | 8.451312749738676 |
| Observed volume | 16.57784709030716 | 8.451313093677411 |
| Absolute volume error | 8.003e-7 | 3.440e-7 |

Through-bore rays miss both solids. Nearest-point queries find the correct bore
and body materials; bore distances match the polygonal apothem. Global intersection
inspection reports no intersections. A partial turn with 16 intervals has finer
angular sampling than half a full turn with 16 intervals, so its faceted volume is
not exactly half the full result. The analytic formula is in [the operation
documentation](../../docs/revolve.md).

## Review findings and fixes

Root review found two issues and required fixes before completion:

1. Each swept profile edge has a separate UV chart. All shared edges with differing
   endpoint UVs now receive seam flags, including cap borders and angular edges.
2. A distant origin on the same oblique axis caused f32 offset cancellation while
   still producing a structurally valid mesh. For direction `[3,4,0]`, moving the
   origin to `[300000,400000,0]` displaced one coordinate by 0.015625. The
   [original failing regression](axis-origin-before-fix.log) is retained.

The numerical fix canonicalizes the axis origin near the profile, computes the
offset in f64 from the rounded matrix, and checks ordered f32 recipe evaluation
against independent f64 Rodrigues rotation about the requested axis. Error above
`2e-6 * profile_extent` rejects. This is a numerical eligibility check, not an exact
arithmetic or cross-backend GPU proof. Exact dyadic pole classification and full
readback geometry validation remain separate checks.

Independent model and actual GPU regressions now exercise equivalent distant
origins, oblique axes, reversed winding, negative radial sides, a tiny bore that
must not collapse to poles, unchanged unrelated geometry, and partial turns with
shared poles. Accepted distant-origin results must match independent expected
positions and volume; unrepresentable inputs may explicitly reject.

There were **two recorded bushing runs, both successful**. The first was completed
before the additional numerical regression found the distant-axis bug. It is
preserved under [attempt-1](attempt-1/report.json). The final run above was rebuilt
and recorded after the fix; no failed workflow attempt was discarded.

## Visual verification

The full-turn viewer shows the flange, body, shoulder and open bore. The partial
viewer shows the exposed bore and both cap boundaries. Selecting a cap reports
face 1759, revision 5, **6 corners · Material 0**.

![Full bushing](viewer.jpg)

![Capped partial bushing](partial-viewer.jpg)

[Axial bore view](bore-view.jpg) · [Cap selection](cap-selection.jpg)

## Reproduction and evidence

```sh
cargo build --release -p mesh-cli
python3 artifacts/flanged-bushing/driver.py
cargo test --release --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

The driver refuses to overwrite an existing report; archive prior output before
rerunning. This is deterministic API acceptance, not a live-model success-rate or
performance benchmark. Release mode is used for test turnaround, with no algorithm
optimization or performance claim.

- [Workspace tests](workspace-tests.log), [Clippy](clippy.log), [format check](fmt.log)
- [Independent numerical review tests](review-tests.log)
- [Native full solid](document.json), [full OBJ](document.obj), [full viewer](document.html)
- [Native partial solid](partial.json), [partial OBJ](partial.obj), [partial viewer](partial.html)
- [Editable program](bushing-program.json), [OBJ reimport](obj-reimport.json)

The implementation is limited to isolated single-boundary profiles, 3–64 angular
intervals, positive angles up to 360 degrees, and the stated axis-contact/numerical
contracts. Sweeps, lofts, general Booleans, holed-section revolve and smooth curved
surfaces remain future work. CPU topology planning and triangulation plus GPU
recipe construction and full readback validation remain the execution path.
