# Angled modeling verification

October 21, 2026. Optimization remains paused. The published modeling path still
uses CPU topology planning/exact clipping, actual GPU recipe construction, readback
and full validation. The tested adapter is Apple M5 Pro / Metal.

## Implemented and reviewed

- `boolean_solid`: concave source **and operand**, with exact shell certification;
  legacy `boolean` remains convex-only. Both general inputs allow 2048 vertices,
  faces and triangles; named body storage and face-role bounds were updated too.
- `plane_cut`: exact oriented-plane splitting, either side or explicitly separated
  halves, optional caps, exact cap-hole nesting and semantic side/cap outputs.
- `face_feature`: planar face frames and coplanar fragment selections; counterbore,
  countersink and boss placement. A single connected cutter handles head/shaft
  recesses; frame and anchor calculations are audited before f32 publication.
- `fillet_edges`: connected orthogonal convex chains/cycles with shared cylindrical
  miters and planar end treatments. Complete spherical networks remain a separate
  operation. No arbitrary-valence or concave rounded joins are claimed.
- Rust/JSONL APIs, parameterized programs, 42 operation contracts, generated schemas
  and `angled_modeling_v1` native capability guards across current state/history and
  retained abandoned requests.

Review found and fixed premature f32 frame conversion, an unaudited anchor/offset
conversion, stale convex-only named-body capacity, and single-face placement targets
that broke after an earlier Boolean split. No tolerances or clipping work budgets
were relaxed. No optimization experiment or performance comparison was added.

## Final checks

**316 passed, 0 failed, 1 ignored** across every workspace crate. The ignored test is
the pre-existing manual Metal timestamp diagnostic. Final verification ran the two
disjoint package sets in parallel:

```sh
cargo test --release -p mesh-cli
cargo test --workspace --release --exclude mesh-cli
```

[CLI log](validation/cli-final.log): 36 passed. [Other crates](validation/kernel-final.log):
280 passed, one ignored. [Strict Clippy](validation/clippy-final.log), formatting,
[release build](validation/build-final.log), schema validation and local documentation
links passed. The [initial integration attempt](validation/workspace-attempt-1.log)
exposed legacy test fixtures retaining the new capability while stripping old flags;
those fixtures now correctly construct their historical capability prefixes.

## Combined duct workflow

[Program](duct-program.json) · [GPU report](verified/report.json) ·
[Editable native file](verified/document.json) · [OBJ](verified/duct.obj) ·
[Interactive viewer](verified/viewer.html)

The source has a hollow rectangular sweep, explicit planar-wall dissolve edits,
an oblique capped trim, a partially rounded mounting flange, a concave L-notch,
airway opening and two countersinks on the sloped face. The notch is cut before
joining the duct and making the holes. This ordering fits the existing exact work
budget. Native output roles retain the fillets, both countersink walls and notch walls.

The flange is sheared after rounding, so its roundover becomes elliptical. The
subsequent face-local countersinks use circular samples in the new face frame.
Countersinks deliberately use **four segments**, and fillets use **two segments**.
This is a coarse geometry/transaction acceptance fixture, not a polished manufacturing
part or an all-quad mesh. Isolated oblique eight-segment features have separate tests.

| Check | Result |
| --- | --- |
| Vertices / logical faces / triangles | 159 / 165 / 326 |
| Boundary edges / connected components | 0 / 1 |
| Euler characteristic | -4 (airway plus two through holes) |
| Independent expected volume | 3123.658413745061 |
| GPU output volume | 3123.658445621103 |
| Volume error | 0.000031876042 |
| Length 15 → 16 | Volume increases by exactly 28 within recorded f64 precision |
| Rays down airway, both bore axes and notch | No surface hit |
| Ray on retained L-notch shoulder | Hits z = 2.125 |
| Exact intersection query | No illegal contacts |
| Native save/reopen | Identical document inspection |
| Continued parameter edit after reopen | Pass |
| Invalid bore radius | Rejected; content and revision unchanged |
| Generated schemas | 8 schemas and 42 operation examples independently validated |

The independent volume integrates rectangular sections of the polygonal roundover,
subtracts the two faceted countersink/bore volumes and L-notch, and adds the duct
volume less its flange overlap. It does not use the planner's triangulation as an oracle.
The CLI test also verifies native-to-OBJ geometry roundtrip and the same volume delta.
Document tests cover regeneration, undo/redo, reopening and continued edits.

Shaded and wireframe views were reviewed in the standalone viewer. The square airway,
four-sided countersinks, notch and tube are visible. Boolean fragmentation remains
visible in wireframe; no general quad-reconstruction claim is made.

![Oblique inspection](verified/oblique.png)
![Top inspection](verified/top.png)

The [final API rerun](validation/final-api-report.json), after the anchor precision
review fix, passes the same checks. Its saved native mesh is exactly equal to the
recorded mesh above, including vertex values, topology, attributes and IDs. The
recorded screenshots therefore represent the final output.

## Retained limits and supplementary evidence

- [Eight-segment sloped fixture](rejected/eight-segment-duct-program.json) exceeds the
  clipping budget on its second hole; the original [failure log](rejected/eight-segment-budget.log)
  is retained. This does not imply all eight-segment features fail.
- [Alternative sloped construction order](rejected/sloped-flange-composition.json)
  reaches the final notch and exceeds the work budget. Moving that notch earlier
  produces the accepted combined fixture without changing the represented intent.
- [Small oblique flange](rejected/small-flange-program.json) hits a full-geometry
  rejection from f32 reconstruction. A document regression asserts atomic failure.
- A [flat-flange variant](flat-flange-program.json) with an oblique outlet and
  eight-segment countersinks passed explicit reference execution; its
  [compact report](flat-reference-report.json) is supplementary, not GPU evidence.
- Plane cuts require closed oriented inputs. Both-sided output requires a positive
  gap. Unsafe f32 caps, touching geometry and budget exhaustion reject.
- Partial fillets remain orthogonal, trivalent in the source, and unbranched in the
  selection. Protected neighborhoods and affected holed faces reject.

## Reproduction

Use the pinned Rust toolchain. CPU/model tests, GPU-oracle tests, document tests and
public CLI tests are checked in as `angled_modeling.rs` / `angled_workflow.rs`.
The recording driver requires Python `jsonschema==4.25.1` and a built release CLI:

```sh
cargo build --release -p mesh-cli
python artifacts/angled-modeling/verify.py --out artifacts/local/angled-check
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

The driver refuses to overwrite a nonempty output directory. Its elapsed time is
recording metadata, not a controlled performance benchmark.
