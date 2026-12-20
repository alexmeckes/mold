# Targeted local topology cleanup

`collapse_edge_to` and `rotate_triangle_edge` are explicit **shape-changing**
ordinary modeling operations. Both have direct, named-selection and Scalar program
edit forms; discover their separate envelopes with `describe_operation`.
Native recovery requires `local_topology_cleanup_v1`. They do not enter precise
sessions or precise feature stacks. Historical `edge_collapse`, `edge_flip` and
`merge_vertices` retain their existing semantics and serialized forms.

## Collapse one edge to an authored target

`collapse_edge_to` contracts exactly one existing edge to one of its endpoints or
to an explicit finite f32 position. An endpoint target must name an endpoint of the
selected edge. A direct target uses `{"kind":"vertex","vertex":ID}`; a selection
edit uses `{"kind":"vertex","selection":"$endpoint"}` with a separately resolved
singleton vertex selection. A program edit uses
`{"kind":"vertex","target":TARGET}` with a separate count-checked singleton
vertex target. All three also accept `{"kind":"position","position":[x,y,z]}`;
program coordinates and `max_displacement` are Scalar expressions evaluated with
checked conversion to represented f32 values.

Finite nonnegative `max_displacement` bounds the Euclidean distance from **each
original endpoint** to the target. Endpoint targeting therefore needs a bound at
least as large as the whole selected edge. This is an endpoint-motion bound, not a
surface-error or Hausdorff-distance promise. Contraction can change the silhouette,
delete incident triangles and shrink polygon rings. Position targeting retains the
minimum-ID endpoint as survivor; endpoint targeting retains that chosen endpoint.

The source and candidate must be oriented manifold surfaces with connected vertex
fans. Link and boundary checks reject pinches and invalid connectivity; an interior
edge joining two boundary vertices rejects. Incident holes reject. Explicit quads
can shrink to triangles with their diagonal removed, or retain their diagonal when
they remain quads. Normal, precision and complete-candidate intersection validation
still apply; a displacement bound alone does not authorize a geometrically invalid
result.

The full endpoint stars require matching material/shading and no seam or nonzero
crease. Shared UV0, optional UV1 and color samples must agree exactly per vertex,
with uniform optional-channel presence across those stars. Surviving endpoint
corners copy the survivor's exact channel sample, without averaging; all other
corners keep their original samples. Unrelated geometry and attributes remain
unchanged.

Consume `faces`, `vertices.survivor` and `edges.descendants` after each revision.
`faces` contains surviving affected faces; `edges.descendants` contains surviving
edges incident to the survivor. Removed faces and vertices are absent from live
outputs. Sources are bounded to 4096 faces, 16384 vertices, 32768 edges and 16384
physical triangles.

## Rotate a curved pair of triangles

`rotate_triangle_edge` replaces the common edge of exactly two consistently
oriented triangular faces with the other diagonal. It retains all original vertex
positions exactly, while changing the represented piecewise-planar surface when
the four corners are noncoplanar. It is not a global remesher or automatic quality
improvement rule.

The common projected chart must be strictly convex and nondegenerate, every
source/result triangle must retain positive orientation, and the replacement
diagonal must not already exist. The operation requires compatible material,
shading, UV0 and independently present optional UV1/colors across the chart.
Shared source corner samples must agree bitwise, and each optional channel must
be present on both faces or absent on both. Corner samples are retained exactly;
interior field interpolation changes with the diagonal and need not preserve the
old interior field.
Protected removed edges and incompatible fields reject. Boundary edge policies
and unrelated geometry remain unchanged.

`max_deviation` limits a conservative common-chart height-difference bound between
the old and new triangle surfaces. It compares represented surfaces in that
common projection, rather than sampling nearest points or claiming analytic
surface fidelity. `max_normal_angle_degrees` separately bounds every source/result
triangle-normal pairing, with a finite bound in `[0,180]` degrees. Both controls are Scalar expressions in programs; program
targets must resolve exactly one count-checked edge. Geometry, numerical and full
candidate validation can reject even when these two controls are permissive.
Source and result folds must each be acute, and interval rounding can conservatively
reject bounds close to numerical uncertainty. Sources are bounded to 4096 faces,
16384 vertices and 16384 represented triangles.

Consume `faces` and `edges.rotated`; use current named outputs or semantic targets
instead of retaining the replaced numeric edge ID.

## Editable example and recovery

Run [the JSONL example](examples/local-topology-cleanup.jsonl) in an explicit
reference session:

```sh
target/release/mesh-cli run --reference < docs/examples/local-topology-cleanup.jsonl
```

It creates a plane and contracts its bottom edge to a separately selected endpoint,
then changes the retained displacement bound. Regeneration starts from the
immutable program base and resolves the edge and endpoint again. A failed bound,
target count or later command leaves the document and revision unchanged. Preview,
commit, replay, undo/redo and native recovery use the ordinary transaction API in
the [agent guide](agent-guide.md#revisions-previews-and-recovery).

The small reference-executor document tests cover discovery, endpoint and position
targets, Scalar regeneration, atomic failures and native replay. Geometry tests
supply the operation-specific topology, field and deviation checks. These contracts
do not establish new performance results or broader workflow acceptance.

## Forearm panel workflow

The [integration test](../crates/mesh-cli/tests/forearm_cleanup.rs) starts from a
fixed four-quad curved patch. It cuts a central panel, triangulates the upper-left
patch, splits an exterior edge and triangulates that affected upper-left patch
again, collapses the new inner half to its existing panel
endpoint, rotates a curved pair inside the panel, then insets and raises the cap.
The collapse uses `max_displacement: 0.625`; rotation uses `max_deviation: 0.03125`
and `max_normal_angle_degrees: 30`. Inset width and cap translation are both 0.125.
These inputs are fixed independently of the acceptance results.

Triangulation retires face IDs, so the inset resolves the original physical panel
domain again with fixed bounds and a count of seven faces. Each cleanup edge
resolves to exactly one edge. The collapse must remove one vertex and retire at
least one triangle; this fixture's collapse also preserves its represented surface.
Rotation must preserve every vertex position while producing a nonzero sampled
surface change below its supplied bound. The sampling check is independent
workflow evidence, separate from the operation's conservative height-bound audit.
Final checks require the requested cap translation and unchanged outer perimeter.

The test compares every stage between CPU reference and actual GPU recipe
execution, and reopens both native checkpoints. Run it with an available adapter:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo test --locked --release -p mesh-cli --test forearm_cleanup
```

Default temporary output is removed after success. Set `GEOMETRY_FOREARM_REPORT_DIR`
to a fresh absolute directory under `artifacts/local/` to retain a run. This is an
open faceted forearm patch; it does not establish solid thickness or rendered
appearance. Topology planning and publication validation remain on CPU.
Optimization is paused.

The retained report (`artifacts/local-topology-cleanup/summary.json`, archived) records
33 passing focused CPU tests plus the eight-stage workflow on CPU reference and
Apple M5 Pro / Metal. Every stage mesh matches exactly and both native checkpoints
reopen exactly. The final patch has 33 vertices, 34 logical faces and 56 represented
triangles. Sampled rotation deviation is about 0.007735 against the authored
0.03125 bound; this measurement is separate from the operation's conservative
height-bound audit. The compressed evidence (`artifacts/local-topology-cleanup/evidence.tar.gz`, archived)
contains logs, transcripts, meshes, checkpoints, viewers, source and binary hashes.
Full workspace/GPU suites and private native capability unit tests were not run.
