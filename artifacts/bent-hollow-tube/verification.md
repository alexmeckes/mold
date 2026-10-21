# Primitive constructors and bent hollow tube verification

Completed 2026-10-20 using three Sol 6.1 implementation agents and parent integration/review. Optimization remained paused. This is functional acceptance evidence, not a performance or live-model benchmark.

## Automated checks

- `cargo test --release --workspace`: **206 passed, 0 failed, 1 ignored**. The ignored test is the existing manual Metal timestamp diagnostic. [Full log](workspace-tests.log).
- `cargo clippy --workspace --all-targets -- -D warnings`: passed. [Log](clippy.log).
- `cargo fmt --all -- --check`: passed (empty successful output). [Log](fmt.log).
- Release CLI build: passed. [Log](build.log).
- Document integration/migration checks: passed. [Log](document-tests.log).

Independent review caught winding-dependent side diagonals on nonplanar panels. Canonical profile orientation now chooses the diagonal; reversing source winding preserves the physical side surface. [Original failing regression](winding-before-fix.log); [final passing review tests](sweep-review-passing.log). The same review suite checks rigid-transform covariance and collinear resampling for an untwisted straight sweep.

Additional model/GPU regressions cover sparse twist aliasing (more than 90 degrees per path interval rejects), local cross-section precision independent of path length/placement, holed caps larger than 64 corners, UV seams, materials, provenance, resident chaining and invalid requests. Document tests cover atomic rejection, idempotency, undo/redo, persistence, capability migration, strict schemas and constructor parameter regeneration.

## Recorded tube workflow

One recorded deterministic JSONL controller run, **58 requests, 4 expected rejections, 0 unexpected failures, 9 completed steps**. Actual adapter: **Apple M5 Pro / Metal**. Frames/topology are CPU planned; affine vertex recipes execute through wgpu and results receive CPU validation. No silent CPU fallback or speedup claim.

The workflow constructs a straight hollow tube, changes radii and bend, rejects a stale reference, invalid bore, zero segment and reversing path, recovers with valid twist, saves/reopens the native program, edits after reopen, then exports and reimports OBJ. [Report](report.json), [driver](driver.py), [program](tube-program.json), [requests](commands.jsonl), [responses](responses.jsonl).

Straight zero-twist baseline uses independent polygonal annulus volume: expected **12.127499999999996**, observed **12.127500891816908**, absolute error **8.918e-7**. This comparison uses the sampled polygon rather than a smooth circular annulus.

Final native revision **4** has outer radius **1.1**, bore radius **0.72**, 12 sides, path `[(0,0,0),(0,0,4),(3,0,7)]`, and **10 degrees** total twist. It has **72 vertices, 168 edges, 98 logical faces, 144 triangles, 0 boundary edges, 1 connected component and Euler characteristic 0**. There are 48 outer-wall faces, 48 inner-wall faces and two holed caps. Surface intersection checks passed. The entry bore ray misses the surface, and the nearest inner-wall query returns the assigned inner material.

The bent volume **16.109693045174165** is observed, not an analytic curved-volume reference. Radial thickness is **0.38 at sampled sections**; thickness between bent/twisted sections is not guaranteed constant. There is no automatic path resampling or miter construction.

Native save/reopen retained the editable program and history; a subsequent edit passed. OBJ roundtrip retained material/position/corner-UV signatures, volume, genus and open bore. `final_revision: 0` in the controller report refers to the separate OBJ-import document, not native revision 4.

## Visual inspection and artifacts

The final viewer visibly shows the bent hollow tube. Cap selection confirms 24 corners and one logical hole. All five constructor viewers were also visually inspected: sphere, cone, frustum, torus and capsule.

- [Native document](document.json), [OBJ](document.obj), [interactive snapshot](document.html), [OBJ reimport](obj-reimport.json).
- [Tube screenshot](viewer.jpg), [selected holed-cap screenshot](cap-selection.jpg).
- [Constructor report and examples](../primitive-constructors/verification.md).
- [API, limits and reproduction](../../docs/sweep-and-constructors.md).

Drivers refuse to overwrite existing attempt evidence. Use a fresh output directory when repeating a recorded workflow.
