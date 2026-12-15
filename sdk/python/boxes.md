# Fused rectilinear box solids

`mesh_boxes.box_solid(boxes, *, coordinate_bound=1e6,
max_rounding_error=1e-5, material=0)` returns one native
[indexed surface action](indexed.md) for `Program.add`. Each input is exactly
`{"min": [x, y, z], "max": [x, y, z]}` in model units. Face-joined and
overlapping axis-aligned boxes fuse through occupied coordinate-compressed spans;
shared internal faces are omitted. For rectangular cuts, use the
[box difference drawing](#cut-boxes-from-stock). Both constructors operate on
world-axis-aligned boxes.

```python
from mesh_boxes import box_solid
from mesh_program import Parameter, Program
from mesh_author import build, revise

def blocks(h):
    return [{"min": [0, 0, 0], "max": [2, 1, h]},
            {"min": [1, 0, 0], "max": [3, 1, h]}]

def exported(h):
    return {"box_union": {"boxes": blocks(h), "tolerance": 1e-6}}

height = Parameter("height", 1, .5, 2)
program = Program().add("body", box_solid(blocks(height)))
options = dict(binary="target/release/mesh-cli", reference=True, verify=True, receipt=True,
               checks={"components": 1, "boundary_loop_count": 0,
                       "volume": {"outward": True}})
first = build(program, out="artifacts/local/boxes-first", export_checks=exported(1), **options)
raised = revise(first["paths"]["native"], {"height": 1.5},
                expected_parameters={"height": 1},
                out="artifacts/local/boxes-raised", export_checks=exported(1.5), **options)
```

Run from the workspace root with `PYTHONPATH=sdk/python`, a current CLI, and fresh
output directories. This explicitly selects the reference CPU executor. The
example's union volume changes from 3 to 4.5. Verification independently reopens
native history and compares exported OBJ bytes. The [box union check](box-check.md)
compares sampled surfaces in both directions against the numeric target boxes in
metres. For a `box_solid` export, add `"grid_panels": True` inside the
`box_union` policy to verify that every exposed grid rectangle is covered by
its two outward triangles, including either diagonal. The default sampled
policy also accepts other tessellations. Its measurements and artifact hashes are saved in the delivery receipt.

Planes accept finite literals, declared `Parameter` objects and their affine
`.ref(scale=..., offset=...)` references. To move a fixed-thickness plate, share
one control across its two planes:

```python
bottom = Parameter("plate_bottom", .35, .2, .8)
plate = Program().add("plate", box_solid([
    {"min": [0, 0, bottom], "max": [1, 2, bottom.ref(offset=.025)]},
]))
```

Editing `plate_bottom` moves both planes. The native source retains the authored
control and `.025` offset. Python does not evaluate replacement mesh coordinates.
Native binary64 multiply/add arithmetic and checked ordinary f32 conversion still
apply; the offset is an authored thickness expression, subject to those precision
checks.

All axis planes must have a fixed strict ordering throughout their declared
domains. The constructor reuses [cell_solid's complete domain proof](cells.md),
including the conservative same-owner, equal-scale affine proof with rounding
bounds. A `Parameter` alone can form the lower plane and its positive-offset
reference the upper plane. Negative common scales work too. Different scales or
owners require strictly separated independent intervals. Crossing, touching or
ambiguous plane domains reject even when the initial values are ordered, or when
both planes would be internal to the union. Narrow domains only when that reflects
the actual intended edit range; retain coordinate and rounding guards.

Compression merges only exactly identical literals or exactly repeated expressions
on the same `Parameter` object. Literal equivalence uses losslessly represented
binary64 values, preserving the distinction between positive and negative zero.
Affine expression equivalence includes the signs of scale and offset zero. A
bare `Parameter` and an explicit `.ref()` remain distinct authored expressions;
coincident distinct expressions reject rather than being rewritten. Separately
created parameter objects also stay distinct, even with equal declarations. Reuse
the same object/expression at shared planes. Conflicting declarations under the
same parameter name reject with exact binary64 and zero-sign comparisons. Raw
Scalar mappings have no local bounds and are rejected.

The action contains outward quads and the same nonempty `x_min`, `x_max`, `y_min`,
`y_max`, `z_min`, `z_max` face groups as `cell_solid`. Consume named roles such as
`body.group_x_max` with [count-checked targets](programs.md). Coplanar adjacent
quads remain separate logical faces. Exact grid corners share vertices; there is
no epsilon welding, coordinate rounding, smoothing or attribute interpolation.
`material` assigns one material to the entire union. Separate components are
allowed. Edge-only or vertex-only contacts receive shared corners and may fail
native manifold validation. Native validation remains authoritative on every
build, edit and replay.

Inputs must be sized sequences with 1–256 boxes and three coordinates per endpoint.
Every minimum must be strictly below its maximum. Before expanding occupancy,
the constructor bounds the whole compressed grid at 16,384 cells and the sum of
all box-span visits at 65,536, counting overlaps repeatedly. These conservative
work limits can reject a union whose final boundary would be small. No dense
voxel array is allocated. The resulting cell boundary retains native limits of
16,384 vertices, 16,384 faces and 65,536 corners; coordinate, rounding, material and
transport limits from the [indexed action](indexed.md) also apply. No new native
operation or schema is introduced.

## Move one box face

For a saved `box_union` drawing, select the box by its zero-based position in
the authored `boxes` array. Choose its lower or upper world-coordinate bound
with `min-x`, `max-x`, `min-y`, `max-y`, `min-z` or `max-z`. For example,
a box with upper X equal to 1 can be lengthened to 1.25 if the plane is unique
and stays strictly between the same neighboring grid planes:

```sh
PYTHONPATH=sdk/python python3 -m mesh edit-box-face --binary target/release/mesh-cli \
  --reference --source artifacts/local/block/native.mesh.json \
  --box 0 --face max-x --expect 1 --to 1.25 --out artifacts/local/longer-block
```

Use `mesh.edit_box_face(source, box=0, face="max-x", expected=1, value=1.25,
binary=BINARY, out=OUT, reference=True)` from Python. The command checks the
original saved drawing and native construction, makes one guarded revision,
and verifies the revised export on fresh reopen. Other box dimensions stay
fixed. Subdivision vertices along the moving plane can shift on adjacent flat
surfaces. Shared or crossing planes, invisible changes inside the union and
moves that collapse at native precision are rejected. For a bound parameter
use `edit-dimension` with its authored name. Box-face edits currently require
an ordinary drawing without native game attributes.

## Edit several literal box planes

A plain literal `box_union` or `box_difference` drawing can be edited after
building, without declaring dimension controls in advance. Use
`mesh.edit_box_faces(source, changes=changes, binary=BINARY, out=OUT,
reference=True)` or the CLI:

```sh
PYTHONPATH=sdk/python python3 -m mesh edit-box-faces --binary target/release/mesh-cli \
  --reference --source artifacts/local/pocket/native.mesh.json \
  --changes '[{"operand":"cutters","axis":"z","side":"min","old":0.25,"value":0.3,"count":1}]' \
  --out artifacts/local/shallower-pocket
```

The example selects the pocket floor in the difference drawing below. For a
larger batch, pass `--changes-file changes.json` (or `-` for stdin) instead of
`--changes`. Each array member has exactly `operand` (`boxes` or `cutters`),
`axis` (`x`, `y`, `z`), `side` (`min` or `max`), `old`, `value`, and positive
integer `count`. It selects every matching literal endpoint in that operand
array and requires exactly `count` matches against the original drawing.
Numeric guards compare exact binary64 values, including the sign of zero.
Bound parameter expressions require the named dimension edit commands.

All changes resolve against one source and publish as one verified revision.
Include every endpoint sharing a moved coordinate plane, across stock and
cutters when necessary. Paired bounds can move together to translate a cutter.
The final drawing must preserve strict plane order, valid extents, precision,
resource and physical checks. Duplicate targets, incomplete shared planes,
unmatched counts and changes with no visible boundary effect reject. Existing
quality settings remain in force. Publication includes a fresh-process reopen,
independent export checks and a receipt; failures leave the source intact.
The legacy `edit-box-face` command remains available for one unshared union
extent.

## Cut boxes from stock

Use the `box_difference` drawing to cut rectangular slots, blind pockets,
through-openings and enclosed cavities into one or more axis-aligned boxes.
Supply the additive boxes in `boxes` and the volumes to remove in `cutters`.
Overlapping cutters remove their shared volume once. For example, this drawing
cuts a pocket from the top of a slab:

```json
{
  "kind": "box_difference",
  "boxes": [{"min": [0, 0, 0], "max": [2, 2, 1]}],
  "cutters": [{"min": [0.5, 0.5, 0.25], "max": [1.5, 1.5, 1]}],
  "grid_panels": true, "tolerance": 0.000001, "volume_tolerance": 0.000001,
  "max_triangles": 256
}
```

Pass the file to `python3 -m mesh draw --spec FILE`. To change the pocket
depth later, use [a guarded literal plane batch](#edit-several-literal-box-planes),
or bind the cutter’s lower Z coordinate to a named dimension and
declare its allowed range in the drawing envelope. A verified edit then
reopens the original model, changes the bound coordinate and checks the new
surface against the revised drawing. See [drawing dimensions](drawings.md).

The constructor retains the coordinates as native Scalars. All distinct
planes must keep their order over the full declared parameter ranges, even
when a cutter extends beyond the stock. The cut must remove material and
leave a nonempty valid boundary. The independent physical policy measures
the expected volume, bounds and boundary topology. With `grid_panels: true`,
it also checks every outward rectangle, including pocket walls and cavity
surfaces, against the exported triangles.

The ordinary binary must list `box_difference` in the capability
`dimension_target.kinds` to save or reopen its drawing. Rebuild the CLI from
this checkout if an older binary rejects that kind. Verified drawings accept
up to 128 stock boxes and 128 cutters, subject to the constructor and physical
check budgets. Rectangular panels with `grid_panels: true` have additional
cage-size limits. Entity references are scoped to the revision.
