# Terrain site modeling — accepted bounded courtyard workflow

Baseline and changed terrain/footprint cases pass on the explicit CPU reference and
**Apple M5 Pro / Metal**. Mesh coordinates, topology, attributes, IDs, resolved
assemblies and all four paired GLB exports match exactly. Optimization remains paused.

- [Interactive baseline/changed, closed/open viewer](workflow/viewer.html)
- [Machine-readable acceptance](workflow/summary.json)
- [Verification scope and commands](verification.md)
- [Feature guide](../../docs/terrain-site-modeling.md) and [checkpoint policy](../../docs/current-state-checkpoints.md)

The native program has 36 steps, 28 reusable parts and 69 assembly instances. It
combines exact-cut grading, an irregular footprint solid, a sampled circular
variable-width approach and a shared profiled Y junction. The footing is inside a
horizontal graded pad; separate Rust tests cover concave outlines, nonflat ridge
bottoms and sloped planes. The raised channel does not excavate the terrain.
These are separate assembly bodies; pedestrian access and hydraulic behavior are
outside this proof.

Both cases use `save_current` on the existing live document. Reopening preserves
exact current mesh IDs, revision and assembly; old request IDs reject explicitly.
The saved copy omits old history, while live undo/redo and replay continue working.
The 64 MiB size bound is unchanged. Each `editable.native.json.gz` decompresses to
a normal native file for the `load` command. Protocol streams are retained as
lossless `protocol.jsonl.gz`; redundant pretty protocol dumps and staged-source
HTML views are omitted. Native files retain the exact source meshes.

![Changed courtyard on Metal](changed-metal.png)
