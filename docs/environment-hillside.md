# Cottage and trees on sampled uneven terrain

The [recipe](../scripts/environment_hillside.py) combines the native
[terrain tools](terrain-modeling.md), [building controls](environment-building.md)
and [tree controls](tree-controls.md). Its two
[frozen height arrays](examples/environment-hillside/controls.json) describe a
25 × 20 metre site with a 20 × 16 cell grid and explicit southwest–northeast
diagonals. Every support and conformity check uses those piecewise triangles.

Both cases pass on explicit reference and Apple M5 Pro / Metal, with exact source
meshes, assemblies and GLB bytes across executors. See the
retained evidence and checkpoint limitations (`artifacts/terrain-environment/README.md`, archived).

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/verify_environment_hillside.py --mode both --out artifacts/local/my-hillside
python3 -m unittest discover -s scripts -p test_environment_hillside.py
```

The cottage has a level floor and a foundation underside aligned to the terrain
grid. The underside is an inverted heightfield with the opposite diagonal before
rotation, so its final triangles match the ground between samples. Entry-step
heights follow the floor, and their bases account for terrain extrema across each
rectangular footprint. Changing terrain regenerates the foundation, floor and
derived stairs together. This workflow regenerates the Python recipe and replaces
the complete native program; it does not demonstrate a native parameter-only edit.
Scalar parameter regeneration is covered separately by document tests.

The winding strip is clipped at terrain triangles and has 0.12 metre vertical
thickness. It is constructed above the source terrain, then placed with its top
0.08 metre above the ground and bottom 0.04 metre below it. That soil embedding
is intentional assembly overlap. The original source intersection guards remain
unchanged. The strip's `faces` output directly names its reusable assembly part,
without an extra triangulation or whole-source conversion step.

Three deterministic tree recipes vary height, branch reach and crown shape.
Placement uses actual lower root-mesh vertices and the native read-only support
inspector. One rigid frame moves each entire tree; geometry does not deform to
individual support points. Support claims remain sample-scoped. Roots, branches
and crowns are separate overlapping parts rather than fused botanical junctions.

The driver checks closed oriented parts, foundation volume, path volume and
thickness, vertex/centroid conformity, placed root gaps, terrain regeneration,
private prepare/commit, request replay, undo/redo and native reopening. It exports
closed/open door poses. `--mode both` requires exact source meshes, resolved
assemblies and GLB bytes to agree between explicit reference and actual GPU
execution. Support inspection remains a CPU diagnostic in both sessions.
Named clearance checks cover tree instances against the listed house wall, gable
and roof shell instances at a 0.01 metre threshold. They do not certify tree-to-tree
clearance or clearance against stairs, trim, doors and every other scene object.

The accumulated two-scene history exceeds the existing 64 MiB native checkpoint
limit. The workflow retains that rejection, checks that saving changes neither the
mesh nor revision, and keeps live undo/redo separate from persistence. Per-case
checkpoints are built in fresh documents and compared exactly with the regenerated
scene before reopening. This does not add history pruning or increase the limit.

This is a bounded environment composition workflow. It does not add road networks,
terrain streaming, erosion, botanical growth, navigation or continuous whole-scene
collision certification. Optimization remains paused.
