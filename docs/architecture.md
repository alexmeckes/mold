# Architecture for an AI first mesh kernel in Rust

Status reviewed October 22, 2026. This document separates the implemented engine
from its longer-term target architecture. The [README](../README.md) and
[feature guides](README.md) are the current capability reference.

## Implemented boundary

The logical polygon path (`mesh-model`, `mesh-document`, `mesh-cli`) supports primitives,
profiles with named holes, extrusion/revolve/sweep/loft, bounded local and quad edits,
bevels, mirror/arrays, convex-input Booleans, composable Booleans with concave sources
and orientation-certified concave named operands, convex profile offsets/hollow extrusion, closed sweeps,
oblique connected chamfers, complete and partial orthogonal rounded fillets, holed/concave region
edits, axial mechanical features, bend/taper/twist, and Catmull–Clark refinement. It includes
parameterized programs, semantic outputs, atomic previews/publication, history, native
checkpoints, generated input schemas, OBJ interchange and an HTML snapshot viewer.

CPU code plans topology, triangulates, prepares primitive constants and clips Booleans.
Primitive Boolean operands use a CPU scratch mesh; named edited bodies use the configured
executor, with placement on the CPU. Profile offsets, frame transport and nonlinear
deformation setup also run on the host. GPU recipes
construct positions and corners; actual output is read back and validated before
publication. There is no implicit CPU executor fallback. Retained GPU snapshots can
reuse source buffers, but the document does not keep an entire edit sequence resident.
Ordered maps and full snapshots implement storage/history today.
[Placement-only subassembly edits](incremental-placement.md) additionally reuse a
current-document preparation: immutable prototypes/group definitions and unchanged
root subtrees. It is cleared or replaced when current state changes and is absent
from native/history snapshots. [Parameter-only updates](incremental-parameters.md)
reuse this proof only when evaluated changes are confined to group-pattern consumers;
other changed consumers take full regeneration. This is not general incremental
mesh regeneration.

A separate triangle prototype implements resident edge splits, shared face patches,
parallel dependent branches, incidence lookup, candidate scoring and winner-only
publication. Static layout comparisons and the measured performance gate belong to
that prototype. They do not select the polygon engine's final storage layout or prove
its speed. See [prototype usage](prototype-usage.md) and the
[latest performance evidence](reuse-profiling-benchmark.md).

**Optimization remains paused.** Core modeling is being developed before the broader
GPU scaling gate closes. Exact represented-f32 surface-contact checks are implemented
in the polygon path; certified GPU predicates and broad backend portability remain open.
See [solid modeling](solid-modeling.md) and [quad modeling](quad-and-hard-surface-modeling.md)
and [new modeling primitives](modeling-primitives.md) for bounded contracts and verification.

## Explicit topology editing

[Face conversion](face-conversion.md) publishes the existing surface triangulation as
editable logical faces, or joins explicitly selected triangle pairs into diagonal
quads without changing their represented surface or corner fields. [Vertex slide](vertex-slide.md)
moves corners on adjacent source-edge rails. [Rip](rip.md) duplicates vertices on an
explicitly chosen face fan and opens only the requested seam or implied vertex-fan
boundaries. It does not add closing walls. These operations use the existing CPU
planner, configured construction executor and complete publication validation.

Programs resolve both rip selections again on regeneration and check their cardinality
and dependencies. The append-only `topology_editing_v1` native capability guards each
new operation in current content, history and retained requests. Named output roles
and provenance retain the same revision-scoped API contract. Optimization is paused.

## Connected edge-finishing status

[Connected edge finishing](connected-edge-finishing.md) adds bounded local chamfer
networks with explicit junction/termination topology and edited bore rims across
matching quad bands. Source-edge ancestry controls seam descendants; local face
charts retain their documented affine/interpolated attributes. Generated patches
have explicit chart policies. Separate capability guards cover native content,
history and receipts. CPU planning, configured recipe execution and full validation
remain unchanged; optimization is paused.

## Shaped openings and panel-seat status

[Shaped opening and panel-seat tools](shaped-openings-panel-seats.md) extend
profile-derived modeling with concave/holed miter offsets, polygonal aperture rims,
and matching stepped seats, covers and gaskets. Offset topology is preserved or
rejected; exact rational interval bounds audit continuous boundary motion. Rim
corners are miters and the final represented mesh undergoes intersection checks.
Panel parts use explicit authoring separation and named outputs; assembly restores
support contact. This does not cut an existing housing or simulate gasket compression.

The edits and explicit append-profile constructor have separate native capability
guards and public schema contracts. Existing convex offsets and rectangular rims remain separate operations.
CPU planning, configured recipe execution and full validation remain unchanged;
optimization stays paused.

## Opening and fitted-panel status

[Opening and panel tools](openings-fitted-panels.md) add connected rectangular
aperture rims and projected closed panels. Panel creation audits sampled local
offsets against f32 precision, certifies a conservative minimum triangle separation
from the selected target, and rejects whole-document intersections. The read-only
inspector constructs and validates the same candidate before publication.

