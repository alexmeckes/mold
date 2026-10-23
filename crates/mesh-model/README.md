# Logical polygon model contract

`PolyMesh` owns typed persistent vertex, face and edge IDs. IDs share one monotonic
`next_id` allocator and are never recycled. Faces have ordered boundaries,
face-local corner UVs and material IDs; edges have seam and crease metadata.
Surviving boundaries retain edge IDs. Face splitting retires the parent and creates two fresh descendant face IDs; extrusion/inset retain the cap ID as semantic continuity. Document undo must keep its allocation
high-water mark even when restoring an older mesh snapshot.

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

The implemented families are primitive/profile constructors, transforms, extrusion,
inset, bridge, split/flip/collapse/delete, bounded bevels and oblique chamfers,
convex profile offsets/hollow extrusion, open/closed sweep, revolve/loft, bend/taper/twist,
quad cut/slide/dissolve, component mirror/arrays, convex-input Booleans and
Catmull–Clark refinement. Operations have deliberately different admissible topology.
Use the [feature guides](../../docs/README.md) for exact contracts; the public
`Operation` enum in `src/lib.rs` is the low-level API.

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

[Mechanical modeling](../../docs/mechanical-modeling.md) adds connected coplanar region
edits with holes, explicit axial mechanical features and complete orthogonal rounded
fillets. Exact Boolean reconstruction retains valid original fragments and preserves protected metadata.
Public types derive input schemas; `mesh_document::schema::bundle()` exposes the schemas
and semantic catalogue. New operations are gated by `mechanical_modeling_v1` in native
program/history/request data. Final publication still uses the configured executor.

The [angled modeling extension](../../docs/angled-modeling.md) adds concave operands,
plane cut/cap/bisect, face-local features and partial fillet chains. These operations
are exposed in Rust/JSONL, generated schemas and parameterized programs. Native data
for the new operations requires `angled_modeling_v1`.

[Articulated game assets](../../docs/articulated-game-assets.md) add attributed
region edits, conforming cuts, convex-prism multi-edge fillets, connected disk UVs
and diagnostics. `assembly`, `articulated` and `collision` expose read-only derived
assets; `game::assembly_export::glb_articulated` exports rigid hierarchies and clips.
These utilities do not introduce skinning, dynamics or automatic collision fitting.

[Finished-asset editing](../../docs/finished-asset-editing.md) adds bounded
convex/concave prismatic bevels, explicit curved-quad reprofile cuts and rail slides,
and reprojected rigid surface attachments with contact diagnostics. Rust operations,
JSONL selection edits and parameterized programs share the same geometry contracts.
Native capability guards cover current content, history and abandoned requests.
Optimization remains paused; topology and projection planning remain on the host.

[Closed path features](../../docs/closed-path-features.md),
[edge flanges](../../docs/edge-flanges.md), and
[feature patterns](../../docs/feature-patterns.md) add integrated enclosure details.
Cyclic grooves/ribs retain a separately editable island; bounded orthogonal edge
attachments extend the footprint; patterns repeat face-local edits atomically.
All retain operation-specific collision, shell nesting, attribute and f32 audits.
Topology planning remains CPU work; the configured executor constructs the recipe.

[Mesh editing primitives](../../docs/edge-split-merge.md) add polygon boundary
subdivision and connected target welds. [Vertex bevel](../../docs/vertex-bevel.md)
truncates convex corners with planar cap refinement; [segmented extrusion](../../docs/extrusion-primitives.md)
extends open boundaries or translates/scales/twists coplanar regions with holes.
All use bounded CPU plans, explicit attribute transfer and normal recipe execution.

[Vertex normal offsets](../../docs/shrink-fatten.md),
[loop shaping](../../docs/loop-shaping.md), and
[attached spin/screw extrusion](../../docs/spin-extrude.md) support explicit
normal weighting, circle/ellipse frames, pinned source-arc redistribution and
segmented axial rotation. All four are available through direct operations,
named selections and parameterized programs. `mesh_shaping_v1` guards current,
historical and retained-request use in native checkpoints. Optimization is paused.

[Boundary offsets](../../docs/edge-offset.md), [wireframes](../../docs/wireframe.md),
[rounded trihedral corners](../../docs/rounded-vertex-bevel.md) and
[spherize](../../docs/spherize.md) provide bounded edge-derived and radial modeling.
All four are available as direct operations, named selection edits and scalar
program edits. Native programs/history/requests require `edge_frame_primitives_v1`.
Offset and wireframe inputs are planar; rounded corners use sampled quadratic
patches. CPU planning/validation and configured recipe execution remain explicit.

