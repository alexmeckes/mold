# Vertex paths and surface refinement

Three explicit ordinary-session primitives extend topology editing:

- `connect_vertex_path` connects an ordered list of existing vertices across a
  selected face domain. Each semantic vertex target resolves to exactly one vertex.
- `knife_vertex_path` accepts exact existing vertices as endpoints or transverse
  crossings of a surface-space polyline.
- `subdivide_surface_faces` refines explicit quad surfaces along their stored
  physical triangles, preserving the represented geometry and triangle fields.

All three support direct operations, named selections and editable Scalar programs.
Use `describe_operation` for their separate envelopes. Historical `knife_path` and
`subdivide_faces` retain their original contracts. These additions do not extend
precise sessions, introduce shortest-path routing, smooth the surface or guarantee
all-quad output. Optimization remains paused for this work.

See the [knife and ordered-vertex contract](knife-path.md#exact-existing-vertices-and-ordered-connections)
and [physical refinement contract](face-subdivision.md#explicit-quad-surfaces)
for topology, attribute, precision and resource bounds.

## Combined armor workflow

The [integration test](../crates/mesh-cli/tests/armor_plate.rs) starts from an open
4-by-4 quad plate. Its four raised outer corners use explicit quad diagonals;
the center is planar. Named selections identify the route vertices, panel and
corner to refine. Through the public JSONL API it:

1. Connects three ordered existing vertices across four faces.
2. Cuts a panel diagonally between existing vertices.
3. Refines one warped corner using its original two physical triangles.
4. Insets the panel by 0.125.
5. Raises its cap by 0.125.

The first three stages audit original vertex identity and positions, represented
surface area, affine UV0/UV1 and RGBA, and sampled bidirectional surface distance.
The inset and extrusion intentionally change the geometry. Final assertions check
40 vertices, 36 logical faces, 60 represented triangles and 0.375 added wall area.
The test compares all five materialized CPU-reference and GPU meshes exactly and
reopens both native checkpoints. Topology planning and validation remain on CPU;
GPU execution constructs the recipes without a reference fallback.

This is a bounded open faceted armor surface with a raised panel. It does not
establish solid thickness, arbitrary vertex-fan support or rendered appearance.

The retained report (`artifacts/armor-plate-primitives/summary.json`, archived) records
32 passing focused CPU tests and one passing paired workflow on CPU reference
and Apple M5 Pro / Metal. All five stage meshes matched exactly and both native
checkpoints reopened exactly. The compressed evidence (`artifacts/armor-plate-primitives/evidence.tar.gz`, archived)
contains source hashes, test logs, request/response transcripts, stage meshes,
checkpoints and viewers. The full workspace/GPU suites were not run.

Run from the workspace root with the pinned toolchain and an available GPU:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo test --locked --release -p mesh-cli --test armor_plate
```

The test removes its temporary output on success. To retain an inspectable run,
set `GEOMETRY_ARMOR_REPORT_DIR` to a fresh absolute directory under
`artifacts/local/`; it must not already exist. Do not overwrite retained evidence.
