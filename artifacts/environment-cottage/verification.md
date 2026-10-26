# Cottage environment verification

Date: 2026-10-26. Engine baseline: `9f663d9`. No Rust engine changes.
Optimization remains paused.

The accepted scene uses 43 independently validated source parts and 156 rigid
instances, producing 4,574 displayed triangles. All parts are closed and have
positive signed volume. This is a stylized assembled asset, not a single joined
mesh or an automatic environment generator.

## Executed checks

Primary agent executed:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/verify_environment_cottage.py --out artifacts/local/cottage-environment-final-1 --mode both
python3 -m unittest discover -s scripts -p test_environment_cottage.py -v
python3 scripts/verify_environment_cottage.py --recipe artifacts/environment-cottage/recipe.json --out artifacts/local/cottage-environment-replay-1 --mode reference
```

The release build and all 10 focused Python tests pass. These tests include
negative controls for a blocked open doorway, missing closed door and blocked
fence entrance, plus finite segment geometry, door pivot behavior and named
reference consistency. Sol 6.1 agents also exercised the three individual asset
recipes on the reference executor; those preliminary checks do not substitute
for the combined run.

The [saved-recipe replay](saved-recipe-replay.json) also passes on explicit CPU
execution, reproducing the accepted source mesh and both retained Metal GLBs
exactly. All 355 local file links in the changed documentation resolve, and
compressed evidence hashes were verified. Source hashes identify the retained
reproduction scripts; the final CPU/Metal run preceded the added `--recipe`
argument, which the separate replay exercised.

The [exact summary](summary.json) records explicit-reference CPU and actual
Apple M5 Pro / Metal. Modeling remains CPU topology planning and publication
validation with GPU recipe construction. The binary SHA-256 is
`25e0fcb4392de3ca55ca0d37b34881155c64ed244e6a50dd64c356fc4859fc84`.

The combined run passes:

- Exact CPU/Metal source mesh and resolved assembly agreement.
- Byte-identical GLB files for both closed and 90-degree-open door placements.
- Per-part closed edge incidence, orientation and positive volume audits.
- Nine doorway segments hit only the closed door and nothing in the open pose.
- Six segments through the fence opening have no fence obstruction.
- No tree mesh-edge crossings of either bounded roof slope at its middle,
  upper or lower thickness plane.
- Request replay, read-only assembly/export, native reopening and identical
  assembly resolution after reopening.
- GLB header/length, mesh count, named instance presence and mesh reuse checks.

The parent visually reviewed the final Metal-derived assembled preview in the
browser, including the closed isometric scene, open doorway from the front and
working open/close buttons. [Screenshot](preview.png). Rendering uses the
kernel-derived triangulation and normals transformed by the resolved assembly;
it is a separate preview of the same source, not an independent GLB importer.

## Review findings and limits

Review fixed a roof/gable pitch mismatch, split a lower front timber that crossed
the doorway, and moved the tree backward after finding canopy/roof penetration.
Combining the recipes initially rejected because local tree construction collided
with the cottage's source at staging slot zero. Constructing tree/yard parts
before the cottage keeps that workspace free. Triangulating tree sweep faces
before staging avoids nonplanar n-gon cap rejection at distant f32 coordinates;
no geometry guard was weakened.

The roof test is a finite edge/plane check, not general solid collision detection.
The two door endpoints are checked, not a continuous swept volume. Separate
assembly instances intentionally overlap at timber joins, fence joins and tree
branches. Windows use opaque colored inserts; the cottage has no finished
interior. No terrain generator, procedural species system, texture generation,
wind, animation clip, game physics, LOD or collision asset was added here.

No Khronos GLB validation, external game-engine import, Rust runtime test suite,
workspace Clippy pass or performance benchmark was run for this scripts/docs-only
addition. Existing engine evidence remains unchanged. This scene does not resolve
the earlier profile-solid or surface-fitting partial acceptance cases.
