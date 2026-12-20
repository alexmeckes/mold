# Local asset patterns, pivot rotations and clearance

[Local assets](local-parts.md) can retain named patterns that place repeated
instances of one part. Shared [asset controls](parametric-assets.md) drive count,
spacing, starting position and angle. Source geometry remains independent and
reusable; pattern edits do not duplicate or weld source meshes. Optimization is paused.

## Pattern definitions

Submit `set_patterns` inside `asset_apply.commands` to replace the complete
pattern list. Each pattern has `name`, source `part`, immutable `base_frame`,
`pattern`, and an explicit conversion `tolerance`. Optional `rotation` and
`translation` provide expression-driven prototype placement.

| Pattern kind | Controls | Generated names |
| --- | --- | --- |
| `linear` | `count` and three-component `spacing` | `name[0]`, `name[1]`, … |
| `grid` | Two `counts` and two three-component `spacing` vectors | `name[row,column]` |
| `radial` | `count`, authored `pivot`, unit `axis`, and `angle_step` in radians | `name[0]`, `name[1]`, … |
| [`path`](curve-asset-patterns.md) | Named open curve/path resource, count or physical spacing, margins and orientation | `name[0]`, `name[1]`, … |
| [`closed_path`](closed-asset-patterns.md) | Named closed cubic, cyclic count or spacing, offset and explicit seam policy | `name[0]`, `name[1]`, … |
| [`surface`](surface-asset-attachments.md) | Explicit selected surface, projected local samples, normal offset and rigid alignment | `name[0]`, `name[1]`, … |

Counts are expression results that must be exact finite integers. They are never
rounded. Index names remain unchanged when counts grow or shrink; changing a grid
column count does not rename surviving row/column indices. Zero count produces no
instances. Duplicate pattern names, generated/authored name collisions, missing
parts and excessive counts reject atomically.

The prototype starts from `base_frame`. Optional `rotation` applies an absolute
rotation about its authored pivot and axis; optional `translation` then replaces
its translation. Linear/grid offsets are added in assembly coordinates. A radial
pattern rotates the resulting prototype around its separate pivot/axis by
`index * angle_step`, changing both position and orientation. No normalization or
per-step accumulation alters the authored controls.

Generated instances precede authored instances in the resolved assembly, allowing
an authored instance to snap to a generated instance's socket. A count reduction
that removes a referenced target rejects rather than selecting a replacement.
Edit pattern controls to move generated instances; direct bindings to generated
names are unsupported. `set_instances` replaces only authored instances.

`asset_inspect` exposes pattern definitions, expanded instances, the authored
instance list, and structured `pattern_membership` entries containing a pattern
name and index vector. Use those fields rather than parsing generated names.
`asset_preview` additionally lists `added_instances` and `removed_instances`;
its existing movement report retains resolved snap propagation. References remain
asset/part revision scoped, and generated names do not imply persistent mesh IDs.

## Pivoted rotation controls

An `instance_rotation` binding identifies an authored frame-placed `instance` and
retains `base_frame`, f64 `pivot`, unit `axis`, `angle` expression in radians, and
`tolerance`. It controls the complete frame, including the position orbiting the
pivot. Translation and rotation bindings cannot compete for that same frame.
Evaluation always starts from the retained base frame, so repeated updates and
native recovery do not accumulate rotations. A submitted authored instance list
may retain the previous frame, the binding's exact base frame, or its newly
evaluated frame; an unrelated conflicting frame rejects.

For every rotation, the axis must already be unit length within the documented
numeric guard (`abs(dot(axis, axis) - 1) <= 1e-10`). f64 evaluation is converted to an ordinary f32 rigid frame under
the supplied absolute component tolerance. Existing finite, representability,
proper-rotation and placed-geometry guards remain in force. These tolerances do
not certify game-engine transform arithmetic or analytic surface fidelity.

## Selected clearance inspection

`asset_inspect_clearance` takes the current `expected_revision` and the existing
[clearance parameters](assembly-clearance.md), selecting explicit instance pairs:

```json
{"command":"asset_inspect_clearance","expected_revision":1,"params":{"pairs":[{"first":"louvers[0]","second":"louvers[1]","minimum_clearance":0.07}]}}
```

The result includes asset identity/revision, `instance_sources` mapping instances
to part names/document identities/revisions, and the original diagnostic `report`.
Witness face and triangle IDs belong to those source documents and that revision;
clients must preserve u64 IDs losslessly. Stale queries return no witness report.

Execution is `cpu_diagnostic`, including in GPU construction sessions. Existing
bounds, exact contact predicates, approximate distances and containment ambiguity
remain unchanged. Check `clearance_pass` and `all_clear`; a successful request
can report contact, insufficient clearance or an indeterminate result. Only the
requested pairs are checked. Intentional overlaps elsewhere in an assembly remain
permitted, and clearance inspection never changes geometry or history.

## Limits and persistence

An asset accepts at most 128 patterns and 1,024 total authored plus generated
instances. Each count is in 0..1,024; a grid product and the aggregate instance
count must fit the same total bound. Pattern expressions share the existing
4,096-node total and depth-32 limits with the asset's derived values and bindings.
Names, source documents and native files keep their existing bounds.

Patterns, immutable rotation bases, controls and authored instances are saved in
the native asset alongside expanded placements and history. The new
`asset_patterns_v1` capability is required for retained pattern commands/state or
rotation bindings, including undone history. Earlier local-part and parametric
checkpoints remain readable. Native recovery re-evaluates placements and compares
them with retained snapshots, then verifies transaction recipes as before.

## Verification workflow

The [adjustable vent](examples/asset-patterns/README.md) changes width, louver count
and tilt together. It reuses one louver source, preserves fixed mounting sources,
and inspects selected adjacent-louver and louver/frame clearances. Preview,
independent placement checks and native recovery use a fresh output directory:

```sh
python3 scripts/verify_asset_patterns.py --out artifacts/local/my-pattern-vent
```

This workflow uses explicit CPU reference construction. Rotation/pattern planning,
clearance and persistence are CPU work. No performance improvement, all-pairs
clearance certificate or GPU execution is implied.

## Recorded result

The retained vent report and gallery (`artifacts/asset-patterns/README.md`, archived) record
33 passing focused Rust tests and one CPU reference workflow. Five→seven louvers
reuse one exported source mesh, with width and tilt updated atomically. Maximum
world-corner error is below `2.94e-8` under the original `1e-5` gate. The selected
adjacent/frame clearances, preview isolation, undo/redo and native recovery pass.
An older parametric checkpoint loads and resaves byte-exactly. The initial native
capability diagnostic regression and its corrected rerun remain in the evidence.
No actual GPU, full workspace or performance suite was run for this addition.
