# mesh-document

A headless polygon document with typed commands and bounded parameterized programs. The caller supplies an `Executor`; the crate contains no production CPU fallback. `prepare`/`prepare_commands` execute and validate a private preview; `commit` checks the live document ownership and revision before publication. `apply` wraps both. A composite failure publishes none of its intermediate geometry, selections, outputs, history or request record.

IDs reserved by a successfully planned operation remain consumed if execution, later composite work or publication fails. The allocator high-water mark is separate from content/history and never rewinds. Undo/redo restore content while increasing document revision. Abandoning a preview cannot cause its IDs to be reused. Request IDs are idempotent for exactly matching commands and conflict for different commands; replay returns the original receipt without executing or republishing, including after undo.

Named face output roles are unqualified (`cap`, `top`, `inset`, `rim`); vertex and edge roles are namespaced (`vertices.cap`, `edges.boundary`) to avoid kind collisions. An optional operation prefix yields names such as `extrusion.cap`. `ApplyToSelection` resolves against the staged output of preceding commands, so a composite can extrude then inset `$extrusion.cap` without predicting IDs. Named selections are explicit typed entities. Removed entities are pruned from current selections/outputs; resolving an empty selection reports an error. A name shared by unequal selection and output sets is ambiguous and rejected. Revision references include persisted document identity and exact revision; stale, foreign or wrong-kind references fail.

New document identities use 128 bits of OS entropy for collision resistance across processes (creation fails if entropy is unavailable); identity is persisted across reopening. Checkpoints contain schema/capability versions, logical mesh, named selections/outputs, operation commands, backend identity, provenance, history cursor, request ledger and allocator high-water mark. Full validation checks all history snapshots, chain consistency, receipt linkage and ID bounds on load. A canonical FNV checksum detects accidental corruption; it is not cryptographic authentication. The file bound is 64 MiB. Saving writes a unique file beside the destination, flushes/syncs it, renames it atomically and syncs the directory. Save/load never invokes a geometry executor. Loading gives the live object a new private preparation identity, invalidating any preview prepared against another live object while retaining persisted revision references to the same saved document.

Tests use an explicitly named test-only reference executor and cover preview/commit, named composite chaining, backend and validation rejection, atomic failure, stale/foreign plans, idempotent requests, undo/redo, branching allocator behavior, save/reopen and malformed/recomputed-checksum history corruption. The snapshot history is intentionally bounded by checkpoint size rather than presented as a compact production storage engine.


Construction programs support primitive/profile constructors, loft, primitive-operand
Booleans, and selection-based edits including mirror/arrays and subdivision. Programs
regenerate from an immutable base; output/query names express intent while generated
IDs change. Native capability checks inspect current programs, history and request
records, including abandoned branches. See [program contracts](../../docs/parameterized-modeling.md)
and [solid tools](../../docs/solid-modeling.md).

The no-fallback contract concerns the selected executor. CPU planning/preflight is
intentional; Boolean program operands are also constructed and transformed with the
reference evaluator in a private scratch mesh. The configured executor constructs
the published result. Save/load validates persisted data without invoking that executor.

Named `body` program steps now evaluate isolated edited operands through the configured
executor. `boolean_body` references an earlier body and transfers its named face groups
into the result. Repeated `BooleanSolid` operations transfer existing source face and
exact edge-descendant names. See [composable solids](../../docs/composable-solids.md).

The `modeling_primitives_v1` capability gates rounded/slot/regular-polygon profiles,
convex offsets, hollow extrusion, closed sweeps, connected chamfers and deformation
in programs, history and request records. See [contracts and examples](../../docs/modeling-primitives.md).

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

[Articulated game assets](../../docs/articulated-game-assets.md) expose region edits,
prismatic fillets and curved UVs through selection operations and bounded programs.
Native use of these operations requires `articulated_game_assets_v1`; loading older
checkpoints upgrades them only when current content, history and recorded requests
do not contain unmarked newer operations. Assembly and rig manifests remain portable
sidecars resolved against current named selections, outside document history.

[Finished-asset editing](../../docs/finished-asset-editing.md) adds bounded
convex/concave prismatic bevels, explicit curved-quad reprofile cuts and rail slides,
and reprojected rigid surface attachments with contact diagnostics. Rust operations,
JSONL selection edits and parameterized programs share the same geometry contracts.
Native capability guards cover current content, history and abandoned requests.
Optimization remains paused; topology and projection planning remain on the host.

