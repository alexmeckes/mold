# Shared asset parameters and change previews

An ordinary [local-part asset](local-parts.md) can retain shared numeric controls,
derived expressions and explicit bindings. A single parameter edit updates the
part dimensions and attachment positions that depend on it. All candidate geometry
and placements must validate before any state is published. Optimization is paused.

## Definitions and bindings

Inside `asset_apply.commands`, `set_parametric` installs a complete `definition`:

- `parameters`: named controls with authored f64 `value`, `min` and `max`.
- `derived`: named expression trees evaluated from those controls or other derived
  values. Unknown references and cycles reject.
- `bindings`: explicit destinations for evaluated expressions.

Expressions are typed JSON objects tagged by `kind`: `literal` has `value`,
`reference` has `name`, `add`, `subtract`, `multiply` and `divide` have `left` and
`right`, and `negate` has `value`. This is bounded arithmetic, not a scripting
language or general constraint solver. Derived values retain authored f64 arithmetic;
nonfinite results and division by zero reject.

Binding kinds are:

| Kind | Destination |
| --- | --- |
| `part_parameter` | Existing `parameter` in a named `part` program; `value` is one expression. |
| `instance_translation` | A named frame-placed `instance`; `value` is three expressions. |
| `socket_translation` | A named local `socket` in a `part`; `value` is three expressions. |
| `instance_rotation` | A complete authored instance frame rotated from an immutable base about a pivot; see [patterns and rotations](asset-patterns.md). |

Translation bindings require an explicit finite nonnegative `tolerance`: the
absolute per-component error allowed when converting evaluated f64 coordinates
to ordinary f32 frame translations. Overflow and nonzero values that underflow
to zero reject. The tolerance covers this conversion, not subsequent composed
world-space transforms or mesh surface error. Translation-only bindings preserve
proper rotations; explicit rotation bindings evaluate from immutable base frames.
Snap placements continue to follow their referenced socket frames.

Bindings do not infer relationships from part names or nearby geometry. A window
frame follows an opening only if their program parameters and positions are
explicitly bound to shared controls. Existing ordinary geometry, target and
program parameter guards remain in force.

Use `describe_command` for `asset_apply` and `asset_preview`, and `schema` for
complete expression and binding shapes. `asset_inspect` exposes the retained
parametric definition, evaluated values and dependency graph alongside all part
programs, instances and sockets.

## Editing and previewing

`set_asset_parameters` changes supplied shared controls in one asset transaction:

```json
{"command":"asset_apply","expected_revision":1,"request_id":"resize-building","commands":[{"command":"set_asset_parameters","values":{"wall_width":5.6,"wall_height":3.3}}]}
```

The controls must already exist in the asset definition. Only source programs
whose bound values change need regeneration; unchanged source documents retain
their identity, revision and geometry. Placement and socket changes publish in the
same transaction as geometry. Snap dependents resolve against the candidate frames.

Before applying, use the same nested commands in `asset_preview`:

```json
{"command":"asset_preview","expected_revision":1,"commands":[{"command":"set_asset_parameters","values":{"wall_width":5.6,"wall_height":3.3}}]}
```

The preview executes and validates a private candidate using the configured
executor. It returns `valid`, the current asset identity/revision and backend,
plus `changes` on success or a `diagnostic` on failure. Changes identify affected
source parts and moved instances. `socket_changes` contains explicit `part` and
`socket` fields; `changed_sockets` contains display labels only, since names may
contain dots. Added/removed sources or instances are included in the corresponding
change lists. A stale revision is a failed
preview diagnostic. Publication, history and request records remain unchanged.

`asset_preview` returns a diagnostic report. Check `valid` before sending
`asset_apply` with the same commands, expected revision and a fresh request ID.
Apply executes and validates again. To inspect and publish the exact candidate
with a single geometry execution pass, use
[`asset_prepare` and `asset_commit`](local-parts.md#prepare-and-commit-an-edit).
Routing and decoding failures return protocol errors. Entity IDs in failure
diagnostics refer to the unpublished candidate.

## Persistence and bounds

The parametric definition is part of the asset snapshot. Undo/redo restores shared
controls, bindings, programs and resolved placements together. Native files retain
it alongside recipe outputs and the request ledger. Schema 1 remains readable for
older local-part files; any retained parametric state or command additionally
requires `parametric_local_parts_v1`, even when the current state has been undone
to a non-parametric snapshot. Recovery checks the evaluated bindings and replays
commands against retained actual executor recipes.

A definition permits at most 128 controls and derived values combined, 512 bindings,
4,096 expression nodes across all derived values and binding expressions, and
expression depth 32. Existing asset, program and 64 MiB native-file limits remain.
Each destination may be bound once. A batch accepts at most one `set_parametric`
and one nonempty `set_asset_parameters`; the definition and supplied control
updates are resolved before part commands regardless of their list position.

Manual edits to bound part parameters and replacement/baking of their programs
reject. Frame-list edits may retain the old bound translation or supply its newly
evaluated value; conflicting translations reject. Proper rotation edits remain
allowed. Replace the definition to remove a binding before editing that field
independently. An empty definition removes all bindings while leaving the current
represented part parameters and frames in place.

[Instance patterns](asset-patterns.md) share this expression graph for exact integer
counts, spacing, prototype translation and pivoted rotation. Their expressions
share the same node/depth budget; generated instances remain separate from authored
instances. Preview reports additions and removals explicitly.

## Acceptance workflow

The [door/window module fixture](examples/parametric-assets/README.md) retains
13 independent sources. Changing wall width and height also resizes the window
opening, its horizontal trim and the cornice. A parameter-bound wall socket moves
the snapped cornice. Door sources and other unrelated geometry stay unchanged.
The workflow checks authored dimensions and openings, preview isolation, atomic
failure, undo/redo and one native reopen. It uses a fresh ignored output directory:

```sh
python3 scripts/verify_parametric_asset.py --out artifacts/local/my-parametric-building
```

The default is explicit CPU reference construction. Add `--gpu` to select actual
configured GPU construction; record that run separately with its adapter. Topology planning, asset dependencies, assembly resolution,
publication validation and native recovery remain CPU work. No performance or
all-assets correctness claim follows from this bounded example.

## Recorded building result

The retained report and before/after gallery (`artifacts/parametric-assets/README.md`, archived)
record one explicit CPU reference workflow. Its baseline matches the retained
local-parts baseline exactly. The combined edit changes five source meshes and
three instance frames, while eight source documents preserve IDs, revisions and
geometry exactly. Maximum authored box endpoint error remains below `1.06e-7`
under the unchanged `1e-5` gate. Cycle and invalid-wall candidates fail without
publication; undo/redo and one native reopen followed by the same edit pass.
An actual pre-feature local-parts checkpoint also loads and resaves byte-exactly.
No actual GPU or full workspace suite was run for this asset-orchestration change.
