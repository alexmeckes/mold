# mesh-model

Logical polygon geometry, bounded operation plans, validation and recipe execution
contracts. Runtime optimization is paused.

## Mesh identity and execution

`PolyMesh` owns typed persistent vertex, face and edge IDs. IDs share one monotonic
`next_id` allocator and are never recycled. Faces have ordered boundaries,
face-local corner UVs and material IDs; edges have seam and crease metadata.
Surviving boundaries retain edge IDs. Face splitting retires the parent and creates
two fresh descendant face IDs; extrusion/inset retain the cap ID as semantic
continuity. Document undo must keep its allocation high-water mark even when
restoring an older mesh snapshot.

`plan(source, operation)` produces a self-contained `OperationPlan`. It checks the
source and candidate independently on CPU, but this is a planner/preflight oracle,
not the production geometry executor. The production executor consumes position
and face construction recipes on GPU, reads the actual result, and validates it.
`evaluate_reference` is the CPU oracle for tests and planning checks. The document
program compiler also uses it to build/transform a Boolean primitive operand in a
private CPU scratch mesh; final output still goes through the configured executor.

Position recipe arithmetic is ordered: start at `[0,0,0]`, add each source position
times its weight in term order, compute each matrix row as `(x+y)+z`, then add the
offset. There are at most 64 source terms. Face recipes carry stable output IDs
and GPU corner construction. `CapFromFace` copies source corner UVs to mapped
vertices. `SideFromEdge` derives `[old_a, old_b, top_b, top_a]` on GPU with UVs
`[[0,0],[1,0],[1,1],[0,1]]`. Other faces use source-corner or explicit-corner recipes.
The `topology` field is an expected ID/metadata template; new vertex positions in
it may be placeholders and must not be published as executed geometry.

## Validation and representation

Bounds include 100,000 vertices/faces, at most 64 corners per boundary, 16 named
holes and at most 1,024 total corners per face (all limits apply together). Additional
operation, triangulation and spatial budgets can reject smaller inputs. Coordinates
and attributes must be finite. Ordinary polygons use planarity tolerance
`1e-5 * max(face_extent, 1e-20)`; self-crossing, repeated-corner and degenerate faces
reject. No implicit repair runs on rejection.

Faces can have named inner boundaries, per-corner UVs, material IDs and flat/smooth
shading. An optional `QuadDiagonal` declares a bounded piecewise-planar quad surface;
ordinary nonplanar polygons still reject. Derived triangulation preserves boundary
and source-corner mapping. The renderer does not choose the diagonal. Creases affect
split normals, while subdivision accepts binary crease weights only.

Full `validate` checks manifold orientation, complete vertex fans and bounded BVH
plus exact integer/rational triangle contact rejection. Contacts must belong to
actual shared topological simplices. `validate_topology` omits the spatial stage.
Ray/nearest queries are approximate f64. Global surface-contact rejection is not a
general inside/outside classification of disconnected shells.

Booleans additionally require closed outward convex inputs, use owned exact rational
BSP clipping, and validate reconstructed f32 output. Their outputs may be concave or
contain cavities, but such meshes are not eligible as subsequent Boolean inputs.
The additional `BooleanSolid` operation accepts validated concave sources and
orientation-certified concave operands, including repeated cavity edits, under the
[composable-solid](../../docs/composable-solids.md) and
[angled-modeling](../../docs/angled-modeling.md) contracts. Clipping work and represented
f32 geometry bounds still apply. The numerical libraries provide integer and rational
arithmetic; they do not supply geometry algorithms.

## Outputs and provenance

Face output roles include `cap`/`top` and `side_faces`/`sides` for extrusion,
`cap`/`inset` and `rim` for inset, and `faces` for primitive/split/bridge outputs.
Vertex roles include `created` and `cap` when relevant. Edge role `boundary` is the
cap perimeter when present, otherwise the resulting mesh's open boundaries.
`provenance` maps every output face to source face IDs, with an empty list for
new primitive/unrelated faces.

Output roles are operation-specific. Loft publishes cap/wall/hole names; repetition
publishes copied instances; subdivision publishes quads; Booleans distinguish source,
operand and cut surfaces. The document layer prefixes and namespaces these roles.
Operand-origin Boolean faces have empty source-document ancestry to avoid inventing
links when independently allocated IDs overlap.

## Find the implementation

