# Editable vent housing acceptance fixture

`program.json` builds four deliberately separate parts through named outputs and
count-checked semantic targets. Optimization is paused; this is geometry and
transaction evidence, not a performance benchmark.

- A 4 × 3 × 1 housing rounds its eight original corners in eight explicit
  `rounded_bevel_vertices` steps. Width is an incident-edge cutback, not a sphere
  radius: each four-segment patch samples a quadratic barycentric corner surface.
  A Boolean box subtraction creates the actual 3 × 2 through aperture. The rounded
  face charts encounter an existing conservative `profile_pocket` UV-transfer
  limit, so the fixture uses the supported Boolean path without changing that guard.
- A separate trim begins as a 3 × 2 quad, receives a physical-distance
  `offset_edge_loop`, deletes its original center and solidifies its attached rim.
  Its inner aperture remains 3 × 2; its outer dimensions follow the offset.
- A 6 × 4 planar grid becomes a single connected `wireframe` grille with 24 actual
  apertures. It lies inside the housing aperture with 0.125 clearance to its walls.
- A separate 42-vertex icosphere becomes a radial `spherize` ellipsoid above the
  rim. All three target radii exceed the seed radius to avoid intentionally tiny,
  unrepresentable motions on already-shaped seed vertices.

The housing top is at Z=0.5, trim spans Z=0.625..0.75, grille spans
Z=0.3125..0.4375, and the ellipsoid is centered at [1.75,0,1.125]. The indicator
and trim have at least 0.125 vertical separation. The four parts are closed
manifold components; they do not claim attachment or a Boolean assembly union.
Their Euler characteristics are respectively 0, 0, -46 and 2.

| Parameter | Default | Regenerated |
| --- | ---: | ---: |
| Corner cutback | 0.125 | 0.1875 |
| Trim offset | 0.25 | 0.3125 |
| Grille width | 0.125 | 0.1875 |
| Indicator Y radius | 0.375 | 0.3125 |

The other indicator radii are both 0.25. All continuous controls are ordinary
bounded program parameters; individual operations can reject combinations that
violate their geometric or represented-precision contracts. Final UV1 and corner
colors are authored per semantic body selection.

Run the standard-library driver against a current release binary. `--out` must
be a new directory; disposable reruns belong under ignored `artifacts/local/`:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 artifacts/edge-frame-primitives/verify.py --out artifacts/local/my-edge-frame-check
```

The driver runs explicit reference and actual GPU without fallback, and records
the adapter and binary/program/driver hashes. `--reference-only` is available for
CPU debugging and does not claim GPU coverage. It refuses existing output paths.

Independent audits check oriented closed edge incidence, component topology,
positive volumes, all quadratic corner samples, the rounded housing's removed
corner volume, four aperture wall areas and unobstructed through samples, every
trim vertex, all grille roots/aperture corners and its analytic solid volume,
and radial ellipsoid targets/equation/volume derived from the seed mesh. Complete
attributed meshes must match exactly between actual GPU and reference execution.

The driver also checks private preview, exact request replay, regenerated geometry,
four atomic parameter failures, undo/redo, native save/load and attributed-graph
continuation, named role counts, absence of intersections and GLB UV0/UV1/colors/
normals. Snapshots, native document, source OBJ, attributed GLB, HTML viewer, protocol log and report
are written under the requested fresh output directory.

See the [verification report](verification.md) for retained checks, review findings
and scope limits.
