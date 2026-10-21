# Quad and hard-surface modeling verification

Completed 2026-10-21 with three Sol 6.1 implementation agents and parent integration, review and visual inspection. Optimization remained paused. These are deterministic functional acceptance runs, not live-model or performance benchmarks.

## Automated results

- `cargo test --release --workspace`: **231 passed, 0 failed, 1 ignored**. The ignored test is the existing manual Metal timestamp diagnostic. [Full log](workspace-tests.log).
- `cargo clippy --workspace --all-targets -- -D warnings`: passed. [Log](clippy.log).
- `cargo fmt --all -- --check`: passed, empty successful output. [Log](fmt.log).
- Release CLI build: passed. [Log](build.log).
- Document integration/migration tests: passed. [Targeted log](document.log); full suite includes final fixtures.

Review found that weighted absolute-coordinate recipes could accept a small bevel far from the origin with a materially altered width. The new width-relative arithmetic audit and coordinate-range guard reject this case. The [original failing regression](bevel-precision-before-fix.log) is retained; [the final independent review tests pass](review-passing.log). Review also covers explicit diagonal stability under affine transforms. Quad fold eligibility uses exact represented-coordinate arithmetic, and quad cuts/slides require convex planar source/output faces rather than relying only on manifold validation.

Model/GPU tests cover loop versus ring traversal, shared-edge interpolation, UV and crease transfer, reversed winding, closed-strip volume, explicit slide rails, protected/invalid dissolve, nonorthogonal circular bevel cross sections and volumes, flat/smooth normal splits, declared warped quads, metadata parity and rejected folds. Document/CLI tests cover semantic rail resolution, atomic failure, replay, undo/redo, regeneration, save/reopen, capability migration and OBJ export. Legacy topology tools reject affected explicit-diagonal faces.

## Recorded enclosure

One recorded [driver](driver.py) run on **Apple M5 Pro / Metal**, using default GPU JSONL execution: **53 requests, 3 expected rejections, 0 unexpected failures, 9 completed steps**. The expected rejections are a stale reference, invalid slide factor and oversized bevel. See [report](report.json), [commands](commands.jsonl), [responses](responses.jsonl), and [program](enclosure-program.json).

The program makes a box, cuts and slides a support loop, insets/extrudes a cavity, chamfers the four bottom edges, and assigns floor/bevel materials. It then regenerates parameters, checks atomic failures, performs undo/redo, saves/reopens, edits after reopening and roundtrips OBJ. A public loop query resolves the four cut edges.

Final native revision **5**: **24 vertices, 44 edges, 22 logical quad faces, 44 triangles, zero boundary edges, one component, Euler characteristic 2**. Final dimensions are 6×4×3, inset 0.35, cavity depth 0.7 and chamfer width 0.12. The cut factor is 0.45 and the slide factor is 0.2. An independent analytic cavity/chamfer volume is **59.61530400000001**, versus GPU observed **59.61529941779819** (absolute error **4.583e-6**, within 2e-4 acceptance tolerance). The floor ray hits z≈0.8, and global intersection checks pass.

Native persistence retains the editable program, history, face metadata and shading. OBJ retains all **22 quads**, material/position/corner-UV signatures and geometry; it contains **132 `vn` records**. Authored normals/shading semantics are explicitly diagnosed as dropped by OBJ import, so native metadata roundtrip is a separate assertion. Report `final_revision: 0` refers to the separate reimport document.

The viewer visibly shows the inset cavity, material floor and perimeter support loop. [Screenshot](viewer.jpg), [interactive snapshot](document.html), [native checkpoint](document.json), [OBJ](document.obj), [reimport checkpoint](obj-reimport.json).

## Additional GPU examples

[Feature verification](../quad-features/verification.md) records rounded flat/smooth shading, a declared warped quad and triangle-to-quad dissolve, with separate snapshots and visual inspection. The enclosure run passed on its first recorded attempt. The feature driver required one fixture correction for floating-point cap classification; both attempts are retained and described there.

## Scope

Loop cuts/slides are bounded planar-quad tools. Dissolve merges disjoint compatible coplanar face pairs and may create n-gons. Explicit nonplanar quads store a fixed triangulated surface; they are not bilinear/subdivision patches. Circular bevels currently support one suitable convex prismatic edge; connected rounded junctions remain unsupported. CPU logical planning/validation and GPU recipe construction remain the execution model, with no scaling claim.

[API and modeling limits](../../docs/quad-and-hard-surface-modeling.md).