| Responsibility | Entry points |
| --- | --- |
| Core types, `Operation`, planning dispatch and validation | [`src/lib.rs`](src/lib.rs) |
| Operation geometry and bounded construction | Operation-specific modules in `src/`; use the [feature index](../../docs/README.md) to find the contract |
| Connected explicit profile networks | [`quad_profile_network.rs`](src/quad_profile_network.rs); [contract](../../docs/quad-profile-networks.md) |
| Local profiled quad junctions | [`quad_profile_graph.rs`](src/quad_profile_graph.rs); [contract](../../docs/quad-profile-graphs.md) |
| Dimensional profile guides, inverse charts and junction cores | [`dimensional_profile_junction.rs`](src/dimensional_profile_junction.rs); [module map below](#dimensional-profile-junctions), [contract](../../docs/dimensional-junction-modeling.md) |
| Branching sampled quad relief | [`quad_detail_graph.rs`](src/quad_detail_graph.rs); [contract](../../docs/quad-detail-junctions.md) |
| Quad bevel paths, corners and endings | [`quad_bevel_route.rs`](src/quad_bevel_route.rs), [`quad_bevel_route_controls.rs`](src/quad_bevel_route_controls.rs) |
| Existing chain/corner geometry shared by bevel operations | [`quad_chain_bevel.rs`](src/quad_chain_bevel.rs), [`quad_corner_bevel.rs`](src/quad_corner_bevel.rs) |
| Subdivision geometry | [`subdivision.rs`](src/subdivision.rs); finite fitting and constraints use `subdivision_*` modules |
| Skin, topology, detail and pose-derived values | `character_*` modules; [character API](../../docs/character-api.md) |
| Transactions, semantic targets and replay | Separate [`mesh-document`](../mesh-document/README.md) crate |
| Production recipe execution | Separate [`mesh-gpu/src/modeling.rs`](../mesh-gpu/src/modeling.rs) |

The quad-route planner is split by construction phase: [topology validation](src/quad_bevel_route/topology.rs),
[profile sections](src/quad_bevel_route/sections.rs), [face construction and audits](src/quad_bevel_route/faces.rs),
and [semantic output publication](src/quad_bevel_route/outputs.rs). Its entry point
keeps that order explicit; phase state stays private to the module.

Derived character, assembly and collision utilities include CPU-only calculations;
they do not all produce operation plans. Mesh mutations publish through the
configured executor. The separate resident triangle experiments do not implement
this polygon document path.

Discover public input types and output roles through `describe_operation`/`schema`.
The [agent guide](../../docs/agent-guide.md#extend-an-operation-across-layers) lists
registration points, and the [feature index](../../docs/README.md) covers current
modeling families and their distinct topology, precision and attribute contracts.
Recorded workflow results belong in [verification history](../../docs/verification-history.md).

### Dimensional profile junctions

Start at `dimensional_profile_junction::build`, which composes coarse shaping,
core reconstruction and source-to-result audits. The private modules separate
the following responsibilities:

| Change | Module |
| --- | --- |
| Source selection, anchors, fixed boundary and coarse placement audits | [`shape.rs`](src/dimensional_profile_junction/shape.rs) |
| Legacy mapping and physical band/fillet targets | [`sections.rs`](src/dimensional_profile_junction/sections.rs) |
| Inverse background coordinates and numerical certification | [`normal_chart.rs`](src/dimensional_profile_junction/normal_chart.rs) |
| Quad-strip station correspondence and dimensional-delta transport | [`normal_sections.rs`](src/dimensional_profile_junction/normal_sections.rs) |
| Central patch construction | [`core.rs`](src/dimensional_profile_junction/core.rs) |
| Source fixtures, integration tests and explicit diagnostic entry points | [`tests.rs`](src/dimensional_profile_junction/tests.rs) |

The inverse mapping is opt-in. Preserve default omission, arithmetic order,
station identity and independent precision/contact/distance guards when editing
it. The original panel's inverse samples pass, but its coarse world-f32 targets
still reject; the [retained verification](../../artifacts/inverse-profile-charts/verification.md)
separates this limit from the passing small-motion API control.

Document adapters live in
[`program_dimensional_junction.rs`](../mesh-document/src/program_dimensional_junction.rs).
The Python drivers
[`probe_original_dimensional_junction.py`](../../scripts/probe_original_dimensional_junction.py)
and [`verify_curved_dimensional_control.py`](../../scripts/verify_curved_dimensional_control.py)
exercise the original and synthetic cases separately; use `--help` for their
explicit modes and fresh output paths.

## Verify changes

Use the focused operation tests in [`tests/`](tests/) for geometry, fields, roles
and rejection behavior. Preserve arithmetic order and original f64 targets when
refactoring: exact CPU/GPU agreement and feature-relative f32 bounds depend on them.
Actual GPU claims require the relevant `mesh-gpu` integration tests on an adapter.
See [contributing](../../CONTRIBUTING.md) for commands and evidence rules.
