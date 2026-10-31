# Current modeling status

Core modeling is the current focus; optimization is paused. This guide summarizes
acceptance boundaries, with links to the retained reports that establish them.
Use the [feature index](README.md) for contracts, runtime `describe_operation`,
`describe_command` and `schema` for request shapes, and
[verification history](verification-history.md) for recorded
checks. Historical results apply to their recorded source, binary and fixture scope.

## Modeling and precision paths

Ordinary modeling uses represented f32 positions, bounded operations and editable
Scalar programs. Construction, topology editing, mechanical features, characters,
environment tools and export have individual contracts in the [feature index](README.md).
No single workflow establishes arbitrary topology support or general modeling parity.

The separate [precise document](precise-modeling.md) uses f64 logical positions and
anchored recipes, with a deliberately narrower operation set and separate recovery
commands. Entry widens the stored ordinary f32 source exactly; it cannot recover
precision already lost. Preserve authored f64 arithmetic and source coordinates.

| Workflow | Accepted scope and remaining boundary | Retained evidence |
| --- | --- | --- |
| Original dimensional panel construction | The unchanged original constructs on CPU reference and Metal with exact mesh agreement in the opt-in precise path. Ordinary world-f32 construction still rejects; construction does not pass the surface-fidelity gate. | [Precise boundary](../artifacts/precise-modeling-boundary/README.md) |
| Explicit precise canopy solid | Both original parameter sets pass shelling, rigid placement, recovery and independent geometry/export checks on CPU reference and Metal. Ordinary-f32 shelling still rejects under its original precision bounds. Each parameter set is rebuilt across an explicit bake/precise boundary. | [Canopy report](../artifacts/precise-surface-solids/README.md), [exact summary](../artifacts/precise-surface-solids/canopy/summary.json) |
| Editable precise canopy stack | A single precise document passes **thickness-only 0.1 → 0.12 → 0.1** on the original baseline, including preview, native reopening and history. The immutable source and unrelated parts remain fixed. This is not the older multi-control canopy edit or a live precise Scalar program. | [Feature-stack report](../artifacts/precise-feature-stack/README.md), [exact summary](../artifacts/precise-feature-stack/canopy/summary.json) |
| Precise original enclosure | Authored f64 profile construction and a persistent combined wall/height/draft cycle pass CPU reference and Metal, including recovery and exact baseline restoration. The changed volume error is 5.684341886080802e-14 under the unchanged 2e-6 gate. Ordinary f32 construction retains its prior limitation. | [Precise profile-solid report](../artifacts/precise-profile-solids/README.md), [paired original cycle](../artifacts/precise-profile-solids/workflow/combined-controls-paired-equality.json) |
| Editable precise solid details | The original enclosure passes its combined wall/height/draft cycle with a connector opening, recessed panel, two integrated pads and outer rim chamfer on CPU reference and Apple M5 Pro / Metal. Batched controls preserve the original source and fixed triangle domains; returned native files reopen byte-exactly within the unchanged 64 MiB limit. Support remains bounded to planar disks, parallel through exits and supported straight rim walls. | [Detailing report](../artifacts/precise-solid-detailing/README.md), [exact paired summary](../artifacts/precise-solid-detailing/summary.json) |
| Editable precise rounded details | That same source/control cycle passes with a capsule connector, rounded recess, blended boss tops/bases and segmented outer lip on CPU reference and Apple M5 Pro / Metal. Radius and sample-count edits restore exact baseline geometry/fields/roles; all checkpoints stay within 64 MiB. Rounded detail patches are bounded concentric samples; sharp rim corners use miter joins, without spherical or general rolling-ball support. | [Rounded report](../artifacts/precise-rounded-detailing/README.md), [exact paired summary](../artifacts/precise-rounded-detailing/summary.json) |
| Precise revolutions, sweeps and matched lofts | Bounded authored f64 revolution, hollow profile sweep, matched multi-section loft and open-section sweep pass a persistent bent-intake edit cycle on CPU reference and Apple M5 Pro / Metal, including recovery and exact canonical baseline restoration. The five components include a shelled rail and mounting plate; fixed 0.125 interface gaps remain. Authored section clearances bound compensated precision, including uncapped loops and open hairpins. Its separated-assembly scope is historical; the connection milestone below establishes the joined duct. Analytic smooth-surface and performance acceptance remain unclaimed. | [Constructor report](../artifacts/precise-constructors/README.md), [exact paired summary](../artifacts/precise-constructors/summary.json) |
| Precise boundary connections | All four frozen connection cases pass 24 edit/recovery stages on CPU reference and Apple M5 Pro / Metal. The original constructor intake retains its exact 16→24→16 collar cycle, eight-corner elbow, original dimensions/source surfaces and declared gap endpoints; added outer/inner strips join collar, elbow and transition into one closed hollow duct. Rail and mounting plate stay separate: three components total. Source corners/fields and physical diagonals are preserved; midpoint-stitch controls verify explicit bounded movement separately. The largest actual native state is 50,609,618 bytes; complete returned state uses compact JSON without pruning history or raising the 64 MiB limit. | [Connection report](../artifacts/precise-connections/README.md), [exact paired summary](../artifacts/precise-connections/summary.json) |
| Precise convex solid union | Two convex solids fuse with private editable tool placement. A two-state angled bracket passes independent geometry/field checks with exact CPU/Metal meshes and exports; six focused tests cover geometry, API and one native roundtrip. Coplanar/contact-only/containment and concave operands remain unsupported. | [Union report](../artifacts/precise-solid-union/README.md), [exact summary](../artifacts/precise-solid-union/summary.json) |
| Precise plane and convex profile cuts | Three small fixtures pass full CPU/Metal recovery. The original intake baseline passes recovery; changed geometry, fields, export, initial checkpoints and eight invalid-command published-state checks pass. Changed full-native recovery, undo/redo and returned-intake continuation remain incomplete. | [Cutting report](../artifacts/precise-cutting/README.md), [exact summary](../artifacts/precise-cutting/summary.json) |
| Drafted, stepped and hollow profile solids | Original enclosure cases and the wall edit pass CPU/Metal geometry and recovery checks. Overall acceptance remains partial: the combined wall/height/draft edit misses its frozen volume gate because of represented f32 error. | [Profile-solid verification](../artifacts/profile-solid-construction/verification.md), [precision diagnostic](../artifacts/profile-solid-construction/precision-diagnostic.json) |

