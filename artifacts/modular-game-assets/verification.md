# Modular sci-fi doorway acceptance

Validated October 21, 2026 on Apple M5 Pro / Metal. Sol 6.1 execution agents
implemented the capability tracks and cross-reviewed their integration; the root
agent reviewed the combined API, authored and ran the doorway workflow, and
inspected the exported geometry. Performance optimization remains paused.

## Reproduce

```sh
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo build --release -p mesh-cli
# Python environment requires jsonschema; use a fresh output directory.
python3 artifacts/modular-game-assets/verify.py --out artifacts/local/modular-replay
# Install Khronos gltf-validator in a separate npm tools directory or set its path.
GEOMETRY_GLTF_VALIDATOR=/path/to/node_modules/gltf-validator node artifacts/modular-game-assets/validate-glb.cjs artifacts/local/modular-replay/doorway.glb
python3 artifacts/modular-game-assets/view-glb.py artifacts/local/modular-replay/doorway.glb
```

The checker uses the release CLI's GPU default and an explicit reference process.
It validates 13 JSON schemas, the construction program and portable manifests.
Assembly and collision are read-only derived asset APIs; they never imply a GPU
speed claim. Raw logs are in [validation](validation/).

## End-to-end results

[Report](verified/report.json) · [program](doorway-program.json) ·
[assembly manifest](assembly.json) · [collision manifest](collision.json) ·
[native document](verified/document.json) · [GLB](verified/doorway.glb)

- The native doorway has 160 vertices, 300 edges, 146 logical faces, 308 triangles,
  three closed components, and no boundary edges or illegal contacts.
- UV1 and colors cover every logical face. The frame/panel use connected planar
  UV charts; the cable keeps its sweep UV0 and receives box-projected UV1 because
  its quads are warped. Parameter changes resize the door and panel, retain all
  authored channels, and regenerate selections used by the assembly.
- GPU and CPU native meshes match exactly for the complete program. Exported GLBs
  match byte-for-byte. Focused GPU tests separately cover variable curved sweeps,
  twisted segmented quad bridges, grid fill and attributed extrusion/subdivision;
  they compare topology/attributes exactly and positions within 2e-6.
- Three named parts produce four named instances. The mounted panel snaps by
  matching source/target socket frames. The spare panel reuses the same GLB mesh:
  three meshes, four mesh nodes, 320 visible triangles after instance expansion.
- Visual and collision rays miss the doorway aperture and hit both the lintel and
  post. Explicit compound box colliders preserve the opening; legacy AABB proxies
  are not used for this acceptance. Collider dimensions are authored separately,
  so the fixture restores baseline parameters before exporting the paired assets.
- Invalid dimensions and missing sockets reject without changing the mesh.
  Undo/redo restores exact meshes and attributes. Native save/reopen restores the
  document and permits further parameter edits. Assembly manifests resolve after
  regeneration and reopen; they are separate portable assets, not history fields.
- Khronos `gltf-validator` 2.0.0-dev.3.10 reports **0 errors and 0 warnings** for the
  GLB and its local external PNG resources. Thirteen informational diagnostics
  note six external-image URIs, four default identity matrices, and three unused
  UV1 attributes; see the
  [complete report](verified/doorway.glb.validation.json).

## Review and boundaries

Cross-review fixed malformed collision-output acceptance, empty assembly parts,
overflowing world socket transforms, and overly broad material UV/tangent checks.
Existing per-face `unwrap_pack` behavior and automatic alpha defaults remain
compatible; connected charting is the new `unwrap_charts` operation. Native
`modular_game_assets_v1` guards new program/history data and upgrades older docs.

The new [contracts](../../docs/modular-game-assets.md) are bounded: quad bridges
require equal-count loops, connected unwrap requires planar logical faces, Bezier
sweeps certify sampled meshes only, and nonconstant Boolean UV1/color origins
reject. Bevel junctions require matching constant optional channels. New bridge/
fill faces get UV0 and leave optional channels absent. Texture URIs remain
external; the PNGs beside the GLB are small pipeline test fixtures, not baked art.
MikkTSpace tangents use valid UV0; diagnostic fallback tangents are not normal-map
compatibility evidence. Collision hulls reject unresolved features; there is no
automatic convex decomposition or tight collider fitting.

## Visual review

The [assembly viewer](verified/assembly-viewer.html) independently reads the GLB's
buffers and node transforms into the existing local WebGL inspector. It shows
geometry and material groups, not texture shading. The [native viewer](verified/viewer.html)
shows the logical mesh without the spare assembly instance. Root inspected the
actual exported frame, curved cable, mounted panel and spare panel; all are visible
with the doorway open.

![Exported modular doorway geometry](verified/doorway.png)

## Final validation

- Full release workspace: **362 passed, 0 failed, 1 ignored**, across 107 suite
  result blocks. The ignored test is the existing manual Metal timestamp diagnostic.
  See [workspace log](validation/workspace.log).
- Strict workspace/all-target Clippy and formatting pass:
  [Clippy](validation/clippy-final.log), [formatting](validation/fmt.log).
- The suite compiled before a final representation-only fix that boxes program
  Bezier control points to satisfy Clippy; JSON is unchanged. The document cable
  regeneration/reopen test was rerun afterward, alongside all-target Clippy:
  [follow-up](validation/post-review.log).
- Final release build reopens the retained native document, validates all 13
  schemas and 43 top-level operation examples, and exports a byte-identical GLB:
  [final binary check](validation/final-binary.log).
- [API acceptance](validation/api.log), [external GLB validation](validation/gltf.log)
  and [independent export geometry inspection](validation/viewer.log) pass.
