# mesh-document

A headless polygon document with typed commands, semantic selections and bounded
parameterized programs. The caller supplies an `Executor`; the crate contains no
production CPU fallback. Runtime optimization is paused.

## Transactions and identity

`prepare`/`prepare_commands` execute and validate a private preview. `commit`
checks live document ownership and revision before publication; `apply` wraps
both. A composite failure publishes none of its intermediate geometry, selections,
outputs, history or request record.

IDs reserved by a successfully planned operation remain consumed if execution,
later composite work or publication fails. The allocator high-water mark is
separate from content/history and never rewinds. Abandoning a preview cannot cause
its IDs to be reused. Undo/redo restore content while increasing document revision.
Request IDs are idempotent for exactly matching commands and conflict for different
commands. Replay returns the original receipt without executing or republishing,
including after undo.

New document identities use 128 bits of OS entropy; creation fails if entropy is
unavailable. Identity persists across reopening. Entity references carry persisted
document identity and exact revision; stale, foreign or wrong-kind references fail.
Clients must preserve u64 entity IDs losslessly.

## Selections, outputs and editable programs

Face output roles are unqualified (`cap`, `top`, `inset`, `rim`); vertex and edge
roles are namespaced (`vertices.cap`, `edges.boundary`). An optional operation
prefix yields names such as `extrusion.cap`. `ApplyToSelection` resolves against
the staged output of preceding commands, so a composite can extrude then inset
`$extrusion.cap` without predicting IDs.

Named selections are explicit typed entities. Removed entities are pruned from
current selections/outputs; resolving an empty selection reports an error. A name
shared by unequal selection and output sets is ambiguous and rejected. Static
outputs do not automatically expand to include new geometry. Use a count-checked
[live component selection](../../docs/live-component-selections.md) when later
edits should include an evolving connected body.

Construction programs regenerate from an immutable base. Output/query names and
count-checked targets express intent while generated IDs change. Primary and
secondary targets resolve again during regeneration. Named `body` steps evaluate
isolated edited operands through the configured executor; `boolean_body` consumes
an earlier body and transfers its named face groups. Repeated `BooleanSolid`
operations retain source face and exact edge-descendant names. See
[program contracts](../../docs/parameterized-modeling.md) and
[composable solids](../../docs/composable-solids.md).

The no-fallback contract concerns the selected executor. CPU planning/preflight is
intentional. Primitive Boolean operands also use a private reference-evaluated
scratch mesh; the configured executor constructs the published result. Derived
assembly, rig and character data have separate explicit contracts in the
[feature guides](../../docs/README.md).

## Native checkpoints and capabilities

Checkpoints contain schema/capability versions, logical mesh, named selections and
outputs, operation commands, backend identity, provenance, history cursor, request
ledger and allocator high-water mark. Load validates all history snapshots, chain
consistency, receipt linkage and ID bounds. A canonical FNV checksum detects
accidental corruption; it is not cryptographic authentication. The file bound is
64 MiB. Snapshot history is bounded by that size, rather than compacted.

Saving writes a unique file beside the destination, flushes/syncs it, renames it
atomically and syncs the directory. Save/load never invokes a geometry executor.
Loading assigns a new private preparation identity, invalidating previews prepared
against another live object while retaining persisted revision references to the
same saved document.

Ordinary native capabilities are an ordered, append-only list in
[`CAPABILITY_UPGRADES`](src/native.rs). Each new capability needs a complete usage
guard across current content, nested programs, history and retained requests,
including abandoned branches. Older checkpoints upgrade only when those ledgers do
not contain unmarked newer features. Keep wire names and their historical order;
use `capabilities_before` in native tests when constructing a valid old prefix.
Feature guides describe each operation's required capability. See the
[extension checklist](../../docs/agent-guide.md#extend-an-operation-across-layers).

The opt-in [precise document](../../docs/precise-modeling.md) uses a separate
checkpoint format and recovery path in [`precise.rs`](src/precise.rs). Its
`required_capabilities` are derived from initial/current content, feature definitions
and retained history/request branches; they are not the ordinary ordered prefix.
Recovery validates those requirements and replays retained commands and recipes.
A [precise feature stack](../../docs/precise-feature-stack.md) includes its immutable
source, bounded feature definitions and frozen weight domains in this contract.
An edit regenerates the whole stack through the configured executor and publishes
atomically. A live stack rejects direct modeling and selection commands; its precise
history/recovery remain available. Ordinary Scalar programs do not run in precise
documents. For imported mesh sources, bake ordinary programs and prepare names before entry.
[Precise profile-solid constructors](../../docs/precise-profile-solids.md) instead
start from authored f64 boundaries with no mesh target and may use an empty
precise document. Both paths use the explicit precise transaction/recovery API.

## Find the implementation

| Responsibility | Entry points |
| --- | --- |
| Document state, commands, selections, preview/commit and replay | [`src/lib.rs`](src/lib.rs) |
| Program definitions, dependency validation and execution | [`src/program.rs`](src/program.rs) |
| Feature-specific Scalar compilation and secondary target binding | `src/program_*.rs`; e.g. [`program_quad_bevel_route.rs`](src/program_quad_bevel_route.rs) |
| Dimensional junction Scalar compilation and immutable background settings | [`program_dimensional_junction.rs`](src/program_dimensional_junction.rs), [`tests`](src/program_dimensional_junction/tests.rs) |
| Live connected-component resolution | [`src/components.rs`](src/components.rs) |
| Ordinary checkpoint validation and capability migrations | [`src/native.rs`](src/native.rs), [`native/tests.rs`](src/native/tests.rs) |
| Precise transactions, history, required capabilities and native replay | [`src/precise.rs`](src/precise.rs) |
| Precise immutable-source feature definitions and regeneration | [`src/precise_features.rs`](src/precise_features.rs), [`tests`](src/precise_features_tests.rs) |
| Precise JSONL routing and read-only feature inspection | Separate [`mesh-cli/src/precise_session.rs`](../mesh-cli/src/precise_session.rs) |
| Schema discovery and semantic contracts | [`src/schema.rs`](src/schema.rs), [`operation-contracts.json`](src/operation-contracts.json), [`game-contracts.json`](src/game-contracts.json) |
| Geometry and recipe plans | Separate [`mesh-model`](../mesh-model/README.md) crate |
| JSONL transport | Separate [`mesh-cli/src/protocol.rs`](../mesh-cli/src/protocol.rs) |

Keep feature-specific adapters beside their operation families. A direct model
operation, named-selection operation and program edit are different input types;
query discovery instead of assuming they share an envelope. Preserve authored f64
controls through compilation and native roundtrips. See the
[agent guide](../../docs/agent-guide.md) for discovery, semantic targeting and recovery.

## Verify changes

Tests use an explicitly named reference executor for preview/commit, composite
chaining, rejection, stale/foreign plans, replay, undo/redo, allocator behavior,
save/reopen and malformed checkpoint coverage. Relevant GPU tests separately check
configured execution. Use the smallest checks covering the changed paths, and the
workspace suite for integration changes across layers; see
[contributing](../../CONTRIBUTING.md). Store disposable results in a fresh directory
under ignored `artifacts/local/`; preserve retained evidence.
