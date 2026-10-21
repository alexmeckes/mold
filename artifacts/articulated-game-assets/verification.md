# Articulated game modeling verification

October 21, 2026. Optimization remains paused. Sol 6.1 agents implemented the
modeling tracks; the root agent integrated the API/native format and reviewed the
implementation, tests and exported workflow.

## Implemented contracts

- Attributed region extraction, duplication and separation with explicit open caps.
- Conforming plane cuts across selected convex planar faces and corner connections.
- Multi-edge circular fillets on complete convex prisms, including nonorthogonal
  profile corners; arbitrary spatial corner blends remain unsupported.
- Connected harmonic disk UV charts and overlap/stretch/density diagnostics.
- Rigid hierarchy, hinge/slider limits, scalar clips, attached explicit collision and
  reusable-mesh GLB hierarchy/animation export.

Rust, JSONL, parameterized edit wrappers and generated schemas expose the new tools.
Native operation data is guarded by `articulated_game_assets_v1`, including abandoned
request receipts. Assembly/rig manifests are portable sidecars outside edit history.
Exact bounds are in [the feature guide](../../docs/articulated-game-assets.md).

## Review corrections

Review fixed translation-dependent convex checks, cut tolerance accidentally set by
unrelated geometry, selection-order-dependent fillets, constant-attribute interpolation
drift and extreme-range UV stretch overflow. Regressions cover these conditions.
The API rejects invalid read requests without changing document revision or mesh,
and validates an articulated export before overwriting the requested file.

## Independent import evidence

The isolated Godot 4.7 import verifies the actual exported scene and AnimationPlayer.
The [independent fixture](verified/godot-independent/report.json) passes 15 world-frame,
5 fixed-pivot, 5 attached-collider-bound and 10 live physics-ray checks across five
clip times. Physics proxies are explicit local convex sidecars parented to imported
instances; they are not embedded glTF physics. Hinge pivots remain fixed between keys.

An [axis-parallel ray case](verified/godot-axis-aligned/report.json) remains a recorded
negative result: Godot misses one ray at the 90-degree endpoint where Rust reports a
hit. Both scene and physics server transforms match Rust; the cause is unproven.
Passing oblique rays do not erase this case or establish universal engine equivalence.
The exact inputs and logs are retained alongside both reports.

