# Cuts on represented triangle surfaces

`split_surface_edges`, `knife_surface_path` and `cut_surface_loop` are ordinary
modeling operations with direct, named-selection and Scalar program edit forms.
Discover each form with `describe_operation`; their native recovery capability is
`surface_triangle_cutting_v1`. They are separate from precise sessions and precise
feature stacks. Historical `split_edges` and `knife_path` retain their contracts.

## Geometry and fields

These operations preserve the represented surface, including a warped quad's
stored physical diagonal. They retain all original vertex IDs and coordinates.
Affected explicit quads become children of their original physical triangles;
unaffected explicit quads retain their face IDs and diagonal policies. No global
triangulation, bilinear smoothing or diagonal switching is implied.

UV0, independently present UV1 and RGBA, material and shading follow their original
source faces and physical triangles. Ordinary planar polygons retain the existing
affine-field restrictions of the underlying knife operation. Separate incident charts remain separate.
Split source edges inherit seam and crease; new interior edges use false/zero.
Inserted source-edge corners use the same endpoint order and interpolation weights
on both incident faces. Agreeing endpoint charts remain exactly continuous there;
authored discontinuities stay separate. Cut children reuse these edge stencils
instead of re-evaluating boundary samples in independently rounded face charts.
Remote faces and fields remain unchanged. A generated entity's ancestry names the
original source face rather than an intermediate conversion face. Inputs and the
complete candidate undergo topology, field, precision and intersection validation
before atomic publication.

## Split polygon edges

`split_surface_edges` takes 1..256 unique existing polygon edges and 1..32 finite,
strictly increasing fractions in `(0,1)`. Fraction direction follows the source
edge's stored endpoint order. Every incident face conforms, including an
unselected neighbor. An implicit quad diagonal is not a selectable polygon edge.
Ordinary planar faces retain the existing edge-split field contract: new boundary
corners interpolate that face's source edge. Their interior triangulation may
change, so non-affine interior fields on ordinary polygons are not guaranteed
unchanged. Explicit quads instead retain their original physical-triangle fields.

Consume `faces`, `physical_triangles`, `vertices.inserted`, `edges.descendants`
and `edges.diagonals`. `physical_triangles` contains final triangular descendants
of affected explicit faces; ordinary planar split polygons may remain polygons.
The source bounds are 4096 faces, 16384 vertices, 32768 edges and 16384 represented
triangles. Results are bounded by 16384 faces, 32768 vertices, 49152 edges and 32768
represented triangles. Precision and short-segment guards can reject otherwise
valid fractions.

## Author a path on the physical surface

`knife_surface_path` takes 1..128 unique faces and 2..65 finite world-space points.
Each segment must lie on the represented surface. Explicitly author a bend where
the path crosses a physical fold, including a stored quad diagonal inside one
logical face. The operation does not project controls or search for a route.
Exact source vertex contacts may be reused; near misses are not snapped.
Self-crossings, overlaps, ambiguous contacts and dangling inserted interior ends
reject. Shared intersections conform every incident face.

Consume `faces`, `cut_faces`, `edges.cut`, `vertices.inserted` and
`vertices.reused`. Authored controls remain ordinary represented f32 positions;
Scalar programs retain authored f64 calculations until checked conversion. Use
count-checked face targets and resolve them again on regeneration.

Sources are bounded to 4096 faces, 16384 vertices and 16384 represented triangles.
The private expanded candidate is bounded to 8192 faces, 32768 vertices and 32768
triangles, with at most 1024 inserted vertices and 1024 cut pieces. Existing knife
precision and polygon-ring bounds remain in force. A resulting cell may be a
planar polygon with more than four corners or holes; use `triangulate_faces`
explicitly when a downstream primitive requires triangles or quads.

## Retain both sides of a closed cut

`cut_surface_loop` requires 4..65 points with the last exactly repeating the first.
The selected domain must be connected and have a perimeter. The loop stays inside
that perimeter and must split the domain into exactly one inside and one outside
component. A closed source domain, perimeter contacts and ambiguous classification
reject. Both sides remain attached in the result.

The operation adds `inside`, `outside` and `edges.boundary`;
`edges.boundary` aliases `edges.cut`. These names support later semantic edits
without retaining generated numeric IDs. Face roles are namespaced by an output
prefix: an edit named `cut` publishes `cut.inside`.

The [ordinary program example](examples/surface-triangle-cutting.jsonl) cuts a
plane, resolves both sides and regenerates an authored control. Run it with an
explicit reference executor:

```sh
target/release/mesh-cli run --reference < docs/examples/surface-triangle-cutting.jsonl
```

Folded inputs use the same envelopes, with explicitly authored on-surface bends.
See [knife paths](knife-path.md) for ordinary planar cut restrictions and
[physical refinement](face-subdivision.md#explicit-quad-surfaces) for a separate
subdivision operation.

## Shoulder patch workflow

The [integration test](../crates/mesh-cli/tests/shoulder_surface.rs) starts from
four warped quads with frozen source coordinates and explicit diagonals. Through
the public JSONL API it splits an outer edge, traces an open cut across folds,
cuts a closed central panel, triangulates its inside, insets it, splits the original
panel boundary, then raises the cap. The first four stages preserve source vertices,
area and affine fields and check sampled bidirectional surface distance. The later
boundary split checks the same invariants against the inset result. Inset and
extrusion intentionally change the surface; the raised cap must move
by the authored 0.125 along Z and retain the original outside perimeter.

The test compares every stage between explicit CPU reference execution and the
configured GPU, and reopens both native checkpoints. It requires a GPU adapter:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo test --locked --release -p mesh-cli --test shoulder_surface
```

Temporary output is removed after a successful default run. To retain it, set
`GEOMETRY_SHOULDER_REPORT_DIR` to a fresh absolute directory under `artifacts/local/`.
This workflow exercises an open faceted shoulder patch, without solid thickness
or a rendered appearance guarantee. Topology planning and validation remain on
CPU; the chosen executor constructs the recipes. Optimization is paused.

Order matters: the existing surface-inset guard limits width to 20% of the shortest
source edge. Refining the boundary before the 0.125 inset violates that guard on
this fixture. The workflow insets first, then refines the original boundary,
keeping its source coordinates, cut outline, inset width and extrusion unchanged.

The retained report (`artifacts/surface-triangle-cutting/summary.json`, archived) records
38 passing focused CPU tests and one paired workflow on CPU reference and Apple
M5 Pro / Metal. All seven stage meshes match exactly and both native checkpoints
reopen exactly. The final open patch has 47 vertices, 55 logical faces and 81
represented triangles. The compressed evidence (`artifacts/surface-triangle-cutting/evidence.tar.gz`, archived)
includes both ordering attempts, transcripts, meshes, checkpoints, viewers, logs
and source/binary hashes. Full workspace/GPU suites and private native capability
unit tests were not run.