Precise feature stacks retain authored profile-solid, revolution, sweep and loft parameters,
planar/rounded detail and rim controls, cutting parameters, shell thickness/weights and proper rigid placement,
regenerating the complete sequence
atomically from immutable sources. [Profile constructors](precise-profile-solids.md)
retain authored f64 boundaries without passing through ordinary f32 geometry;
same-kind edits replace height/draft or complete stations/wall/floor parameters.
Detail footprints can change with fixed corner counts and targets; coupled updates
use bounded `edit_batch`. Changing an upstream constructor profile or captured mesh source, inserting/removing features,
general expression parameters
and conversion to ordinary programs remain outside the [stack contract](precise-feature-stack.md).
The earlier sharp-detail milestone passes 56 focused Rust tests, 363 Python tests, strict
workspace Clippy and reference/Metal smoke. The full workspace runtime suite was
not rerun. A static decoded-export preview was reviewed separately; browser visual
acceptance is unexecuted. See the retained report for failed attempts and exact scope.
The rounded milestone passes 16 focused Rust tests, 374 Python tests, strict
release workspace/all-target Clippy and ten byte-exact old checkpoint reopenings.
Its complete workspace regression passes 2,344 tests across 452 groups, with six
existing manual diagnostics ignored and successful doc-test groups for six crates.
Static decoded-export views and fixed-scale
detail closeups were reviewed separately; browser and material/UV appearance
acceptance remain unexecuted. Exported f32 volume remains a separate diagnostic.

The connection milestone passes the complete frozen-source workspace run: 2,386
tests across 454 groups, with six existing manual diagnostics ignored and
successful doc-test groups for six crates. Its four paired CPU/Metal workflows
pass all 24 stages, and 395 Python tests, strict Clippy and formatting pass.
See the [connection report](../artifacts/precise-connections/README.md) for exact
source, executor, review and recovery scope.

The cutting workspace remainder passes 2,408 tests, with six ignored diagnostics
and one stale capability assertion excluded. Its exact test-only correction and
targeted rerun passed and are recorded separately; overlapping checks are not added into a
unique-test total. Full original-intake recovery acceptance remains incomplete.

Precise GLB export checks local f32 positions plus serialized placement transforms
under mathematical f64 node evaluation. Its separate f32-consumer diagnostic does
not certify arbitrary game-engine world arithmetic. See the [export contract](precise-surface-solids.md#explicit-game-export)
and the retained canopy report for exact errors and tolerances.

## Panel and Y surface fidelity remains open

Bounded finishing and fitting operations are implemented and separately tested.
Their operation/recovery checks do not establish acceptance of the original panel
or independent Y surface. The unchanged one-pass subdivision quality gates remain
separate from CPU/Metal mesh agreement.

| Attempt | Recorded outcome | Retained evidence |
| --- | --- | --- |
| Local precise finishing | Original composed panel rejects at the strict fold guard; smaller-motion private candidates still fail quality. Y operation/recovery checks pass, but all 16 frozen fidelity metrics fail, including samples supported entirely by fixed controls outside the local domain. | [Finishing outcomes and exact diagnostic links](../artifacts/precise-junction-finishing/README.md) |
| Broader reference-guided reconstruction | Original panel rejects conflicting shared-corner frame targets. Expanded Y fitting times out during CPU inspection on both configured executors; prepare and candidate quality checks are unexecuted. | [Reconstruction outcomes](../artifacts/reference-guided-reconstruction/README.md), [Y terminal summary](../artifacts/reference-guided-reconstruction/y/final-summary.json) |
| Independent orientation fitting | All four CPU/Metal-configured jobs exhaust their 600-second fitting window and cancel with exact source meshes/revisions unchanged. No candidate is published; new-candidate recovery and frozen quality gates are unexecuted. | [Orientation report](../artifacts/orientation-surface-fitting/README.md), [exact summary](../artifacts/orientation-surface-fitting/summary.json) |

Cancelled or timed-out fits do not prove geometric infeasibility. These diagnostic
jobs perform CPU planning, including Metal-configured sessions; they provide no
candidate GPU construction evidence. Continuous surface fidelity, analytic tangent
continuity and the production closed-solid workflow for these fixtures remain
unfinished. The [implementation plan](implementation-plan.md) tracks further work.

## Execution and evidence limits

Topology planning and publication validation run on the CPU; configured GPU recipes
construct geometry before readback. Fitting, assembly clearance and other diagnostics
have explicit CPU boundaries. There is no silent CPU executor fallback. Retained
GPU validation uses Apple M5 Pro / Metal; general cross-backend portability and a
polygon-modeling GPU scaling advantage are unestablished. The separate
[triangle prototype reports](prototype-usage.md) cannot establish either claim.

The [Blender comparison](blender-comparison.md) covers bounded operators and policy
differences. It does not establish Blender parity. Use [CONTRIBUTING.md](../CONTRIBUTING.md)
for current checks; preserve all retained evidence and use fresh ignored
`artifacts/local/` paths for new outputs.