The [crate import](verified/godot-crate/report.json) passes 15 world-frame,
5 fixed-pivot and 35 attached-collider-bound comparisons at five clip times under
an explicit fidelity policy. The runner's `--disable-animation-optimization` flag
sets `optimizer/enabled=false` and `compression/enabled=false` on
`_subresources.nodes["PATH:AnimationPlayer"]`, then reimports. The
[Godot 4.7 importer source](https://github.com/godotengine/godot/blob/4.7/editor/import/3d/resource_importer_scene.cpp)
reads these settings from the AnimationPlayer node. The policy and exact generated
configuration are retained in the report and `asset.glb.import`; animation baking
remains at 30 fps. This test does not claim exact import of arbitrary off-frame keys.

The [default-optimization failure](verified/godot-crate-default-optimization/report.json)
is preserved separately. Godot's imported track removed the authored half-second
peak and retained nearby keys, changing lid and handle motion. Explicitly disabling
that reduction restored the peak and all sampled frames/bounds. The GLB was not
altered to compensate for the importer. Crate collider checks compare explicit
sidecar bounds, while the independent fixture supplies the live physics-ray checks.

Reproduce the controlled crate import in the isolated generated project:

```sh
python3 artifacts/articulated-game-assets/verify-godot.py \
  artifacts/articulated-game-assets/verified/crate/crate.glb \
  artifacts/articulated-game-assets/verified/crate/crate-expectations.json \
  --project artifacts/articulated-game-assets/verified/godot-crate \
  --disable-animation-optimization
```

## API schema audit

[Independent JSON Schema validation](validation/schema.json) checks all 16 schema
roots, 43 low-level operation examples and the crate program/assembly/rig inputs.
The semantic catalogue exposes 33 game contracts. Schema validity does not replace
runtime geometric, numeric and work-budget checks.

## Workspace checks

The [full release workspace suite](validation/workspace-tests.log) passed **386 tests,
0 failed, 1 ignored**, across 112 test-suite/doc-test result blocks. The ignored test
is the existing manual Metal diagnostic. [Strict all-target workspace Clippy](validation/clippy.log)
and [rustfmt](validation/fmt.log) pass. The final strengthened numeric and partial-seam
UV tests were also [rerun in release](validation/curved-uv-final.log): 8 passed.
[Machine-readable summary](validation/summary.json).

New tests exercise native capability migration, abandoned request receipts, exact
GPU/CPU prismatic fillets, parameter replay/reopen, immutable read commands, failed
export file preservation, region conformance and attributes, bounded UV solves,
extreme finite metrics, rigid pose/clip limits, cycles and serialized animation.

## Equipment crate acceptance

The [canonical report](verified/crate/report.json) records exact same-history
GPU/CPU meshes and byte-identical GLB output on Apple M5 Pro / Metal. The authored
mesh has 252 vertices, 471 edges, 219 logical faces, 504 triangles, three closed
components and zero boundary edges. The exported assembly has three reusable part
meshes/instances: hollow body, detached lid and curved handle.

The recipe uses actual lid separation, solidification, a recessed front panel,
conforming cut/corner connection, and three Boolean vent openings. Rays through
vents reach the cavity floor while neighboring solid ribs block them. The handle
is authored at x+10 to keep independent parts disjoint; its part pivot rebases it
onto the lid in the assembly. Its feet match the lid top within 2e-6. The closed
lid has an explicit 0.06-unit clearance above the body rim. This is an engine
acceptance asset, not a finished game-art asset or a physical hinge simulation.

Width regeneration from 3 to 3.5 preserves attributes and semantic parts. Rejection,
undo/redo, native save/reopen and continued parameter edits pass. Same-history
GPU/CPU comparisons include IDs. Restoring a parameter after continued editing
compares exact geometry/topology/attributes under ID renaming, since regeneration
allocates fresh IDs. The independent pentagonal-prism fixture also matches the CPU
for five simultaneously selected nonorthogonal profile fillets.

Handle UV diagnostics report three charts, 268 triangles and zero overlaps. Density
ranges from about 61.21 to 2730.69 texels/unit at 512² (ratio 44.61): the circular
harmonic map is bounded and nonfolding, not a uniform-density or low-distortion
unwrap. Diagnostics expose that limitation rather than treating zero overlap as
sufficient texture quality. Body, lid and handle retain UV0, UV1 and corner colors.

Both [closed](verified/crate/crate.glb.validation.json) and
[open](verified/crate/crate-open.glb.validation.json) exports pass Khronos
`gltf-validator` 2.0.0-dev.3.10 with **0 errors, 0 warnings**. Each has 12 informational
messages: 8 external-URI-in-GLB notices and 4 unused secondary-UV objects. Textures
are local external PNG resources, as intended. The independent rigid fixture also
passes with 0 errors/warnings.

[Closed assembly review](verified/crate/crate-closed.png) ·
[Open assembly review](verified/crate/crate-open.png) ·
[Open actual-GLB viewer](verified/crate/crate-open-viewer.html) ·
[Editable native document](verified/crate/document.json) ·
[Program](crate-program.json) · [Assembly](assembly.json) · [Rig](rig.json)

### Reproduce

Requires the pinned Rust toolchain, an actual compute adapter, Python with
`jsonschema`, and Godot for the independent import check. Use a fresh output folder.

```sh
cargo build --release -p mesh-cli
python3 artifacts/articulated-game-assets/verify.py --out artifacts/local/articulated-crate
python3 artifacts/articulated-game-assets/verify-godot.py \
  artifacts/local/articulated-crate/crate.glb \
  artifacts/local/articulated-crate/crate-expectations.json \
  --project artifacts/articulated-game-assets/verified/godot-crate-recheck \
  --disable-animation-optimization
```

The Godot runner accepts `--godot /path/to/Godot` on other systems. Its project path
is restricted to the dedicated verification tree. The explicit animation flag
disables importer key reduction/compression for fidelity checks; it does not change
kernel optimization policy. The crate import policy and default-import difference
are recorded with the engine evidence above.
