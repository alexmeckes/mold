# Solids with named dimensions

Already have native files? [List their controls and bound vertices](edit-files.md#find-the-controls-first)
before choosing a dimension or a count-checked local edit.

Use these builders to change dimensions later with `doc.set_parameters`.
Each returns an ordinary [Program](programs.md) with one `indexed_surface`
step named `body`. The native file keeps the controls and their bindings.

With `PYTHONPATH=sdk/python` and `MESH_CLI` set to the executable, try a box
on the CPU reference executor.

```python
import os
from mesh import ProgramDocument, editable_box, editable_loft, editable_prism
from mesh_kernel import Client

with Client(os.environ["MESH_CLI"], reference=True) as client:
    doc = ProgramDocument(client)
    doc.build(editable_box(2, 3, 4))
    doc.set_parameters(width=4, height=2)
    assert doc.inspect()["mesh"]["bounds"]["max"] == [2, 1.5, 2]

prism = editable_prism([(0, 0), (2, 0), (0, 1)], 1)
loft = editable_loft([(0, 0, 0, 1), (2, .25, 0, .5)], sides=8)
print(sorted(loft.program()["parameters"]))  # radius0, radius1, z0, z1
```

Build each new program in a fresh ordinary session.

| Builder | Controls and geometry |
| --- | --- |
| `editable_box(width, depth, height)` | Positive `width` along X, `depth` along Y and `height` along Z. The base stays centered at the origin. |
| `editable_prism(points, height)` | Supply 3–31 XY points counterclockwise as seen from +Z, without repeating the first. `x0`, `y0`, `x1`, `y1`, … each move both ends of one vertical edge. Positive `height` raises the top from Z = 0. |
| `editable_loft(rows, *, sides)` | Supply 2–32 rows of `[z, center_x, center_y, radius]` in strictly increasing Z order. Each row has a level and positive radius named `z0`, `radius0`, … with 3–64 sides starting along +X. |

The program budget is 64 controls. The loft uses triangular sides and polygon
caps. Python stores cosine and sine as affine scales. Rust evaluates each XY
coordinate as radius times scale plus the fixed center coordinate. A native
affine coordinate can reference one control. Centers have no independent
parameter. For a local translation, [shift the selected ring](surface-edit.md#shortcuts-for-repeated-edits)
when the exact offsets are representable. Changing the side count requires
a new definition. For custom bindings use [indexed authoring](indexed.md).

Each ring has a vertex group such as `row_0` or `row_1`. The face groups are
`start_cap`, `end_cap` and `side`. For the box top, resolve
`vertices.group_row_1` with four vertices or `group_end_cap` with one face.

All builders accept keyword arguments `coordinate_bound=1e6`,
`max_rounding_error=1e-5` and `material=0`. Use finite floats or integers
exactly representable as f64. Rust checks coordinate limits, conversion to
f32 and geometry on build and edit. Preserve the prism winding and loft
level order when editing. Individual parameter bounds cannot enforce these
relationships. A rejected native edit leaves the previous revision intact.
