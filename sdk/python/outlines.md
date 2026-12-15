# Symmetric polygon outlines

Use `mesh_outline.mirrored_polygon` when a planar cross-section has two matching
sides: a doorway, pedestal, cast support, bracket or shield silhouette. Author one
ordered side and let the helper reflect it in reverse order. The result is the
existing [`Polygon`](profiles.md), usable as an outer sketch or a named hole with
[`SolidProgram`](solids.md). It does not create a separate document type.

`axis="u"` (the default) reflects about `u=0`, negating the first coordinate.
`axis="v"` reflects about `v=0`, negating the second. These are sketch coordinates;
use [`Plane`](solids.md) to orient the extrusion in world coordinates.

Start at one end of the half-outline and follow its boundary to the other. The
helper appends the reversed reflected chain and closes the loop. Each end connects
to its own reflection. For a doorway, those connections form the outer lintel and
the opening ceiling, so start and finish at the two lintel edges. Do not repeat the
first point at the end of the chain. Winding follows your chain order; no points
are reordered or automatically repaired.

This complete example builds the frame in explicit CPU reference mode, saves its
native editable program and verifies a fresh native reopen:

```python
from pathlib import Path
import tempfile
from mesh_author import build
from mesh_outline import mirrored_polygon
from mesh_solid import Parameter, Plane, Sketch, SolidProgram

outer = Parameter("outer_half_width", .90, .70, 1.50)
opening = Parameter("opening_half_width", .65, .30, 1.60)
outline = mirrored_polygon([
    (.75, 2.40), (outer, 2.25), (outer, 0),
    (opening, 0), (opening, 1.95), (.55, 2.05),
])
program = (SolidProgram().sketch("outline", Sketch(outline))
           .extrude("frame", "outline", .30, plane=Plane.xz((0, .15, 0))))
local = Path("artifacts/local")
local.mkdir(exist_ok=True)
out = Path(tempfile.mkdtemp(prefix="symmetric-frame-", dir=local))
report = build(program, binary="target/release/mesh-cli", out=out,
               reference=True, verify=True,
               checks={"components": 1, "boundary_loop_count": 0,
                       "volume": {"min": .49274, "max": .49276}})
print(out, report["paths"])
```

For a cast support, the right side can instead run from the bottom outer corner
to the top neck corner. Its reflected end connections form the bottom and top:

```python
from mesh_outline import mirrored_polygon
from mesh_solid import Parameter

base = Parameter("base_half_width", .34, .05, 2.)
neck = Parameter("neck_half_width", .12, .02, 1.)
support = mirrored_polygon([(base, 0), (base, .12), (neck, .48), (neck, .90)])
```

Numeric literals, `Parameter`, `Parameter.ref(scale=..., offset=...)` and native
affine Scalar mappings are accepted. Reflection negates the authored affine scale
and offset, retaining the same parameter declaration. The helper never evaluates
a parameter to decide topology or rounds source coordinates. Changing a width
therefore regenerates both sides through the ordinary native program; use the
same [parameter editing and reopening API](programs.md). Named extrusion roles,
including `frame.top`, `frame.bottom` and wall roles, come from the existing
native extrusion.

An endpoint exactly on the reflection axis, expressed as a **literal zero**, is
emitted once. Other points are retained, including interior axis points and a
parameter whose current value happens to be zero. This keeps topology independent
of the current parameter values. A resulting crossing, overlap or collapsed edge
is rejected by the native kernel. Use literal zero when an endpoint must always
stay on the axis.

The expanded polygon must contain 3–64 points, matching the native profile
budget. The helper rejects malformed coordinates, nonfinite literals and an
unknown axis before any CLI mutation. As with indexed surfaces, integer Scalars
must be exactly representable as f64 and `Parameter` declarations must have finite
values within their authored bounds. Native geometry, precision, attribute and
resource guards still run on build and parameter updates. It does not union
parts, infer a staircase, cut an opening or switch to precise modeling.

Run the focused check from the workspace root:

```sh
python3 scripts/test_mesh_outline.py
```

It uses the existing release CLI with explicit CPU reference execution and writes
evidence to a fresh directory under `artifacts/local/`. It checks affine source
retention, axis endpoints, resource bounds, analytic doorway volume, parameter
regeneration, atomic rejection and native reopening. It does not measure modeling
time or establish a GPU result.
