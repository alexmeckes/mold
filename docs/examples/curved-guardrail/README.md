# Editable curved balcony

Extending the shared `span` control from 6 m to 7.5 m regenerates the deck and cap and adds a sixth upright. Each upright instances the same post mesh at 1.5 m intervals along a 10 m radius arc. The deck is 1.2 m wide and 120 mm thick. The cap sits 1.1 m above the deck centerline. [Rendered timber version](timber-balcony.png) · [Timber GLB](timber-balcony.glb) · [Slender GLB](slender-balcony.glb)

## Build and edit

Run either example from the workspace root with a release build of `mesh-cli`.

```sh
python3 scripts/review_curved_guardrail.py --binary target/release/mesh-cli
python3 scripts/review_curved_guardrail.py --binary target/release/mesh-cli --cap slender
```

Each invocation creates a fresh folder under `artifacts/local/` and prints its path. Open `balcony.html` for the interactive preview. Reopen `balcony.native.json` with `asset_load` to continue editing the original programs, controls, instances and history. Use `--reference-only` to run just the CPU reference. [Public seed commands](seed-commands.json) · [Review driver](../../../scripts/review_curved_guardrail.py)

The deck and cap each retain a clothoid with constant curvature, a rectangular section and an analytic-frame sweep. The asset binds both lengths to `span`. A path pattern on the deck places the shared `post` part. The named members in the longer model are `deck`, `handrail` and `uprights[0]` through `uprights[5]`.

## Keeping the 80 mm cap accurate

The default timber cap measures 240 × 120 mm. The slender cap measures 80 × 80 mm. At this span, authoring the slender sweep directly in the original part coordinates trips the kernel’s relative f32 position-error bound. The SDK identifies the failing part (`handrail`), step (`surface`) and bound (`2e-6`).

The slender example places the local path origin at `[-3.5, -0.5, 0]`, sets the section center to `[0.55, 0.1]` and translates the instance by `[3.5, 0.5, 1]` metres. This centers the coordinates used to evaluate the sweep and preserves the intended world-space cap centerline. The same spans, post stations, position limit and heading limit apply to both designs.

On the CPU reference and wgpu, the unsuccessful definition left the empty asset at revision zero. Correcting the source and retrying with the same request ID published revision one. Sending the successful request again returned its retained receipt. [Actual rejection and recovery](slender-recovery.json) · [Recovery driver](slender-recovery-controls.tar.gz)

## Geometry and interchange checks

The driver checks each post origin, heading and cap alignment, and matches all 196 corners of each sweep to an independent circular formula. It then checks undo, redo and a fresh-process native reopen. CPU reference and wgpu source meshes matched bit for bit, and all resolved instance transforms matched at both spans. [Timber measurements](checked-summary.json) · [Slender measurements](slender-checked-summary.json)

| Revised asset | Blender 5.1.1 mesh objects | Distinct mesh datablocks | Largest imported world-position error |
| --- | ---: | ---: | ---: |
| Timber cap | 8 | 3 | 0.800 μm |
| Slender cap | 8 | 3 | 0.733 μm |

All six upright objects shared one mesh in both imports. The importer retained the member names and triangle counts. The check compared every imported vertex with native world coordinates and accounted for every source vertex. The studio floor and lighting appear only in the rendered preview. [Timber import](blender-import.json) · [Slender import](slender-blender-import.json) · [Reproduction scripts](blender-import-controls.tar.gz)

## Godot import precision

Godot 4.7 loaded both game GLBs into eight mesh nodes and retained all 848 triangles, the member names and one shared mesh resource for the six posts. The default runtime import produced a maximum world-vertex difference of **0.119 mm**, above the example's 2 μm tolerance.

For applications that need the original geometry tolerance, pass Godot’s mesh-compression flag when creating the scene.

```gdscript
var document := GLTFDocument.new()
var state := GLTFState.new()
var error := document.append_from_file(path, state, GLTFDocument.IMPORT_FLAG_FORCE_DISABLE_MESH_COMPRESSION)
if error == OK:
    add_child(document.generate_scene(state))
```

With this flag, maximum world-vertex differences were 0.240 μm for the timber cap and 0.274 μm for the slender cap. Both imports used the same GLB bytes as the default case. [Four measured imports](godot-import.json) · [Headless replay](godot-import-controls.tar.gz)