[Closed path features](../../docs/closed-path-features.md),
[edge flanges](../../docs/edge-flanges.md), and
[feature patterns](../../docs/feature-patterns.md) support direct operations,
selection edits and scalar-parameterized programs. The `closed_features_v1` native
capability also covers [live component selections](../../docs/live-component-selections.md).
These store a count-checked face output/query seed and resolve its currently connected
face component each time, allowing later whole-body edits to include newly generated
walls and feature faces. Component definitions are transactional content and persist
through previews, native save/load and history. They are separate from static named
output sets and read-only assembly manifests. Optimization remains paused.

`mesh_edit_primitives_v1` gates edge subdivision, target welds, vertex bevel,
boundary/transform extrusion and `vertex_bounds` queries across saved current
programs, history and retained requests. `mesh_edit::MergeTarget` names a secondary
vertex selection; `program_mesh_edit::MergeTarget` uses a count-checked semantic
program target. See [split/weld contracts](../../docs/edge-split-merge.md),
[vertex bevel](../../docs/vertex-bevel.md) and [extrusions](../../docs/extrusion-primitives.md).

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

The `boundary_shape_primitives_v1` native capability gates
[attached curve extrusion](../../docs/attached-curve-extrude.md),
[open-chain offsets](../../docs/open-edge-offset.md), [custom profile bevels](../../docs/custom-profile-bevel.md)
and [guided quad fill](../../docs/guided-quad-fill.md). All four support direct,
named-selection and scalar-program edits. Custom bevels resolve a separate
exactly-one-face `reference_face` target along with the edge target on every
regeneration. Boundary/frontier roles provide revision-scoped continuation.
Capability guards inspect current programs, history and retained request receipts,
including use hidden by undo and a new branch.

The `elbow_modeling_primitives_v1` capability guards attached lofts, nonplanar quad
fills, variable shells and angled profile bevels across current content, history
and retained receipts. Loft `second` loops and bevel `reference_face` selections
resolve again on replay. Shell weights use explicit named vertex groups or
count-checked program targets, reject overlaps and resolve again on regeneration.
See the [agent guide](../../docs/agent-guide.md) for all four API contracts.

The `shoulder_modeling_primitives_v1` capability guards variable-width profile
bevels, surface-matched bridges/fills, quad shells and three-port branches across
current content, history and retained receipts. All five expose direct, selection
and scalar-program forms. Secondary loops, reference faces, endpoint-width groups
and thickness groups resolve against the staged mesh on each regeneration, with
explicit kind and cardinality checks. See the [shoulder workflow](../../docs/shoulder-housing.md)
and [feature guides](../../docs/README.md) for contracts and runnable JSONL examples.

[Tapered bevel tips](../../docs/tapered-profile-bevel.md),
[2:1 quad transitions](../../docs/quad-transition-bridge.md),
[pinned quad resampling](../../docs/quad-resample-boundary.md) and
[faceted support offsets](../../docs/surface-support-loop.md) add bounded topology
transitions. All four expose model, selection and scalar-program APIs;
`wrist_topology_primitives_v1` guards current programs, history and retained receipts.
Support offsets partition represented source triangles and produce mixed faces.
The [wrist workflow](../../docs/wrist-housing.md) demonstrates semantic continuation.


`character_modeling_v1` guards character shaping, quad flow and retopology in current
content, history and retained requests. Scalar character programs resolve seed/pin/mask
vertex targets on every regeneration. Independent retopology quads are constructors;
attached extrusion/rotation/relaxation use typed selections. [Derived character state](../../docs/character-api.md)
is explicitly serialized alongside the native cage rather than stored invisibly in
the document. Source revision/content guards make rebind and rebuild deliberate.

`organic_character_tools_v1` guards projected strips/bridges/fills and triangle
remeshing across all native ledgers. `program_organic` compiles scalar controls;
bridge second-loop and remesh pin targets resolve again on regeneration.
[Derived skin/detail requests](../../docs/character-api.md) remain read-only with
explicit revision guards and separate serialized state.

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
