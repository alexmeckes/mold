# Attributed solid Booleans

Use `describe_operation` for `attributed_boolean_solid` for a direct whole-body
operation, or `attributed_boolean_body` for an ordinary Scalar program action.
These are explicit opt-ins for clipping independent UV1 and RGBA fields from
source and operand faces. Existing `boolean_solid`, `boolean_body` and convex
`boolean` contracts remain unchanged.

The [editable service-panel pocket](examples/attributed-boolean-solid/program.json)
cuts a 2×2×1-deep pocket into a 6×4×2 stock panel. Stock and cutter carry separately
authored box-projected lightmap charts at different scales and distinct colors.
`tool_x` moves the cutter without moving either body's material coordinates.
The intended closed result has volume 44, one component and Euler characteristic
2, with a floor at z=0 and the uncut stock roof at z=1. Cutter-derived cut faces
use material 22 and remain in `pocket.operand.tool_shell`, derived from the
body's explicitly count-checked six-face `tool_shell` output. The [legacy program](examples/attributed-boolean-solid/legacy-program.json)
is a control for the existing refusal of varying optional channels; its geometry
without those charts already works. New acceptance requires retained execution
of the new operation, not merely that control.

## Interfaces and fields

The direct operation has the same fields as `boolean_solid`:
`kind` (`union`, `difference` or `intersection`), `operand` (a complete `PolyMesh`)
and optional `operand_roles` (named face ID lists in that operand). It acts on the
entire current closed source. There is no selection edit or count-checked program
edit form. Direct numeric IDs remain scoped to their explicit operand mesh.

The program action has the same fields as `boolean_body`: `mode`, `body`,
`matrix`, `offset` and optional `material`. `body` names an earlier `body`
definition. Its steps run in an isolated document using the configured executor;
placement retains the existing explicit CPU preflight. Matrix and offset Scalars
lower through the established checked represented-f32 path. These are not new
f64 placement controls or a precise feature-stack operation. The optional
material override changes operand face materials before clipping. Body definitions
cannot nest bodies or reference outer bodies; existing program/body/step limits
and named output validation remain.

UV0 follows existing Boolean transfer. For optional UV1 and RGBA, each originating
face is evaluated independently at the true rational clipping point before f32
position publication. Present corner channels must be complete. Varying channels
require an exactly planar originating face and a single exactly affine chart over
all its corners. UV1 and RGBA are verified separately; no cross-face or cross-body
averaging occurs. Source and tool may independently omit either channel.

A surviving authored corner retains its channel bits, including signed zero.
Bit-constant channels retain their value. Newly clipped samples use exact rational
affine evaluation and audited nearest-f32 conversion; both the exact channel value and the stored
binary32 color must lie in the inclusive range from zero to one. A field audit
failure stops the operation before any alternate reconstruction. Non-affine charts, unresolved exact
geometry, or distinct rational vertices that would require f32 coalescing reject.
The operation does not approximate a non-affine texture chart or bake a replacement.

All prior closed orientation/nesting, physical triangulation, contact, precision
and topology checks remain. Input source and operand are each limited to 2,048
vertices, faces and physical triangles; operand role limits remain 128 names.
The same shared four-million work budget now also accounts for chart setup,
evaluation and conversion. The 4,096-bit exact arithmetic, 8,192 intermediate
fragment and 4,096 output-polygon/exact-vertex bounds remain. Added attribute work
may exhaust the same budget earlier; there is no second uncharged pass.

## Named results and recovery

The output roles match the existing solid Boolean: `faces`, `source_surfaces`,
`operand_surfaces`, `cut_surfaces` and `operand.<role>`. Difference cut faces retain
the corresponding tool chart even though their orientation reverses. Existing
face/edge ancestry remapping is used; references remain revision-scoped. The
operation does not promise to retain every original polygon ID.

The independent capability `attributed_boolean_solid_v1` follows
`inset_perforated_surface_region_v1`. Its typed usage guard covers direct operations,
program actions, nested bodies/Boolean operands, current and historical definitions,
receipts and abandoned requests. Asset requirements include retained embedded use
and unreferenced documents. Native versions are unchanged; older readers reject
retained use. Prepare/discard/commit, replay, undo/redo and ordinary/asset reopening
retain the explicit operation.

Run `python3 scripts/review_attributed_boolean_solid.py --mode both
--old-reader OLD_CLI --out NEW_DIRECTORY` after integration. The driver independently
calibrates signed face-local source/tool charts before clipping, checks all output
UV1 corners against those charts, material/color origin, exact rational volume,
pocket rays, all four source/tool UV1-presence combinations, cutter relocation,
recovery and native reopening. In `--mode both`, files reopen on the opposite
executor (CPU to GPU and GPU to CPU), verify the immutable mesh, replay the
retained edit and regenerate with a new parameter edit. Single-executor mode
reopens on that same executor. It requires an actual GPU adapter for that branch
and writes a fresh directory. Preserve its execution report for acceptance claims.
