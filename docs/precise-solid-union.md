# Precise convex solid union

Optimization is paused. `precise_solid_union` joins two closed outward convex
solids into one welded exterior in an explicit [precise document](precise-modeling.md).
Discover the selection operation with `describe_operation`, the containing
`precise_apply` or `precise_prepare` envelope with `describe_command`, and the
typed bundle with `schema`.

## Operands and placement

Use two disjoint count-checked face targets, each covering exactly one complete
connected closed solid. Each operand is bounded to 256 faces and 512 represented
triangles. Triangles and planar quads retain their physical diagonals. Both
operands must be convex and outward oriented in their represented coordinates.
The result may be concave and is therefore not necessarily eligible as an
operand for another union in this first version.

The source and tool start as valid separate components. The required
`tool_placement` applies a proper rigid `matrix` and `offset` privately while
constructing the union. It does not publish an intersecting intermediate mesh.
The placed tool must intersect the source with positive volume; the original
tool is consumed by the union.

Concave or open operands, containment, disjoint or contact-only results,
coplanar facets, and any original operand vertex exactly on any opposing facet's
support plane reject, even when that vertex is remote from the finite facet.
An edge–edge incidence during positive-volume overlap has no separate blanket
rejection; the final welded manifold and orientation checks still apply. There
is no coordinate snapping or automatic tolerance expansion. Source/tool
overlap is authorized only inside this operation; unrelated geometry retains
the existing contact checks.

Inside `precise_apply` or `precise_prepare`, the document command is:

```json
{
  "command": "apply_to_target",
  "target": {"source":{"kind":"output","step":"base","role":"faces"},"entity_kind":"face","min_count":8,"max_count":8},
  "operation": {
    "kind": "precise_solid_union",
    "tool": {"source":{"kind":"output","step":"arm","role":"faces"},"entity_kind":"face","min_count":8,"max_count":8},
    "tool_placement": {"matrix":[[0.6,-0.8,0],[0.8,0.6,0],[0,0,1]],"offset":[-5.125,-7.5,-0.25]}
  },
  "output_prefix": "bracket"
}
```

The counts above belong to the example's rectangular profile-solid operands.
Discover and count-check targets for other sources. Names identify output roles;
entity IDs and resolved references remain revision-scoped and require lossless
u64 handling.

## Attributes, outputs and execution

The result retains exterior fragments of both original represented surfaces;
buried overlap faces are removed and the intersection boundary shares vertices.
Named face roles are `faces` (the complete union), `source`, `tool` and
`untouched` (unrelated surviving faces). Source/tool roles partition the union
by operand ancestry. No artificial closing cap or replacement material is added.

Exterior descendants inherit their operand's material and shading. UV0, UV1 and
colors interpolate on the frozen original represented triangle. Authored seam
and crease attributes follow surviving edge descendants; wholly new edges have
zero crease. Unrelated geometry and attributes remain intact. Source and tool
coordinates, represented diagonals and interpolation domains are not rounded or
replaced to make a rejection pass.

Exact rational classification, clipping, conformity and welding run on the CPU.
Union fragments also triangulate in their original rational rings, preserving
boundary stations and checking exact coverage before conversion.
Generated position recipes use the configured executor, followed by strict CPU
publication validation against the immutable construction certificate. The
existing cutting bounds apply: 8,192 output fragments/position recipes, 128
conformed corners per polygon, 32,768 working corners, four million exact-work
steps and 4,096-bit intermediate rational fields, plus global mesh limits.
CPU/device agreement does not independently prove union geometry or establish
a performance advantage.

## Editable stacks and recovery

In a [precise feature stack](precise-feature-stack.md), the feature has an outer
`name` and primary `target`, with
`operation: {"operation":"solid_union","tool":...,"tool_placement":...}`.
Targets and feature ordering stay fixed. Change the complete rigid placement
with `{"action":"edit_solid_union","name":"bracket","tool_placement":...}`;
it is also accepted in `edit_batch`. Upstream constructor or placement edits
regenerate the union from the immutable stack source. A rejected regeneration
leaves mesh, parameters, outputs and revision unchanged.

Prepare/commit/discard, request replay, undo/redo and native recovery use the
explicit precise API. Retained operations and features require
`precise_solid_union_v1`, including history and request branches. Recovery
reconstructs the retained union; the existing 64 MiB checkpoint limit remains.
This is separate from ordinary Scalar programs and ordinary Booleans.

## Small angled bracket

The [eight-request example](examples/precise-solid-union.jsonl) constructs two
attributed rectangular solids, unions a privately rotated tool, then changes its
placement once. The base is `[0,2] × [0,1] × [-1/2,1/2]`. The tool is authored
remotely at `[10,12] × [-1/2,1/2] × [0,1]`; its frozen local coordinates are
preserved. Writing `u = x_local - 10`, its final placement is
`x = 7/8 + (3/5)u - (4/5)v`, `y = y0 + (4/5)u + (3/5)v`,
`z = w - 1/4`, with `y0 = 1/2`, then `5/8`. Matrix and offset values are
authored binary64 controls; the 3–4–5 rotation gives the analytic expectation.

Each operand has volume 2. In tool coordinates, the overlap is
`-1/2 ≤ v ≤ 1/2`, `0 ≤ u ≤ (1-y0)/(4/5) - (3/4)v`, with height `3/4`.
The base's X bounds are inactive on this region. Integrating gives union volume
`113/32 = 3.53125` initially and `467/128 = 3.6484375` after the edit.
These expectations come from the authored solids, independently of engine
clipping. The offline checker also requires a single connected closed oriented
surface, Euler characteristic 2, both materials and colors, and matching UV0/UV1.

Run from the workspace root using a fresh ignored directory:

```sh
mkdir artifacts/local/my-solid-union
target/release/mesh-cli run --reference < docs/examples/precise-solid-union.jsonl > artifacts/local/my-solid-union/reference.jsonl
target/release/mesh-cli run < docs/examples/precise-solid-union.jsonl > artifacts/local/my-solid-union/gpu.jsonl
python3 scripts/check_precise_solid_union.py artifacts/local/my-solid-union/reference.jsonl --gpu artifacts/local/my-solid-union/gpu.jsonl > artifacts/local/my-solid-union/summary.json
```

The [checker](../scripts/check_precise_solid_union.py) reads existing responses;
it does not build or run modeling, perform a history matrix or save a second
checkpoint. It records the actual backend/adapter and requires exact CPU/device
mesh and attribute equality. A completed report establishes only this small
fixture's scope; larger concave assemblies and general Boolean support remain
outside this contract.

The retained run (`artifacts/precise-solid-union/README.md`, archived) passes both states
on explicit CPU reference and Apple M5 Pro / Metal with exact mesh/attribute and
GLB equality. Both are closed connected solids; the largest independent volume
error is `2.6645352591003757e-15`. Six focused geometry/document/CLI tests pass,
including one positive native roundtrip in the final document test. Verification
stays within this small workflow; no exhaustive history matrix or full workspace
suite was run for this addition.
