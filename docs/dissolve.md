# Shape-preserving dissolve

`dissolve_vertices`, `dissolve_edges_region`, and `dissolve_faces` remove redundant
polygon topology through ordinary model plans. They are available as direct
operations, named selection operations, and count-checked program edits. The older
`dissolve_edges` operation retains its disjoint face-pair contract.

Discover the current schemas with `describe_operation`; the
[runnable example](examples/dissolve.jsonl) uses semantic program targets and named
outputs. Run it from the workspace root with:

```sh
cargo run --locked --release -p mesh-cli -- run --reference < docs/examples/dissolve.jsonl
```

`dissolve_vertices` accepts 1–256 unique live vertices. Every selected polygon corner
must lie strictly between the surviving preceding and following corners of its ring,
with perpendicular residual at most `1e-7` times that surviving segment length. All
incident polygons are edited together. At least three corners remain in each ring.
Ordinary planar polygons and named holes are supported; explicit quad diagonals are
rejected. A selected corner cannot touch an edge marked as a seam or with nonzero
crease. UV0, UV1 and RGBA values at removed corners must agree with interpolation
between their surviving neighbors. Each incident face must also have affine UV0 and any optional UV1/color fields,
because corner removal can change interior triangulation. Incident faces keep their
own separate charts, material, shading and surviving corner samples.

`dissolve_edges_region` accepts 1–256 unique interior edges. Their incident faces
form connected groups, and each group becomes one polygon. All internal boundaries
of that union disappear, including additional internal edges not explicitly selected.
Groups may share adjacent edge chains and may be separate from each other.
`dissolve_faces` accepts 2–256 unique faces forming one connected region. The merged
region must have one outer ring, at most 16 holes, and 3–64 corners per ring. Existing
hole names survive when their complete boundary survives; newly exposed holes receive
`region_hole_N` names. Interior vertices unused by the result are removed.

Merged faces must be coplanar and consistently oriented, with matching material and
shading. Every removed seam or creased edge causes rejection. Shared vertex samples
must agree exactly across the selected charts, optional channels must be present on
all selected faces or none, and each UV0/UV1/color channel must describe one common
affine field over the entire union. This restriction preserves the represented field
when the union is triangulated differently; it rejects continuous fields with an
interior bend. Affine and collinear interpolation checks allow f32 arithmetic residuals
up to eight f32 epsilons times the evaluated channel scale (at least one). Values are
copied from source corners; charts are never averaged.

All three operations require sources bounded by 4,096 faces, 16,384 vertices and
16,384 derived triangles. They validate the complete source and private candidate
before publication. Invalid geometry, protected topology, incompatible fields, missing
IDs, duplicate selections and exhausted ID space reject atomically.

The `faces` output names edited incident faces or newly merged faces. The
`edges.boundary` output names their surviving polygon boundaries. Merged face
provenance records every source face; vertex dissolve retains the incident face IDs
and self provenance. Removed IDs are not published as live output roles. Named
outputs and program targets resolve again after regeneration; direct IDs remain
revision scoped. See the [agent guide](agent-guide.md) for previews and recovery.

Execution keeps the standard boundary: CPU topology planning, the configured
reference or GPU recipe executor, and CPU publication validation. These operations
make no performance claim.
