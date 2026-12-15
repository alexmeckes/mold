# Static GLB inspection

`mesh_glb_check.check_glb(path)` calls the Rust CPU verifier in `mesh-cli` to
inspect self-contained glTF 2.0 binary files. The verifier decodes the drawn
triangle positions and computes bounds from them. Standalone SDK calls can
locate the binary through `MESH_GEOMETRY_BINARY`.
Malformed, unsupported and over-budget inputs raise `GlbCheckError`, a
`ValueError` subclass with a short diagnostic. Geometry defects produce a report
with `ok=False`. An open, otherwise manifold sheet can have `ok=True`; require
`counts.closed_outward` on each instance when checking closed pieces.

```python
from mesh_glb_check import check_glb

report = check_glb("assembly.glb")
assert report["ok"], report["issues"]
for piece in report["instances"]:
    print(piece["name"], piece["bounds"], piece["counts"]["triangles"])
```

The report contains `coordinate_system: "native_z_up_metres"`, whole-scene
`bounds`, `counts` (`instances`, `drawn_triangles`, `decoded_triangles`), an
`instances` list and `issues`. A list entry is one drawn mesh node, with `node`
(index), `name` (node name or empty string), `mesh` (index), `mesh_name`, `bounds`
and `counts`. Names are labels, need not be present or unique, and are never used
to identify nodes internally. Callers imposing named-piece requirements must
check exact names and reject duplicates. Bounds have `min` and `max` XYZ arrays;
empty scenes have null bounds and fail the geometry report.

Only the default active scene (`scene`, or scene zero if omitted) is drawn.
Parent and child transforms compose using glTF column-major matrices or TRS,
including quaternion rotations and repeated mesh instances. A node cannot have
both matrix and TRS. Singular transforms, non-unit quaternions (norm error above
`1e-6`), cycles, repeated roots and multiple-parent node hierarchies reject.
World glTF Y-up coordinates are converted by **`(x, y, z) -> (x, -z, y)`** into
native Z-up metres. This is the inverse of the native exporter's root rotation.
No unit scale is inferred from names or metadata. Orientation and volume use the
[glTF 2.0 front-face convention](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html#meshes):
a negative **global** transform determinant changes front-facing winding to
clockwise. The inspector reverses transformed triangle order for that case before
computing orientation and volume. Thus an outward source shell remains outward
under one reflection, including an inherited parent reflection; two reflections
restore the positive-determinant convention. Truly reversed source winding remains
inward under either parity. Bounds and triangle counts are unaffected. These are
drawn-convention metrics, rather than raw transformed-index winding metrics;
`closed_outward` and signed-volume fields follow the same convention.

Indexed and unindexed TRIANGLES are supported, with FLOAT VEC3 POSITION,
unsigned byte/short/int indices, accessor byte offsets, buffer-view offsets and
byte strides. The implementation validates accessor bounds/alignment and
position finiteness. Declared POSITION bounds, when supplied, must enclose decoded
positions after conversion to the accessor's float32 precision; they never supply
the reported piece bounds. Bounds cover drawn positions only, excluding unused
position records. All mesh definitions are decoded and validated, including
inactive ones; `decoded_triangles` counts them once while `drawn_triangles`
counts active instances. Non-position attributes are reference/range checked but
not audited for shading quality. Embedded image bytes and materials are not
rendered or verified.

Per-instance counts identify exactly equal **world-space position tuples** across
primitive/material boundaries and native per-corner position duplication. There
is no rounding, tolerance welding or mutation of the file. Counts include
`position_vertices`, `triangles`, `boundary_edges`, `nonmanifold_edges`,
`nonmanifold_vertices`, `winding_conflicts`, `degenerate_triangles` and
`duplicate_triangles`. Duplicate detection ignores triangle ordering/winding.
`closed` requires an edge/vertex manifold with no boundary;
`consistently_oriented` records the edge winding test. `components` counts
edge-connected triangle components. For closed, consistently oriented,
nondegenerate, duplicate-free pieces, `signed_volume` and
`minimum_component_signed_volume` contain computed world-space cubic metres.
Otherwise those values are null. `component_signed_volumes` is a diagnostic
list of at most 64 volumes (`component_volumes_truncated` states truncation).
`closed_outward` requires **every** component to have strictly positive volume;
positive aggregate volume alone does not satisfy it.

Volume/area arithmetic is floating point. Extreme small features or cancellation
can limit numerical interpretation; this is not an exact-predicate volume proof.
The check does not establish global self-intersection freedom, collision
clearance, nesting semantics, solid-union correctness, surface fidelity,
materials, UVs or normals. Separate pieces are inspected separately, so their
shared or overlapping geometry is not a duplicate-surface defect here. An
expected geometry/placement comparison still needs independently authored targets
and caller-supplied tolerances.

This deliberately strict static subset rejects extension declarations/objects,
skins, morph targets/weights, animations, sparse accessors, external/data URI
buffers or images, matrix accessors and non-TRIANGLES primitives. Optional extra
GLB chunks and missing embedded binary chunks reject. It is an inspector for
static exports, not a general glTF viewer.

Fixed limits: 64 MiB file, 4 MiB JSON, 4096 records per table, 1024 drawn mesh
instances, 250,000 decoded POSITION records, 250,000 decoded triangles and
500,000 drawn triangles. Decoded accessor scalar/vector records have an aggregate
one-million budget; individual index accessors have a 750,000 index limit.
Transform/position magnitudes are capped at `1e30`; node/mesh names at 256
characters. Reports contain per-instance summaries, never decoded triangles.
Parsing reads at most the file limit plus one byte; topology uses bounded
linear-size tables and component traversal, without pairwise triangle tests.

Focused CPU checks: `python3 scripts/test_mesh_glb_check.py`. They include a
retained native GLB when present, generic generated binary fixtures, hierarchy,
single/inherited/double reflections, true reversed winding, strided accessors,
many disconnected triangles, disconnected reversed components and
malformed/unsupported input negatives. Blender runtime exports can be inspected
with the same public function; Blender is not a runtime dependency.
