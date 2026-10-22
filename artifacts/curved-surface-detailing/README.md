# Curved surface detailing acceptance

The canonical asset is `verified/shoulder/`: an open curved armor shell with a recessed
panel, two real vent apertures, a smooth conforming trim strip, a three-span polygon
section gasket and a two-span asymmetric polygon section cable. This exercises the
[bounded modeling contracts](../../docs/curved-surface-detailing.md), not a performance
benchmark. The shell uses a double-sided material; it is not a thickened closed solid.

`build-fixtures.py` authors the editable program, reusable assembly manifest and export
options. The program bounds width to 3.2–3.3 and panel depth to 0.020–0.022. UV1 and two
paint colors are authored before surface cuts; the verification prefix independently
checks barycentric UV transfer and retained paint. Inset/depth preserves the cap charts,
then the final UV finishing steps pack each material's charts.

The cable's endpoints and endpoint tangents follow width. The attachment check measures
all 12 cap vertices against the shell using the public `nearest` API at the two recorded
widths. It verifies those samples only; it does not certify clearance, penetration depth
or attachment throughout the continuous parameter range.

## Recorded result

- [Model workflow](verified/shoulder/report.json): 293 source vertices, 339 faces, four
  exported parts and 521 triangles. GPU/reference positions and both UV channels match
  exactly; all other mesh fields also match exactly across the recorded states.
- [UV diagnostics](verified/shoulder/uv-density-summary.json): 12 material/channel audits,
  positive finite triangle areas, no overlap, aggregate density 128 texels/unit.
- [glTF validation](verified/shoulder/shoulder.glb.validation.json): zero errors, zero
  warnings; 22 informational messages.
- [Godot import](verified/godot-shoulder-final/report.json): four meshes, 521 triangles,
  bounds, UV0/UV1, colors and shading checks pass. This static fixture has no animation
  or collision acceptance claim.
- [Default attachment](verified/shoulder/attachment-default.json) and
  [resized attachment](verified/shoulder/attachment-resized.json): all 12 cap vertices
  at each width hit the body selection, maximum distances `4.88e-8` and `8.14e-8` against
  a `2e-6` tolerance.
- [Schemas and API catalogue](verified/schema-attempt-2/report.json): 18 schemas, 50
  operation contracts, 36 game contracts and 78 request samples checked.

The [final-code acceptance replay](verified/shoulder-final/report.json) passes after the
shared-edge trace fix. Its [identity report](verified/shoulder-final/output-identity.json)
proves seven outputs byte-identical to the retained run, including the GLB, default and
resized meshes, resolved assembly and Godot expectations. The existing engine import,
validator and screenshots therefore apply unchanged. Final native replay checkpoints
are in [shoulder-final](verified/shoulder-final/document.json).

The [isometric](verified/shoulder/isometric.png) and [top](verified/shoulder/top.png)
images show the actual exported mesh. The [native document](verified/shoulder/document.json),
[resized document](verified/shoulder/resized-document.json) and
[GLB](verified/shoulder/shoulder.glb) are retained with request logs and input hashes.

## Reproduce