Attributed profile/prismatic bevels accept an explicit generated-chart policy;
retained faces keep their own channel interpolation, while new strips receive
separate UV1 charts and deterministic source colors. Optional-channel presence
and seam policies remain explicit. These operations use CPU planning and configured
GPU recipe materialization; optimization remains paused.

## Finished-asset editing status

[Finished-asset tools](finished-asset-editing.md) add bounded convex/concave
prismatic bevels on nonconvex bodies, explicitly shape-changing curved-quad cuts
and rail slides, and attributed rigid copies reprojected to selected triangles.
Read-only attachment diagnostics expose contacts, normal provenance and offset
anchors. [Shell finishing](shell-finishing.md) provides attributed thickness,
profiled sheet rims, hollow multi-span sweeps and sampled curve repetition.

These retain CPU topology/projection/attribute planning, configured GPU recipe
materialization and full output validation. They introduce no new residency,
allocation or dispatch optimization. Bevel geometry and mounting-footprint limits
are explicit contracts, and new operation families have native capability guards.

## Curved surface detailing status

The [surface detailing tools](curved-surface-detailing.md) add connected disk-region
inset/depth, explicit smooth/triangle conform normals with feature ambiguity reports,
projected polyline tracing and conforming convex-footprint cuts, and multi-span
arbitrary-profile sweeps. These retain bounded CPU geometry planning and configured
GPU recipe materialization. Attribute transfer and native/API discovery are part of
the operation contracts; this does not change the optimization pause.

## Articulated game asset status

[Articulated tools](articulated-game-assets.md) add attributed region extraction,
duplication and separation, conforming regional plane cuts, corner connections,
and multiple circular profile fillets on convex prisms. Seam-bounded harmonic disk
UVs handle connected curved charts; diagnostics expose overlap, stretch and density.
The supported bounds are explicit in the generated schemas and semantic contracts.

Portable rig manifests reference named assembly instances. Rigid parent hierarchies,
hinge/slider limits, sampled scalar clips and attached explicit collision are
read-only derived assets. GLB exports reusable meshes, hierarchy and pivot-correct
TRS animation. Rig/assembly manifests remain separate from native document history;
collision is returned through the pose API, not embedded as a glTF physics extension.
No skinning, dynamics, contact prevention or implicit collider fitting is provided.
Topology and UV solving remain CPU planning followed by configured recipe execution;
pose, diagnostics and export remain CPU utilities. Optimization is still paused.

## Modular game asset status

The [modular game asset tools](modular-game-assets.md) add segmented quad bridges,
rectangular Coons fills, sampled cubic elliptic cables, connected coplanar UV
charts, density controls, MikkTSpace/external texture export and explicit bounded
UV1/color transfer through extrusion, subdivision, bevel and Boolean descendants.
Separate assembly manifests resolve named document selections at the current
revision into reusable local-pivot parts, proper rigid sockets and ordered snapped
instances. Assembly resolution/export is read-only and is not document history.
Explicit convex collision compounds preserve user-authored apertures; automatic
fitting/decomposition and physics simulation are outside this milestone.

Topology, curve/frame sampling and attribute planning remain on the CPU; modeling
publication uses GPU recipes and full readback validation. Assembly, collision and
export remain CPU utilities. Curve checks certify the represented sampled mesh,
not unsampled curve behavior. Optimization remains paused. The
modular verification record (`artifacts/modular-game-assets/verification.md`, archived)
contains final execution evidence; no performance gate is claimed here.

## Target architecture

The following design is the intended destination. Proposed crate boundaries, APIs,
precision profiles, storage and validation tiers are not all implemented.

Build an owned, GPU-first Rust mesh kernel with explicit geometric contracts and reproducible editing history. GPU-resident topology mutation, bulk processing, and parallel evaluation of candidate edits are foundational workloads. The initial modeling target is hard-surface props and architectural components, including local edits to imported meshes. Success means completing a sequence of changes while preserving geometry outside the intended region and recovering predictably from invalid requests.

The CPU owns document intent and publication; the GPU owns evaluated mesh computation and storage during editing. A small, independent CPU implementation supplies correctness references and explicit numerical fallbacks. The first Rust prototype must establish GPU topology mutation before we commit to a production representation. GPU-first describes the execution architecture, not a claim that every operation benefits from parallelism.

The [research notes](research-notes.md) identify the paper evidence. The architecture below is our proposed synthesis. The [implementation plan](implementation-plan.md) defines experiments and release gates.

## Scope and ownership

We will implement topology storage, primitive tessellation, neighborhood queries, geometric predicates and constructions, spatial indexing, triangulation, modeling operations, validation, provenance, and history. Blender, OpenCascade, Manifold, and other geometry engines are not runtime dependencies.

