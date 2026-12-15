# Editable separable height reliefs

A `separable_height_grid` drawing makes one closed ordinary solid on an XY
rectangle, with a flat `bottom` and upper height `(base + f[i]) + g[j]` at
`(x[i], y[j])`. Between knots, `f` and `g` are piecewise linear. Supply 2–33
strictly increasing knots on each axis and matching height arrays. Every upper
knot must lie strictly above the floor. Coordinates and tolerances are metres.

The native program retains these logical inputs and named Scalar references.
A later parameter edit regenerates the complete grid, perimeter walls and floor;
it does not infer a new height field from exported triangles. This is an ordinary
program action, separate from precise feature-stack commands.

For a literal knot, use `edit-height-knot --axis x --station 1 --expect .2 --to .3`
with the original native file. The selector guards the original station and
contribution, edits one retained source field and checks the reopened geometry
against the revised drawing. See the [runnable CLI syntax](README.md#choose-a-construction-from-the-drawing).
Use a named parameter revision for a bound knot.

Run this example from the workspace root after building the release CLI:

```python
from pathlib import Path
import tempfile
from mesh import build_drawing, revise

Path('artifacts/local').mkdir(exist_ok=True)
work = Path(tempfile.mkdtemp(prefix='relief-', dir='artifacts/local'))
spec = {
    'kind': 'separable_height_grid',
    'dimensions': {'crest': .5},
    'x': [0, 1, 2], 'y': [0, 1],
    'f': [0, {'parameter': 'crest'}, 0], 'g': [0, .25],
    'base': 1, 'bottom': 0,
    'tolerance': 1e-5, 'volume_tolerance': 1e-4, 'max_triangles': 40,
}
result = build_drawing(
    spec, parameter_bounds={'crest': {'min': .25, 'max': .75}},
    binary='target/release/mesh-cli', out=work/'original', reference=True)
changed = revise(
    result['paths']['native'], {'crest': .625},
    expected_parameters={'crest': .5}, use_saved_target=True,
    target_values={'crest': .625}, binary='target/release/mesh-cli',
    out=work/'changed', reference=True, verify=True)
assert result['ok'] and changed['ok']
```

Use `PYTHONPATH=sdk/python python3 example.py` for this script. The named knot
edit retains the independently declared target, updates its `crest` value and
verifies the reopened native checkpoint and OBJ against the revised drawing.
The same descriptor works with [drawing JSON delivery](drawings.md), using a
`drawing` object and `parameter_bounds` beside it. Bindings with optional
`scale` and `offset` are accepted in `x`, `y`, `f`, `g`, `base` and `bottom`.
Quality fields and precision settings remain literal.

`mesh.separable_height_grid_policy(x, y, f, g, base, bottom, *, tolerance,
volume_tolerance, max_triangles, samples=None, coordinate_bound=1e6,
max_rounding_error=1e-5)` returns independent `checks` and `export_checks`.
The [dimension-policy compiler](dimension-policy.md) supports the same fields.
Neither checker reads the model to construct its expected geometry.

The checker independently constructs both complete XY grids: one lower and one
upper quad per cell, with vertical perimeter quads. Full oriented cage/triangle
correspondence checks every vertex and face, including the floor and walls;
sparse optional `samples` supplement that coverage. It requires one closed
connected oriented manifold and Euler characteristic 2. Its bounded cage admits
at most 256 vertices (128 upper grid nodes), 256 faces, 1,024 corners and
2,048 triangles; these limits
can restrict knot counts below 33. `max_triangles` may impose a smaller limit.
The native constructor also applies its own topology and geometry validation.

Expected volume is the exact rational integral of the continuous drawing:
`(base-bottom)*width*depth + depth*integral(f) + width*integral(g)`.
The integrals use exact trapezoids on represented authored f64 knots. The volume
interval rounds inward around this value, retaining the caller's absolute
`volume_tolerance` in cubic metres. Authored f64 addition can slightly warp a
quad; every possible quad diagonal, for both authored and represented f32
coordinates, must still fit that original interval or construction refuses.
No tolerance is increased to admit a drawing.

Optional positive `coordinate_bound` and nonnegative `max_rounding_error` default
to `1e6` and `1e-5`. Both validate as finite literals. Every actual coordinate,
including the floor, must obey the bound before and after f32 conversion and
remain within the requested conversion error, with no nonzero coordinate
underflowing to zero. Distinct vertices must remain
distinct and each represented polygon must pass the caller's planar tolerance.
The target retains authored f64 values and arithmetic rather than rounded output
coordinates. The cage audit does not independently test global surface
intersections; the native publication checks remain required.
