# Modeling primitives: verification

Implemented and reviewed on 2026-10-21. Optimization remains paused. The new Rust
contracts cover rounded rectangles, slots, regular polygons, convex profile offsets,
hollow extrusion, connected oblique chamfers, closed sweeps and bend/taper/twist.
See the [feature guide](../../docs/modeling-primitives.md) for numerical bounds,
metadata policies, named roles, program forms and API access.

## Final validation

**286 passed, 0 failed, 1 ignored** in the clean final release workspace suite.
The ignored test is the pre-existing manual Metal timestamp diagnostic. Strict
workspace Clippy, formatting, the release CLI build and local documentation links
passed. The [final test log](validation/workspace-final.log), [Clippy log](validation/clippy-final.log),
[validation report](validation/report.json), [source fingerprints](validation/source-sha256.json)
and [binary/toolchain record](validation/build.json) identify this checkpoint.
The initial broad run and development failure logs are retained separately.

## Acceptance through the API

The [recorded driver](driver.py) uses the public JSONL protocol and the actual
Apple M5 Pro / Metal adapter. Its [report](report.json) records **98 requests,
3 intentional rejections and no unexpected failures** across five workflows.
All five save/reopen native intent, export OBJ and produce a standalone viewer.
Inspection checks that complete vertex, edge and face details plus the construction
program are readable through the API.

| Workflow | Exercised behavior | Evidence |
| --- | --- | --- |
| Enclosure | Width/height/wall/floor regeneration, two bosses, two through-slots, independent volume/rays, semantic floor attributes, atomic failures, stale references, undo/redo, reopen/edit, OBJ reimport | [Program](enclosure-program.json), [commands](enclosure/commands.jsonl), [responses](enclosure/responses.jsonl), [native](enclosure/document.json), [viewer](enclosure/document.html) |
| Cup | Direct hollow extrusion of a rounded profile, explicit wall/floor, one closed component | [Program](cup-program.json), [native](cup/document.json), [viewer](cup/document.html) |
| Gasket | Cyclic shared-seam sweep, no caps, closed genus-one surface | [Program](gasket-program.json), [native](gasket/document.json), [viewer](gasket/document.html) |
| Chamfer | Connected twelve-edge network on a sheared box, trivalent corner patches | [Program](chamfer-program.json), [native](chamfer/document.json), [viewer](chamfer/document.html) |
| Deformation | Taper, twist, then bend of a sampled loft, explicit quad diagonals | [Program](deform-program.json), [native](deform/document.json), [viewer](deform/document.html) |

The final enclosure has width 11, height 3.25, wall/floor thickness 0.6 and boss top
z=1.3. It is one closed component, Euler characteristic -2, with 196 vertices,
402 edges, 204 logical faces and 396 triangles. These are model units.
The enclosure has coarse one-segment corner arcs and two-segment slot semicircles.
Its independent volume uses exterior area `A = 6w - 2`, perimeter
`P = 2w + 4 + 4√2`, and inset area `I = A - Pt + 8 tan(π/8)t²`:
`V = Ah - I(h-f) + 2(1.3-f) + 6f`.
The last terms account for two square bosses above the floor and both slotted tabs.
This formula measures the actual polygonal approximation, not smooth curved geometry.

## Review findings and limits

- Earlier assemblies with denser corners and sequential slot/boss Booleans rejected
  as degenerate polygons or nonlocal f32 collisions. The [slot-cut fixture](validation/rejected-boolean-slots-program.json)
  and [boss-assembly fixture](validation/rejected-curved-bosses-program.json) remain
  with their [slot-cut log](validation/modeling-doc3.log) and [boss log](validation/modeling-doc6.log).
  The accepted enclosure puts slots in the base profile before extrusion and uses
  explicit coarse sampling. No geometry checks, Boolean budgets or collision policies
  were weakened. Denser rounded construction is covered separately by the cup and
  primitive tests; arbitrary combinations of curved sampled CSG remain unsupported.
- Offset tests cover inward/outward/zero distances and topology-collapse rejection.
  Hollow extrusion independently checks rectangular wall/floor dimensions, volume,
  capped cups and through sleeves. These are convex-profile operations, not arbitrary shelling.
- Closed sweeps cover shared seam IDs, independent square-path volume, holed and
  reversed profiles, nonplanar transport correction, and rejection of fractional turns.
- Oblique chamfers cover partial and complete connected networks, corner topology,
  preserved material/shading, protected-edge rejection and width-relative precision.
  These are planar setbacks, not rounded multi-edge fillet junctions.
- Deformation tests compare independent coordinate targets and a taper-volume formula,
  retain IDs/UVs/surface definitions, reject incomplete components and undersampling,
  and preserve tiny nonzero bend displacement at large radius. Review removed an
  erroneous near-zero-angle identity shortcut; the [targeted regression](validation/tiny-bend.log)
  covers that correction. The earlier successful recording is retained in
  [attempt-1](attempt-1/report.json); the final recording uses the corrected build.
- Native capability migration checks nested profiles, retained history and abandoned
  requests. Missing `modeling_primitives_v1` rejects incompatible data; genuine older
  documents continue to load. Existing migration tests were extended accordingly.
- Host code still computes profile samples, offsets, sweep frames, nonlinear positions,
  topology and validation. GPU recipes construct the actual published output. There
  is no CPU fallback or new performance claim. Tested GPU portability remains Metal only.

## Visual review

Isometric and top enclosure views confirm the cavity, continuous rim, both interior
bosses and both open mounting slots. The cup shows denser sampled corners; the gasket
shows a continuous closed seam; the chamfer shows joined strips/corner patches; the
column shows the sampled deformed quad surface. Visual inspection supplements the
geometry checks and does not establish manufacturing tolerances or smooth CAD surfaces.
The final recording exactly matches the visually reviewed first recording in native
mesh, program and revision for all five fixtures; [equivalence checks](validation/visual-equivalence.json)
justify retaining those screenshots without repeating an unchanged visual review.

![Enclosure isometric](enclosure/isometric.png)
![Enclosure top](enclosure/top.png)
![Direct hollow cup](cup/isometric.png)
![Closed gasket](gasket/isometric.png)
![Oblique chamfer network](chamfer/isometric.png)
![Deformed column](deform/isometric.png)

## Reproduction

```sh
cargo test --workspace --release --no-fail-fast
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo build --release -p mesh-cli
python3 artifacts/modeling-primitives/driver.py
```

The recorded driver refuses to overwrite evidence. Archive its previous output folders
and report before another recorded attempt, or run the integration tests for ordinary
reruns. Program fixtures are resolved from the checkout, not machine-specific paths.