General infrastructure libraries are compatible with that ownership boundary. Current dependencies include Serde for serialization and num-bigint/num-rational for exact arithmetic. A generated-test framework such as proptest remains optional future infrastructure. We own the geometry algorithms and their numerical policies. Third-party kernels may run as development comparison tools; their answers are evidence, not infallible oracles.

The first release supports oriented manifold polygon surfaces with boundaries, disconnected components, and corner attributes. It does not promise arbitrary non-manifold editing, general booleans, sculpting, automatic retopology, a constraint solver, or animation-ready output. Those are separate extensions with their own acceptance criteria.

AI remains outside the deterministic kernel. It proposes operations, interprets reports, and judges appearance from renders. The kernel executes explicit commands and reports measured facts. Natural-language intent is never silently interpreted inside a geometric primitive.

## System boundaries

```mermaid
flowchart TD
    A["AI client or human client"] --> B["Versioned command API"]
    B --> C["Document and program evaluator"]
    C --> D["Modeling operations"]
    D --> E["GPU execution planner and candidate transactions"]
    E --> F["GPU-resident topology, attributes, and derived views"]
    E --> G["GPU queries, mutation, and validation passes"]
    G --> H["Validation reports and unresolved cases"]
    F --> H
    H --> R["CPU exact fallback and reference checks"]
    R --> C
    H --> C
    C --> I["Preview snapshot and change report"]
    I --> A
    C --> J["Native document persistence"]
    I --> K["Viewport and mesh export"]
```

The graph expresses logical responsibilities. It does not require a crate for every box.

| Proposed crate | Responsibility | Dependency direction |
| --- | --- | --- |
| `mesh-core` | IDs, numeric profiles, topology contracts, command/result types, attributes, backend-neutral snapshots | No GPU API, document, transport, or renderer dependency |
| `mesh-gpu` | Device buffers, patch storage, allocation, scheduling, compute shaders, queries, validation, candidate lifetime | Uses core and GPU infrastructure |
| `mesh-reference` | Small independent CPU topology implementation, exact predicates, validation and explicit fallback routines | Uses core; no GPU dependency |
| `mesh-ops` | Primitive generation, local edits, profiles, later remeshing and booleans | Uses `mesh-core` |
| `mesh-document` | Parts, program nodes, parameters, provenance, replay, undo, persistence, execution coordination | Uses core, operations, GPU executor, explicit reference services |
| `mesh-protocol` | Command schemas, capabilities, request deduplication, revision guards, reports | Uses document |
| `mesh-cli` | JSON command runner, file import/export, later MCP adapter | Uses protocol and document |
| `mesh-viewer` | Optional inspection, fixed-view captures, highlighting and picking | Consumes immutable snapshots |

Operations produce typed execution plans consumed by the GPU executor; shaders and buffer layout live in `mesh-gpu`. CPU reference routines implement the same small supported operations independently. Avoid a general plugin framework until a second execution backend needs it.

### Rust and GPU backend

