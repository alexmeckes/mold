# Game asset verification — October 21, 2026

This milestone implements all five requested groups as bounded first versions:
surface construction; joining/thickness; shape editing; UV/color/shading tools;
and derived/exported game assets. Optimization remains paused.

## Acceptance assets

The [parameterized kit](kit-program.json) contains a U-shaped doorway, a 3×3
segmented wall with .2 thickness, a triangular ramp and a chamfered crate. The
crate explicitly discards provisional constructor seams before its .125 chamfer,
then the kit receives UV0, packed UV1 and linear RGBA. The chamfer width is dyadic:
a first .08-at-world-offset composition hit the existing width-relative f32 error
bound; no precision guard was relaxed.

- 78 vertices, 141 edges, 71 logical polygons, 140 triangles.
- Four disconnected, closed components; zero boundary edges or illegal contacts.
- Actual GPU and explicit CPU results match exactly, including IDs and attributes.
- Raising wall height 3→4 increases volume from 10.444791611532285 to
  11.044791620472981 (expected increase .6).
- Rays miss the doorway aperture and hit its lintel and the ramp.
- Native save/reopen retains the editable program, attributes and continued edits.
- Rejected parameter edits leave the document unchanged; undo/redo restores results.
- Shaded and wireframe native-viewer inspection shows the doorway opening,
  segmented wall, ramp and crate chamfers. The viewer does not render texture maps.

The [rock](rock-program.json) is a displaced, smooth icosphere. LOD generation
reduces 80 triangles to **60 and 40**, with 10 and 20 accepted midpoint collapses.
Both targets are reached within the explicit .5 original-cluster displacement
limit. This is functional LOD evidence, not a kernel performance benchmark or
Hausdorff surface-error bound.

## Export and schemas

The owned GLB exporter was checked with Khronos `gltf-validator@2.0.0-dev.3.10`:

| File | Errors | Warnings | Informational messages |
| --- | --- | --- | --- |
| [kit.glb](verified/kit.glb) | 0 | 0 | 12 |
| [rock.glb](verified/rock.glb) | 0 | 0 | 2 |

Informational messages identify unused UV/tangent attributes in these untextured
fixtures; the data is intentionally exported for downstream material authoring.
[Kit validation](verified/kit.glb.validation.json) · [Rock validation](verified/rock.glb.validation.json).
No Unity, Unreal or Godot import/playtest is claimed.

Eight generated input schemas and all 43 top-level operation examples passed
independent Draft 2020-12 validation with Python jsonschema. The schema and
capabilities APIs expose 22 additional game-specific contracts. All continuous
constructor and face-edit controls accept bounded program parameters. Ordered-loop
bridging and explicit mesh stitching currently use low-level API inputs.

## Automated checks

The workspace run passed **334 tests, zero failures, one ignored manual diagnostic**.
The 16 game-specific integration tests were rerun after API/attribute review; the 12
model tests were rerun again after the final stitch-partition and centerline-role fixes.
Strict Clippy and formatting pass. The final API replay produces byte-identical GLBs
and an identical native mesh; separate new documents correctly have distinct document
identities and therefore distinct native-file checksums.

- [Workspace regression](validation/workspace.log): model, document, CLI, GPU,
  reference, core and prototype checks. The existing manual Metal timestamp
  diagnostic remains intentionally ignored.
- [Final targeted tests](validation/targeted-final.log): constructor geometry,
  atomic stitch, boundary welding, mirror seam, fill/unequal bridge, solidify,
  local deformation, UV islands, secondary attributes, LOD transfer/protection,
  actual GPU recipe parity, JSONL export/read APIs, native persistence and replay.
- [Final model review](validation/model-review-final.log), [Clippy](validation/clippy-final.log),
  [formatting](validation/fmt.log), and [build](validation/build-final.log).
- [API report](verified/report.json), [final API replay](validation/api-final.log),
  and [requests](verified/requests.json).

Tests use the actual **Apple M5 Pro / Metal** adapter. GPU tests fail on unavailable
hardware; they do not silently switch to CPU. LOD/collision/export are explicitly
CPU utilities; extended UV1/color arrays remain validated host metadata in GPU
results. Game topology and sampling run on the CPU before GPU recipe materialization.

Review corrected UV/color interpolation during LOD collapse, back-shell edge
metadata, output-boundary scoping, enriched Boolean operand rejection, material-map
JSON decoding, source-only stitch isolation, exact centerline role selection, and
migration of historical checkpoint fixtures. Native capability
tests cover missing flags even when a game operation remains only in history.

## Reproduce

```sh
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo build --release -p mesh-cli
# Python environment must contain jsonschema.
python3 artifacts/game-assets/verify.py --out artifacts/local/game-assets-rerun
```

The verifier refuses to overwrite existing evidence. Use a new output directory.
Optional external GLB validation:

```sh
npm install --prefix /tmp/geometry-gltf-check --no-audit --no-fund gltf-validator@2.0.0-dev.3.10
GEOMETRY_GLTF_VALIDATOR=/tmp/geometry-gltf-check/node_modules/gltf-validator node artifacts/game-assets/validate-glb.cjs artifacts/game-assets/verified/kit.glb artifacts/game-assets/verified/rock.glb
```

The kernel has no runtime dependency on this external validator.

## Explicit limits

See [game contracts](../../docs/game-assets.md) for all supported inputs. In
particular, unwrap is one planar chart per face with simple grid packing; the
shell uses averaged-normal offsets; LODs may stop above target to preserve
protected features; collision proxies are per-component AABBs and can fill a
concavity such as the doorway. Tangents are not claimed to match MikkTSpace.
Legacy topology operations without a UV1/color transfer policy reject enriched
meshes. No texture embedding, skinning, animation or engine integration is included.
