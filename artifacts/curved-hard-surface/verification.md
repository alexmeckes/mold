# Curved hard-surface acceptance

This milestone adds normalized semi-sharp subdivision, bounded lattice deformation,
vertex conforming, connected convex bevel networks, pinned conformal UV solves,
chart stitching and density-controlled atlas placement. All have typed Rust and
JSONL/program interfaces and generated schemas. Optimization remains paused.

## Reproduce

From the repository root, after `cargo build --release -p mesh-cli`:

```sh
python3 artifacts/curved-hard-surface/build-fixtures.py
python3 artifacts/curved-hard-surface/verify.py
python3 artifacts/curved-hard-surface/verify-stitch.py
python3 artifacts/curved-hard-surface/verify-uv-quality.py
python3 artifacts/curved-hard-surface/reexport.py
python3 artifacts/curved-hard-surface/review-atlases.py
# Set GEOMETRY_GLTF_VALIDATOR to an installed Khronos gltf-validator package.
node artifacts/modular-game-assets/validate-glb.cjs artifacts/curved-hard-surface/verified/helmet/helmet.glb artifacts/curved-hard-surface/verified/helmet/helmet-open.glb
python3 artifacts/articulated-game-assets/verify-godot.py artifacts/curved-hard-surface/verified/helmet/helmet.glb artifacts/curved-hard-surface/verified/helmet/helmet-expectations.json --project artifacts/curved-hard-surface/verified/godot-helmet --disable-animation-optimization
python3 artifacts/articulated-game-assets/view-glb.py artifacts/curved-hard-surface/verified/helmet/helmet.glb --title 'Curved hard-surface helmet'
# Python environment with jsonschema installed:
python3 artifacts/curved-hard-surface/validate-schemas.py
```

The replay uses the actual GPU and explicit parallel-independent CPU reference
sessions with the same program and parameter values. There is no execution fallback.
These are correctness checks, not scaling benchmarks.

## Validation records

| Check | Result / evidence |
| --- | --- |
| Workspace release tests | [410 passed, 0 failed, 1 existing ignored](validation/workspace.log) |
| Final UV/tangent regressions | [16 passed](validation/uv-tangent-tests.log), including two perturbation regressions and two tangent cases |
| Final GPU/reference UV API | [1 passed](validation/uv-authoring-api.log) |
| Export/assembly regressions after tangent fix | [21 passed](validation/export-regressions.log) |
| Strict all-target Clippy / formatting | [Clippy](validation/clippy-final.log), [format check](validation/fmt-final.log) |
| Independent schema checks | [16 schemas, 46 operation examples, 36 game contracts, 5 walkthrough requests](validation/schema-report.json) |
| Helmet GPU/reference replay | [Passed](verified/helmet/report.json): max position delta `1.78814e-7`, UV0/UV1 `1.19209e-7`, each below `2e-6`; other stored topology/material/shading/edge/color data exact |
| Native editing | Invalid edit atomic; undo/redo exact; native reopen and continued parameter editing pass |
| GLB validation | [Closed](verified/helmet/helmet.glb.validation.json) and [open](verified/helmet/helmet-open.glb.validation.json): zero errors, zero warnings each |
| Actual Godot import | [25 frames, 5 hinge-pivot points, 10 attached collider bounds, zero failures](verified/godot-helmet/report.json); imported GLB hash matches canonical export |
| Sampled motion contacts | [13 poses, zero checked surface contacts](verified/clearance/contact-report.json) |
| UV stitch API proof | [Shared endpoints exact, UV1/colors retained, invalid corner atomic](verified/stitch/report.json) |


The full workspace run preceded the final UV/tangent review fixes. Focused final
runs cover those changes; their counts overlap the workspace suite and should not
be added together as though all tests were distinct. New tests now also run through
normal workspace discovery.

## Helmet construction

The [editable program](helmet-program.json) refines a five-face control cage twice,
decays fractional creases, and reshapes the shell with a 3×3×3 Bernstein lattice.
A sampled quad visor conforms onto the intact outer shell before its eye opening
is removed and the shell is thickened. A raised brow strip conforms onto the
finished shell. Convex local bevels and a recessed panel shape the hinge housings.