Start the native prototype with Rust host code and owned WGSL compute shaders through [wgpu](https://github.com/gfx-rs/wgpu). Its [backend documentation](https://wgpu.rs/doc/wgpu/enum.Backend.html) provides a route to Metal, Vulkan, and DX12. Pin and test the actual adapter, driver, library version, features, and limits in M0; do not assume equivalent capabilities or performance across those backends.

“In Rust” means Rust owns the kernel API, storage planning, orchestration, reference algorithms, and document stack. The initial device programs are WGSL, not Rust compiled directly to GPU code. An all-Rust shader toolchain is a separate experiment if needed; it must not block topology research.

Require compute/storage-buffer support and validate workgroup, buffer, and allocation limits at startup. Optional subgroup operations and shader double precision are not baseline requirements; [wgpu exposes optional features explicitly](https://docs.rs/wgpu/latest/wgpu/struct.Features.html). No CUDA dependency is required for the initial prototype. Failure to meet the prototype gate triggers a recorded backend/layout decision before modeling expansion, rather than a silent switch to CPU execution.

## Mesh representation

### Logical topology and experimental device storage

The logical model is an oriented polygon surface with explicit vertices, edges, faces, ordered corners, and boundary loops. Its API does not expose a half-edge memory layout. Persistent identity is separate from device addresses.

Prototype two device layouts: packed indexed half-edges in structure-of-arrays buffers, and patch-local face-to-edge/edge-to-vertex connectivity with oriented face loops and explicit ownership/halo maps. Cache incidence needed for local queries and include its maintenance cost. The second design is inspired by the GPU paper, not a promise that its triangular cavity guarantees extend to our polygon operations.

Use globally addressable `u32` slots initially, checked against device limits, with separate generation/liveness arrays and ID mappings. Do not adopt 16-bit patch indices until measured bounds justify them. Partitioning, halo exchange, relocation, and compaction are versioned internal changes; they cannot change external identities.

The M1 prototype begins with triangle edge split/flip and a bounded polygon face split. This tests both a parallel triangular workload and a route to polygon modeling. Choose the production layout from measured mutation, neighborhood, memory, attribute, and branching costs. A CPU half-edge reference is useful for independent checking but does not dictate the device representation.

Require consistent orientation, a single incident fan per vertex, simple face loops, and no wire edges or isolated vertices inside an editable surface. Boundary surfaces are valid; closed solids require additional checks. Import can retain arbitrary data in a separate `MeshSoup` until diagnostics and explicit conversions establish editable topology.

The implemented logical model supports planar polygons with named inner loops and explicit bounded nonplanar quads. Holed faces use deterministic hole-aware triangulation; nonplanar quads store their chosen diagonal. Other nonplanar polygons reject. The renderer must not choose an unspecified surface diagonal. See the profiles and quad feature guides for the exact numerical and boundary contracts.

Triangulation is a derived, versioned view with a triangle-to-face and triangle-corner-to-source-corner map. It is reused for rendering, picking, area calculations, and intersection queries. Moving vertices invalidates affected triangulations. A new triangulation that fails planarity or simplicity checks causes the enclosing edit to fail or requires an explicitly requested face-splitting operation.

The current triangulator handles simple planar boundaries and named holes with robust orientation tests, deterministic ear selection and boundary certification. A general arrangement triangulator remains a later algorithm. Never use a triangle fan for arbitrary concave polygons.

### Identity

Distinguish three kinds of references:

| Reference | Lifetime and meaning |
| --- | --- |
| Internal `VertexKey`, `EdgeKey`, `FaceKey` | Arena slot plus generation; efficient lookup; invalid after deletion |
| Persistent `EntityId` | Document identity for a specific element incarnation; survives save/load and storage compaction |
| `FeatureRef` | A program output such as `extrude_7.cap`; resolves to a set at an evaluation revision |

Every external component reference includes its mesh/document identity and revision. Typed Rust keys prevent mixing element kinds; runtime ownership checks prevent mixing keys from different mesh instances.

Generation counters prevent stale slots from aliasing new elements. They do not solve feature identity. A split retires the original face incarnation and records its descendants. Labels are editable metadata, not identity keys. A single-face request encountering multiple descendants returns an ambiguity error unless it explicitly requested the descendant set.

Internal keys are never serialized as portable identity. Reload reconstructs them from persistent IDs. Undo produces a new document revision; it never rewinds revision numbers or revalidates an old external request by accident.

Assign persistent IDs from recorded node/evaluation allocation namespaces and deterministic output ordering. Replay reuses the recorded allocation context. Regeneration creates a new evaluation namespace for replaced element incarnations; semantic output roles provide continuity across those evaluations.

### Attributes and coordinates

Attributes have explicit domains: vertex, edge, face, and corner. UV coordinates and discontinuous normals belong to corners. Material assignment belongs to faces; crease and seam flags belong to edges. Position is a required vertex attribute.

The implemented game-asset layer adds optional per-face corner arrays for UV1 and
linear RGBA (`PolyMesh::game_attributes`). Native persistence retains these arrays;
GPU results retain them as validated host metadata. GLB export emits split corner
attributes and an explicit Z-up to Y-up node rotation. Operations without a supported
transfer policy reject enriched meshes; see [game contracts](game-assets.md).

Each operation declares how it transfers attributes: copy, interpolate, recompute, assign, or reject. Unknown required attributes prevent an operation that cannot transfer them. Material IDs and categorical labels are not numerically averaged. Reusing a position does not imply merging UV seams.

Documents declare units and use a right-handed Z-up coordinate system. Meshes have local coordinates and parts have explicit transforms. Commands identify local or document space. The first release supports rigid part transforms and explicitly baked scale; general affine instances can follow once reflection, normal transformation, and tolerance behavior are tested. Export converts units and axes explicitly.

Precision is a versioned mesh policy, not an implicit backend choice. The initial portable GPU prototype uses bounded, mesh-local `f32` coordinates; CPU parameter calculations may use `f64`, with explicit checked conversion before evaluation. Preserve original import data separately. Reports include conversion error and supported scale limits; imports outside the requested tolerance are rejected, never silently rounded into compliance. CPU reference checks operate on the same represented inputs. A production `f64` or split-coordinate profile needs a separate capability and accuracy gate; the earlier CPU design's blanket `f64` guarantee no longer applies.

## Geometry and numerical behavior

Keep predicates separate from constructions:

- A predicate answers a discrete question, such as which side of a plane contains a point.
- A construction produces new coordinates, such as an intersection point.
- A tolerance expresses an application policy, such as when the user permits welding.

Implement filtered orientation predicates with exact fallback. GPU passes emit unresolved cases into a bounded queue; CPU exact arithmetic resolves those cases before dependent mutation/validation passes continue. Overflow fails the candidate or retries with explicitly budgeted capacity. Never interpret an unresolved sign as zero. Report fallback count, transferred bytes, and latency.

Before optimization, an exact arithmetic reference can represent finite binary floating-point inputs as dyadic rationals and evaluate determinant signs using big integers. Differential tests compare the fast path against that reference, including near-degenerate cases. Reject non-finite and unsupported-range inputs before calculation; do not treat a fixed epsilon as an exact sign test.

Pin floating-point compilation assumptions and any fused-operation behavior used by the error bounds. Certify filter bounds for the actual shader arithmetic, including contraction and subnormal behavior; until certified, send relevant predicates to the reference path and report its cost. Treat exactness as relative to the supplied binary coordinates; an exact predicate cannot recover precision lost before those coordinates entered the kernel.

Distances, angles, planarity checks, and welding use named tolerances with documented units and scale behavior. Numerical error bounds used by filtered predicates are separate from user modeling tolerances. Adaptive or exact orientation does not make all generated coordinates exact.

The first operations use floating-point constructions within declared numerical limits. If conditioning prevents a trustworthy result, return `NumericallyUnresolved` with the affected elements. No automatic random jitter or undocumented welding.

General booleans require a dedicated representation for exact or implicit intersection points and explicit output conversion. Rounding those points into the destination precision profile can change topology. The boolean milestone must define and test its conversion policy; an exact internal arrangement alone is insufficient. Broad-phase and regular cases may run on the GPU while difficult constructions use an explicitly reported CPU path.

## Editing and transactions

### Mutation vocabulary

Provide three internal change families:

1. `AttributeChange`: updates positions or other attributes without changing connectivity.
2. `RegionReplacement`: removes a supported connected region and constructs replacement topology attached to an explicit interface.
3. `MeshReplacement`: installs a validated new mesh for global operations or imports.

They share validation, provenance, and commit handling. Region replacement is an implementation experiment inspired by the cavity paper. It must not force bridges between separate boundaries or global boolean arrangements into a single-hole abstraction. Composite operations can stage several changes in one transaction.

Operation implementations see a read-only old mesh and a private candidate builder. They cannot mutate published topology directly. A transaction records topology and attribute changes, provenance, invalidated derived data, and named outputs.

For the first GPU correctness experiment, copy device buffers into a private candidate and publish a new snapshot handle only after completion and validation. This is a baseline, not the final branching strategy. During the same early milestone, compare it with immutable shared base patches plus private replacement patches. Count page-table lookup, halo, and allocation costs as well as copied bytes. An unmodified base must never be writable through a candidate.

Plan mutation as multiple dispatches: select/conflict analysis, output counts, bounded reservation/prefix sums, construction, adjacency repair, validation, and completion. Workgroup barriers are not cross-workgroup synchronization; use explicit dispatch boundaries and backend ordering guarantees. Allocation failure discards the candidate without exposing partially written topology.

### Transaction lifecycle

1. Check document revision, command version, request identity, and resource limits.
2. Resolve typed selections and their cardinality constraints against the specified state.
3. Check the operation's declared input domain.
4. Build a private candidate; collect changes, provenance, and outputs.
5. Run required validation against the candidate.
6. Return a preview, or commit the exact prepared candidate if the base revision still matches.
7. Publish the new snapshot, history record, and cache invalidations together.

`apply_batch` performs this sequence atomically for a list of commands. Commands may refer to earlier outputs in the same batch. Any failure discards the entire batch, including program edits and attributes. Failed requests do not consume persistent entity IDs or advance document revision.

`prepare` and `commit` support inspection and comparison of alternatives; they do not introduce mandatory human approval. A preview handle is bound to the base revision, operation versions, input hashes, and validation policy. Repeating a request ID with the same payload returns its recorded outcome; reusing it with a different payload is an error.

The intended Rust API boundary is illustrated below. These are proposed signatures, not compiled implementation:

```rust
pub struct ElementSet<K> {
    owner: MeshId,
    revision: MeshRevision,
    elements: Vec<K>,
}

pub struct PreparedEdit {
    // Private candidate state, base revision, changes, and validation report.
}

pub async fn prepare(
    executor: &GpuExecutor,
    document: &DocumentSnapshot,
    batch: &CommandBatch,
    limits: &ExecutionLimits,
) -> Result<PreparedEdit, KernelError>;

impl Document {
    pub async fn commit(
        &mut self,
        edit: PreparedEdit,
    ) -> Result<CommitReport, KernelError>;
}
```

Core keys and selection fields stay private. Constructors establish ownership and ordering invariants. Preparation returns only after its required GPU work and validation have completed. `PreparedEdit` owns device allocations or shared immutable patch references, not necessarily CPU mesh arrays. Commit publishes one completed snapshot under a document revision guard. The persistence host wraps this logical commit in its durability protocol.

Cancellation prevents publication even if submitted GPU work must finish before buffers can be reclaimed. Keep allocations alive until their completion fence. Treat device loss as failure of all uncommitted candidates; recover acknowledged state from durable checkpoints and logs. Prototype full readback validation is allowed but must be measured and identified; production validation should keep routine work resident and transfer compact reports or unresolved cases.

### Validation reports

Never compress validity into a single unexplained boolean.

| Check group | Examples |
| --- | --- |
| Structural | Live references, reciprocal twins, closed face cycles, complete attribute domains |
| Surface topology | Edge incidence, connected vertex fans, boundary cycles, orientation |
| Local geometry | Finite coordinates, nondegenerate faces, planarity, simple polygon boundaries |
| Global embedding | Self-intersections, overlaps, duplicate sheets, changed region against untouched mesh |
| Solid interpretation | Closed boundary, shell containment, material/void orientation, valid volume interpretation |
| Operation postconditions | Expected dimensions, correspondence, seam preservation, unchanged region |

Each check reports `passed`, `failed`, `not_run`, or `unsupported`, together with revision, policy, scope, and tolerances. Structural and declared operation checks are mandatory. A request for a solid result cannot pass if its solid checks are unavailable. Surface-editing mode may accept a result with global checks explicitly not run.

Incremental geometric validation tests changed triangles against both other changed triangles and the untouched mesh through the spatial index. Topological adjacency is not a reason to ignore arbitrary triangle overlap: legal shared edges and vertices must be distinguished from foldovers. Signed volume or Euler characteristic alone does not certify a solid.

### Parallelism

Permit one publisher per document; readers hold immutable snapshots. GPU parallelism exists within preparation and across candidate snapshots from the first prototype. Candidates share an immutable base where safe, have independent allocation/output namespaces, and cannot overwrite each other. Publishing one branch makes the others stale under the normal revision guard.

For concurrent local edits, conflict footprints include all data read and written: connectivity, ownership/halos, incidence caches, attributes, and derived-index maintenance. Disjoint removed faces are not sufficient. Geometric conflicts can also arise between topologically unrelated regions. Validate the combined candidate or reserve spatial influence regions before commit.

Conflict resolution uses stable operation priorities and deterministic reservations, not whichever atomic writer wins first. Deferred operations run in bounded rounds or fail explicitly; never drop them silently. Revalidate their selections, read sets, and preconditions against the updated candidate before a later round. Patch overlap and geometric validation remain separate concerns.

For AI search, evaluate 1, 8, and 32 branches from the same revision, measure compact metrics, and render selected candidates without full host readback. Candidate count is bounded by explicit device-memory and execution budgets, with chunked scheduling when needed. Geometric metrics do not replace visual or task-level judgment.

The current bounded experiment supports up to 128 candidates of four sequential edge splits. It scores the latest appended vertex against a finite target and selects the minimum finite squared distance on-device; exact ties use the original branch index. Operation failures and empty programs are ineligible. Selection transfers 16 bytes, followed by one selected geometry buffer and one full CPU validation. A selected invalid mesh is rejected without trying a runner-up; no winner means no geometry transfer or full validation. This separates provisional ranking from publication validity. The matched CPU baseline uses cached incidence and small overlays, materializing and validating only its winner. This local score is a scheduling experiment, not a general shape-quality objective or a certified cross-device floating-point ranking.

Candidate edge lookup now uses an immutable resident sorted edge-to-face table plus a private changed-face list. Setup builds the base index once on the CPU and uploads it; candidate topology changes, lookup, and scoring stay on the GPU. Each lookup binary-searches the base edge, then deduplicates and checks at most two original incident faces, eight changed base faces, and eight appended faces against current candidate topology. Filtering suppresses retired incidences and finds new edges without a whole-mesh search. The bounds follow from the four-operation experiment and must be redesigned before extending it to arbitrary edit histories. The explicit face-scan control remains available through `BranchLookup::FaceScan`; indexed incidence is the default. Index storage is included in memory budgets and setup costs. See the [incidence experiment](incidence-benchmark.md).

Winner publication now separates assembly submission, optional diagnostic completion wait, geometry readback, host decoding, and validation. Ordinary execution adds no diagnostic fence; its readback timer can include pending assembly. Full validation has two CPU implementations with the same coverage: the retained BigInt/tree-based reference and an optimized implementation using a certified scalar orientation filter with exact fallback, sorted incidence records, and per-corner connectivity. Both CPU and GPU winner paths use the selected validator, with optimized full validation as the default. See the [stage and validation comparison](validation-benchmark.md).

An opt-in [changed-region validator](changed-region-benchmark.md) owns an independently validated immutable base and cached incidence. It discovers actual output changes by comparing all original positions, faces and UVs, then verifies changed faces, affected edges and complete affected vertex fans. Unsupported edits fall back to optimized full validation. This still scans the mesh and downloads the complete GPU winner; it is a host-side validation experiment, not a device publication validator. Both backends use the same context API, output contract and fallback policy. Cached base preparation and host memory are reported separately from repeated execution and GPU buffer storage.

An additional opt-in [whole-surface scoring experiment](surface-scoring-benchmark.md) evaluates a radial brush field centered at each candidate's latest appended vertex against a target field at every current triangle centroid. Its candidate-dependent field changes contributions across the entire surface. CPU and GPU cache immutable centroids and prepare target weights once per batch. GPU face-tile reductions and per-branch sums stay resident until compact winner selection. The reference comparison includes serial and parallel CPU overlays, with the same floating expression/reduction policy, selected-mesh validation and full winner output. The benchmark uses nonzero offset targets to avoid a trivial exact-match shortcut. This is a brush-placement scoring prototype, not a general shape-quality objective or a brush deformation operator.

The [reusable execution experiment](reuse-profiling-benchmark.md) adds an engine-bound workspace retaining candidate, scoring, winner and staging buffers plus bind groups. Exclusive synchronous borrowing prevents overlapping reuse; every call rewrites inputs and resets mutable state. Runtime errors poison the workspace, while completed no-winner or rejected-winner outcomes permit reuse. An explicit active-step schedule removes unused mutation rounds without changing shader arithmetic or validation. Command encoders are still recorded each call. Optional pass timestamps retain raw ticks and reject missing, backward or stale samples; partial diagnostics do not stand in for end-to-end latency. These remain experimental execution options: repeated same-policy measurements have not established a reliable GPU advantage over the parallel CPU.

The CPU reference is not a duplicate production modeling engine. Expand it only for independently checking supported mutation primitives, validation, and declared fallback operations. No-GPU environments can inspect persisted documents and run reference tests; full editing support is not initially promised.

## AI operations and queries

### Operation contracts

Each operation definition contains:

- Versioned name, typed parameters, units, defaults, and supported topology.
- Required selection kind, cardinality, and ordering.
- Named output sets and their semantic meaning.
- Attribute transfer, validation, numerical, and failure policies.
- Determinism class, resource limits, and executable examples.

Generate capability listings and transport schemas from this registry. Advertise only implemented variants. For example, `inset.convex_face.v1` must not imply general region inset support.

| Family | Implemented bounded contract | Further work |
| --- | --- | --- |
| Primitives | Plane, box, cylinder, sphere, cone, frustum, torus, capsule; explicit sampling | Broader constructor vocabulary |
| Local topology | Polygon split, conforming triangle/quad face grids, boundary edge subdivision, bounded surface-space knife paths, shape/field-preserving dissolve, flip/collapse/delete and loop cut/slide | General remeshing and arbitrary mixed-topology edits |
| Extrude | Connected regions, segmented boundary and scale/twist extrusion, individual planar-face normal extrusion with centroid scaling, holed profiles and bounded curved-region edits | Broader topology and collision resolution |
| Inset | Individual simple planar faces and connected coplanar concave/holed regions, miter offsets below collapse | Topology-changing offsets |
| Bridge | Two simple ordered boundary loops, equal counts, explicit pairing | Explicit resampling and broader correspondence |
| Bevel | Orthogonal bevels, oblique connected chamfers; isolated circular profiles; complete orthogonal rounded networks | Partial/nonorthogonal rounded junctions, variable radii |
| Profiles | Rounded/slot/polygon profiles, holes, convex offsets, hollow extrusion, revolve, open/closed sweep, loft | Topology-changing offsets, automatic correspondence |
| Deformation | Sampled complete-component bend/taper/twist around local Z | Automatic resampling and broader local deformations |
| Repetition | Complete-component mirror and linear/radial arrays | Explicit seam joining and broader assembly semantics |
| Surface processing | One-pass Catmull–Clark, boundary and binary crease masks | Limit surfaces, semi-sharp creases, remeshing |
| Booleans | Exact rational clipping; repeated edits with concave sources and concave/convex named operands; checked f32 conversion | Broader exact output representations and higher-budget compositions |

Current names and exact variants are defined by the code and feature guides; future variants require their own experiments. “Supported” always means supported by a stated contract, not whatever happened to work on a demo.

### Selection language

Start with a typed JSON expression tree and a Rust builder API. A textual DSL can later compile to the same tree if it materially improves agent performance.

Queries include operation outputs, labels, incidence, connected components, boundary loops, normal/position predicates, and set union/intersection/difference. Ordered loops are a distinct type from unordered sets. There is no implicit conversion from a face set to its vertices or to “the first face.”

A query returns a revision-scoped selection handle, count, bounds, and optional highlighted preview. Clients fetch detailed elements only when needed. A semantic query can be reevaluated on a later revision explicitly; a frozen selection fails when stale. Cardinality constraints such as `exactly_one`, `nonempty`, and `two_loops` turn accidental matches into actionable errors.

Explicit imported geometry is addressable through geometry and topology queries even when it lacks semantic labels. Naming a region creates metadata; it does not retroactively establish a parametric history.

### Minimal command surface

| Command | Purpose |
| --- | --- |
| `capabilities` | Supported operations, variants, limits, and schemas |
| `inspect` | Part tree, dimensions, topology counts, validation coverage |
| `query` | Resolve selections and ordered boundaries |
| `measure` | Distances, angles, area, bounds, and eligible solid measurements |
| `apply_batch` | Execute a reproducible atomic edit |
| `prepare` / `commit` | Evaluate and install a candidate |
| `history` / `undo` / `redo` | Inspect changes and restore prior document content |
| `render` / `export` | Obtain visual evidence or interoperable mesh output |

These are conceptual commands, not a committed MCP schema. CLI, Rust consumers, and MCP share the same dispatch contracts.

An illustrative batch:

```json
{
  "schema_version": 1,
  "request_id": "example-create-recess",
  "base_revision": 0,
  "commands": [
    {
      "id": "body",
      "op": "primitive.box.v1",
      "args": {"size": [2.0, 1.0, 3.0], "unit": "m"}
    },
    {
      "id": "rim",
      "op": "inset.convex_face.v1",
      "input": {"output": "body.faces.positive_z"},
      "args": {"distance": 0.1, "unit": "m"}
    },
    {
      "id": "recess",
      "op": "extrude.region.v1",
      "input": {"output": "rim.inner_faces"},
      "args": {"vector": [0.0, 0.0, -0.2], "space": "mesh_local", "unit": "m"}
    }
  ]
}
```

The box operation defines axis-specific face outputs. They are producer-owned output roles, not names guessed from post-edit geometry.

An unsuccessful operation returns a stable error code, offending references, failed preconditions, measurements, and suggested supported actions. Suggestions must distinguish a verified alternative from a heuristic. For example, a bevel error can report an observed collision; it must not invent a mathematically maximal safe width.

## Document model and replay

The native document contains immutable imported assets, a typed operation graph, named parameters, parts and labels, operation versions, and revision history. Evaluated mesh snapshots are materialized results with hashes; the program plus source assets defines their meaning.

Both procedural construction and direct editing use graph nodes. An imported mesh is a source node. A direct edit is a node whose selection references a particular source or producer output. Editing an upstream parameter invalidates downstream results and triggers reevaluation.

A downstream local edit can fail to rebind after regeneration. Resolve producer output roles first, then apply explicitly requested provenance rules. If the target disappears or becomes ambiguous, stop that candidate evaluation with a conflict report. Keep the previously committed document usable. Do not silently retarget by nearest position.

Provenance is a many-to-many relation with kinds such as preserved, split, merged, copied, and generated. It also records the operation and output role. It describes lineage, not guaranteed semantic equivalence.

History has two forms: versioned commands for replay and stored deltas/checkpoints for undo and fast reopening. Restoring a checkpoint must reproduce positions, attributes, IDs, and program content; bookkeeping revision advances separately. Unknown operation versions fail explicitly or use a deliberate migration. A serialized snapshot can still be inspected when reevaluation is unavailable.

For the first persisted format, use one versioned JSON document containing the manifest, source arrays, checkpoints, and request outcomes. Write a temporary file, flush it, and atomically install it; verify the required directory-flush behavior on supported platforms. A later format can externalize immutable content-addressed blobs, making them durable before installing a manifest that refers to them. Persistent service mode makes state durable before publishing success. Request outcomes must survive restart for deduplication. Keep external OBJ/GLB export separate from native documents: those exports do not retain our full editing semantics.

Deterministic replay targets identical canonical mesh/program results on the pinned build, adapter, driver, and precision profile. Stable conflict ordering, allocation order, reductions, seeds, and operation versions are part of that contract. Physical buffer order is not identity or canonical ordering. The prototype must verify repeated replay under varied dispatch partitioning; until verified, mark an operation's determinism level explicitly. Cross-platform behavior receives semantic and tolerance-based checks; promise bitwise equality only where demonstrated.

Device buffers are execution state, not the native file format. Export versioned logical topology, attributes, and IDs into checkpoints at explicit persistence boundaries. Include readback and durable-write costs in service measurements. Device loss must never erase an acknowledged durable revision; residency alone is not persistence.

## Visual inspection and evaluation

The viewer renders immutable snapshots with fixed orthographic and perspective cameras, shaded and wireframe modes, selection overlays, and before/after comparison. Picking maps triangles back to canonical entities. Keep material and rendering work out of the mesh core. Reuse the compute device and derived mesh buffers through explicit read-only views and submission ordering; avoid downloading geometry just to upload it to the viewer.

Reports combine numeric facts and visual evidence. An agent should normally receive dimensions, selected region size, output roles, validation coverage, and a small number of views. Full mesh arrays are available by explicit request, not repeated in ordinary tool results.

The central product hypothesis is that these interfaces reduce failed and unintended edits. Measure that against controlled Blender workflows. A cleaner architecture alone does not establish that the AI will model better.

## Mechanical modeling API slice

[Mechanical features and region edits](mechanical-modeling.md) extend the existing
logical planner and configured executor. Axial features compose private exact Boolean
stages on CPU, then publish one validated GPU construction. Connected orthogonal
fillets share edge/corner samples. Rust-derived input schemas and a checked semantic
catalogue are available over JSONL; no new transport or optimization is introduced.