Run from the repository root. Use a **fresh** output directory for every attempt; the
model, attachment, schema and Godot drivers refuse to replace existing evidence.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release -p mesh-cli
python3 artifacts/curved-surface-detailing/build-fixtures.py
python3 artifacts/curved-surface-detailing/verify.py --out artifacts/local/shoulder-review
python3 artifacts/articulated-game-assets/view-glb.py artifacts/local/shoulder-review/shoulder.glb --title 'Shoulder armor'
python3 artifacts/curved-surface-detailing/verify-attachment.py artifacts/local/shoulder-review/document.json --output artifacts/local/shoulder-review/attachment-default.json
python3 artifacts/curved-surface-detailing/verify-attachment.py artifacts/local/shoulder-review/resized-document.json --output artifacts/local/shoulder-review/attachment-resized.json
```

`verify.py` starts actual GPU and explicitly selected reference sessions with the same
program and policies. It checks mesh topology/metadata, numeric positions/UVs, vent rays,
projection ambiguity, traced surface intervals, UV overlap/area/density, parameter
regeneration, invalid-edit atomicity, undo/redo, native reopening and continued editing.
The shader path uses Metal on the recorded Apple M5 Pro. Topology planning, geometric
predicates, attribute transfer, export and derived queries remain CPU work.

For schema checks, run `verify-schema.py --out <fresh-directory> --requests <requests.json>`
with Python's `jsonschema` installed. For glTF validation, use the shared
`../modular-game-assets/validate-glb.cjs` driver with Khronos `gltf-validator` installed.
For real Godot import, use `../articulated-game-assets/verify-godot.py` with the generated
GLB and expectations, a fresh project under this milestone's `verified/` directory,
and the local Godot executable. The viewer shows exported geometry and color-coded
material groups; it does not preview the PBR materials or play animation.

For example, after the run above (with `jsonschema` and `gltf-validator` installed):

```sh
python3 artifacts/curved-surface-detailing/verify-schema.py --out artifacts/local/shoulder-schema-review --requests artifacts/local/shoulder-review/requests.json
node artifacts/modular-game-assets/validate-glb.cjs artifacts/local/shoulder-review/shoulder.glb
python3 artifacts/articulated-game-assets/verify-godot.py artifacts/local/shoulder-review/shoulder.glb artifacts/local/shoulder-review/shoulder-expectations.json --project artifacts/curved-surface-detailing/verified/godot-local-review
CARGO_PROFILE_RELEASE_LTO=off cargo test --release --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Godot defaults to the macOS application path; pass `--godot <executable>` elsewhere.
Choose a new Godot project path on each rerun, including older milestone recipes that
name a previously recorded project. The shared glTF validator writes a report beside
its input, so validate a fresh export when preserving prior evidence.

The [workspace verification report](verified/checks/report.json) records commands,
results, source hashes and the actual Metal adapter: 442 tests passed, zero failed,
one existing manual Metal diagnostic ignored; strict Clippy and formatting passed.

The recorded release checks disable LTO to avoid a prolonged LLVM
`ConstraintEliminationPass` compilation of the new sweep test on the pinned toolchain.
No Cargo profile, engine algorithm or optimization benchmark was changed.

## Iteration evidence

All attempts remain recorded:

- `attempt-001`: both backends atomically rejected a 0.012 recess under the stated f32
  relative-error limit.
- `attempt-002-cut-measure`: measured the selected panel's shortest edge as about
  0.124729, allowing travel up to 0.024946. The final 0.020–0.022 depth stays within it.
- `attempt-003`: rejected mismatched gasket endpoint tangent directions. The authored
  controls were corrected; the sweep continuity contract was retained.
- `attempt-004`: geometry, vent rays, GPU/reference agreement and export passed. An
  overly strict UV test expected every *later* chart partition to average 128 texels/unit.
  Packing the second channel can split the shared seam partition without changing
  the first channel's UVs. The material aggregate was 127.999998, with zero overlap.
- `attempt-005`: the corrected aggregate-density audit and full workflow passed, before
  the cable was made to follow width. The later attachment test on its resized native
  document correctly failed at about 0.011626 distance, demonstrating that the check
  detects the fixed-endpoint bug. It is superseded by the canonical shoulder run.
- The public API regression exposed shared-edge trace cancellation after a cut. The
  [reduced reproduction](verified/api-shared-edge-repro/request.json) and interval
  diagnostics retain the failure. Independent edge functions fix the discarded interval;
  post-cut, rotated-direction and folded-layer regression tests cover the correction.
- Separate Godot helper regressions cover the previous animated helmet and static
  doorway. Provisional shoulder import/contact reports are labeled `attempt-004`.

Final UV diagnostics retain actual per-triangle and per-current-chart density variation;
they do not claim uniform local stretch. No extra seam fragmentation was introduced to
force a test result. The default and resized geometry use the same validation policies.