[Loop connections](../../docs/loop-connections.md) add internal planar collar offsets,
pinned boundary reconstruction, sampled cubic bridges and developable surface
wireframes. Model, selection and program APIs expose explicit secondary targets;
`loop_connections_v1` guards native programs, history and retained requests.
See the [resampling contract](../../docs/loop-connections.md) for collar reconstruction
and the [surface wireframe contract](../../docs/surface-wireframe.md) for junction bounds.

[Attached curve extrusion](../../docs/attached-curve-extrude.md),
[open-chain offsets](../../docs/open-edge-offset.md), [custom profile bevels](../../docs/custom-profile-bevel.md)
and [guided quad fill](../../docs/guided-quad-fill.md) extend existing boundaries
with explicit path, endpoint, cross-section and patch controls. They reuse root
or patch-boundary topology and expose operation-specific continuation roles.
The contracts bound planar roots, convex perpendicular bevel neighborhoods and
four-sided grids; they do not provide arbitrary remeshing or general bevel junctions.
Original f64 targets and operands are audited against final local feature dimensions.
Topology/attribute planning remains CPU work with configured recipe execution.

[Attached lofts](../../docs/attached-loft.md), [spatial quad patches](../../docs/nonplanar-quad-fill.md),
[variable shells](../../docs/variable-shell.md) and [angled profile bevels](../../docs/angled-profile-bevel.md)
add authored intermediate shape, nonplanar boundaries, vertex-weighted thickness
with holes and nonorthogonal convex rim profiles. Each module bounds work before
validation and audits original f64 targets against final represented features.
Variable shells explicitly publish triangle skins; lofts and patches publish quads.

[Variable-width bevels](../../docs/variable-profile-bevel.md),
[surface-matched bridges and fills](../../docs/surface-blends.md),
[quad shells](../../docs/quad-shell.md) and [three-port branches](../../docs/branch-surface.md)
add positive endpoint widths, sampled boundary-angle checks, quad-preserving
thickness and shared junction topology. Branch correspondence and junction paths
are authored; blend acceptance measures represented triangles rather than analytic
continuity. The [shoulder workflow](../../docs/shoulder-housing.md) composes all five
operations with semantic targets. Optimization remains paused.

[Tapered bevel tips](../../docs/tapered-profile-bevel.md),
[2:1 quad transitions](../../docs/quad-transition-bridge.md),
[pinned quad resampling](../../docs/quad-resample-boundary.md) and
[faceted support offsets](../../docs/surface-support-loop.md) add bounded topology
transitions. All four expose model, selection and scalar-program APIs;
`wrist_topology_primitives_v1` guards current programs, history and retained receipts.
Support offsets partition represented source triangles and produce mixed faces.
The [wrist workflow](../../docs/wrist-housing.md) demonstrates semantic continuation.


[Character foundations](../../docs/character-api.md) add bounded graph-distance
shaping, masks/pins, volume constraints, replayable symmetry/sculpt strokes and local
quad/retopology operations. `character_topology` evaluates coarse cages and explicit
multiresidual state without mutation. `character_skin` owns typed skeleton/weight/morph
definitions, correspondence guards, derived pose diagnostics and actual glTF skin/morph
payloads. Derived character utilities are CPU functions, separate from configured
recipe execution for mesh mutations. Optimization remains paused.

[Organic character tools](../../docs/organic-character-plan.md) add
`character_retopology` for connected projected quad construction, `character_remesh`
for protected triangle patches and planning reports, `character_detail` for explicit
frame transport/reprojection, and `character_weights` for locked weight brushes and
conditioned corrective inversion. Mutations publish regular plans; skin/detail
utilities return guarded explicit derived values. Optimization remains paused.

[Anatomy modeling](../../docs/anatomy-modeling-plan.md) adds bounded intrinsic
surface traces, curve-guided brushes, hard-handle ARAP and authored quad-junction
templates. Geometry lives in the four operation modules; `program_anatomy` resolves
scalar controls and count-checked secondary targets. All native ledgers are guarded
by `anatomy_modeling_tools_v1`. Optimization remains paused.

[Facial modeling tools](../../docs/facial-modeling-plan.md) add physical surface
bands, explicit irregular quad fills, authored target-density remeshing and
volume-constrained ARAP. Each has bounded topology, attributes and precision
contracts, named outputs and scalar-program wrappers. Density/volume diagnostics
are read-only; native histories require `facial_modeling_tools_v1`.

[Subdivision-ready topology](../../docs/subdivision-topology-plan.md) adds mixed-face
quad patch replacement, curved chart inset bands and closed quad-strip removal.
Explicit surface-error bounds, retained boundaries and attribute policies govern
the geometry. Direct operations, named selections and scalar programs share these
contracts; `subdivision_topology_tools_v1` guards all native ledgers.
