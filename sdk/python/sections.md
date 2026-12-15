# Parallel section solids

`parallel_loft` compiles station/profile pairs into the existing
[`SolidProgram` native loft](solids.md). It returns an editable ordinary program;
use [`build` and `revise`](README.md) or `ProgramDocument` for persistence and
parameter edits. It does not sample or construct geometry in Python.

```python
from mesh import Parameter, RegularPolygon, parallel_loft

height = Parameter("height", 2, 1, 3)
radius = Parameter("radius", .7, .5, .9)
body = parallel_loft([
    (0, RegularPolygon(1, sides=6)),
    (height, RegularPolygon(radius, sides=6, center=(.2, 0))),
])
```

`RegularPolygon` starts with a vertex at local +u when `rotation_degrees=0`;
positive rotation turns toward +v. Use `rotation_degrees=30` for a six-sided
profile with an edge perpendicular to +u. Shapes can change size, center and
rotation between stations while retaining native loft correspondence rules.
`Circle`, `Rectangle`, `RoundedRectangle`, `Slot`, polygons and `Sketch` are
accepted; no handwritten trigonometry or face indices are needed.

`plane="xy"` uses local `(u,v)=(X,Y)` and stations along +Z.
`plane="xz"` uses `(X,Z)` and stations along **-Y**.
`plane="yz"` uses `(Y,Z)` and stations along +X. Stations are absolute signed
normal coordinates, not incremental distances. `origin=(u,v)` sets the shared
in-plane origin; both values can be Parameters or affine references. For example,
`plane="xz", origin=(x, z)` places station `h` at world `(x,-h,z)`.
A three-coordinate origin is intentionally rejected: independent height and
normal-origin parameters cannot be added by the native affine Scalar contract.
Use an authored affine reference for a station offset or the existing
`loft([(Sketch(...), Plane(...)), ...])` for explicit world origins.

Named holes remain native resources and semantic selections:

```python
from mesh import Rectangle, Sketch, parallel_loft

body = parallel_loft([
    (0, Sketch(Rectangle((3, 2)), {"bore": Rectangle((.5, .5))})),
    (1, Sketch(Rectangle((2, 1)), {"bore": Rectangle((.5, .5))})),
], plane="yz", name="housing", material=3)
```

Supply 2–32 sections (generators are consumed with this bound). Coordinate
parameters must use `Parameter` objects or their `.ref()` affine references so
their declarations are retained; raw reference mappings are not accepted for
stations or origins. Profiles must have matching loop structure and hole names in matching order.
Native loft bounds, topology and nonintersection guards still apply. The helper
does not resample incompatible sections or loosen native guards. Resources are
named `section_0`, `section_1`, and so on. Outputs remain
`housing.start_cap`, `housing.end_cap`, `housing.outer_walls` and
`housing.hole_walls.bore`; resolve them through count-checked targets rather than
numeric IDs. Further steps can be chained onto the returned `SolidProgram`.