Four reusable parts produce five assembly instances. The source has 322 vertices
and 263 logical faces; the instanced export contains 770 triangles. UV0, UV1,
colors, materials and named selections are carried through parameter regeneration.
Width and sharpness remain editable. Two explicit box proxies follow the head and
visor; they are authored collision proxies, not a fitted shell decomposition.

Each material gets a separate 2048×2048 atlas at a requested chart-average density
of 128 pixels per world unit. The fixture uses explicit shell/housing seams and
connected visor/brow charts. Curved visor and brow charts use conformal solves;
the planar housing charts retain their disk parameterization before density packing.
A whole-selection housing solve correctly rejects when independently adjusted
charts overlap, so that optional solve is omitted. The fixture checks positive UV orientation, zero reported
selected-chart overlaps and represented chart density within relative `1e-5`.
Per-triangle density can vary. In particular, the housing disk maps range from
about 31.2 to 195.7 pixels per unit per triangle, despite each chart averaging 128;
they are not a uniform-distortion or production texture-layout claim. The pinned visor solve reduces mean triangle stretch
ratio from about 2.1011 to 1.00125; both pins are checked before atlas placement.
Packing transforms earlier pin coordinates by design.

## Review findings retained as regressions

- The original visor pivot cut through the forehead during opening. The
  [negative control](verified/old-pivot/contact-report.json) detects those contacts.
  The corrected pivot passes all 13 sampled clip poses for shell/visor/brow surface
  contacts. Mounted housings are excluded because their attachment overlaps are
  intentional. This is not a continuous-time, containment, or minimum-gap proof.
- Raw floating-point height sorting could reorder nearly equal UV charts between
  GPU and reference geometry. A floating-distance tie could also change the
  automatic conformal anchors. Packing now uses canonical chart order, and
  automatic anchors use canonical boundary positions. Perturbation regressions
  protect these policies; shelf-fit boundaries remain geometry dependent. The measured pre-fix discrepancy is retained in the fixture.
- Resizing the original even-column visor put three vertices on the shell's
  center seam. GPU/reference hit points differed by less than `6e-8`, but adjacent
  triangle normals produced opposite sideways offsets and a `0.00538` position
  difference. The [saved hit/normal trace](verified/old-eight-column-conform-boundary/oriented-normal-summary.json)
  explains the jump. This is a discontinuity in the documented triangle-normal offset
  policy. The fixture uses odd grid columns to retain symmetry without sampling
  that seam directly. No projection algorithm or comparison tolerance was relaxed;
  this workflow does not establish perturbation stability at target facet boundaries.
- MikkTSpace can report success while returning a finite zero tangent at a narrow
  geometric corner. Export now audits unit length, orthogonality and handedness.
  Unsupported normal-mapped frames reject. Materials without normal textures may
  use deterministic orthogonal frames, explicitly labeled `ORTHOGONAL_FALLBACK`
  in GLB primitive extras. These frames are not normal-map compatible.

## Bounds

See [the capability contracts](../../docs/curved-hard-surface.md). Fractional creases
use a normalized policy, not an unbounded OpenSubdiv sharpness convention or a limit
surface. Local bevel junctions are convex miters, not rolling-ball blends. Conforming
projects vertices and does not certify whole-surface offsets. Lattice acceptance
conservatively bounds the continuous field and separately validates the sampled
polygon mesh. UV solves require existing bounded disk charts; packing uses no hidden
rescale and may reject a valid request that a better packing algorithm could fit.

Godot checks use explicit disabled animation key reduction/compression and 30 fps
sampling, with tolerance `1e-4`. They verify represented sampled transforms and
attached proxy bounds, not arbitrary-time interpolation or universal physics rays.
The standalone HTML view renders exported geometry; it is not a PBR material or
animation fidelity test.

## Visual review

The final closed and open GLB geometry was inspected in the standalone viewer.
The pictures show geometry and material identifiers, not the exported PBR appearance.

![Closed visor](verified/helmet/helmet-closed.png)
![Open visor](verified/helmet/helmet-open.png)

[Editable native document](verified/helmet/document.json) ·
[Assembly](verified/helmet/assembly.json) · [Rig](verified/helmet/rig.json) ·
[Visor UV view](verified/helmet/uv-1-0.svg) · [All atlas summaries](verified/helmet/uv-review-summary.json)
