# Editable rectilinear cell solids

`mesh_cells.cell_solid(x, y, z, cells, *, coordinate_bound=1e6,
max_rounding_error=1e-5, material=0)` returns a native
[indexed surface action](indexed.md) for `Program.add`. The three axis sequences
are shared world-coordinate planes. Each occupied `(i,j,k)` spans
`[x[i],x[i+1]] × [y[j],y[j+1]] × [z[k],z[k+1]]`. There is no transform,
rotation, automatic spacing, coordinate rounding or epsilon welding.

```python
from mesh_cells import cell_solid
from mesh_program import Parameter, Program
from mesh_author import build, revise

height = Parameter("height", 1, .5, 2)
program = Program().add("body", cell_solid(
    [0, 1, 2], [0, 1], [0, height], [(0, 0, 0), (1, 0, 0)]))
options = dict(binary="target/release/mesh-cli", reference=True, verify=True,
               checks={"components": 1, "boundary_loop_count": 0,
                       "volume": {"outward": True}})
first = build(program, out="artifacts/local/cells-first", **options)
raised = revise(first["paths"]["native"], {"height": 1.5},
                out="artifacts/local/cells-raised", **options)
```

Run from the workspace root with `PYTHONPATH=sdk/python`, a current CLI, and fresh
output directories. This selects the reference CPU executor. `verify=True`
independently reopens native history and compares exported OBJ bytes. The native
ordinary program evaluates preserved Scalar coordinates in f64 and applies its
checked f32 conversion; Python does not calculate replacement coordinates.

Plane entries accept finite literals, `Parameter` objects and their native affine
`.ref(scale=..., offset=...)` references. Each adjacent pair must stay strictly
ascending over the entire declared parameter bounds. Independent planes require
strictly separated value intervals. Affine interval endpoints use the authored
binary64 multiply then add arithmetic.

A moving fixed-thickness plate can share one control across both planes:

```python
bottom = Parameter("plate_bottom", .35, .2, .8)
plate = Program().add("plate", cell_solid(
    [0, 1], [0, 2], [bottom, bottom.ref(offset=.025)], [(0, 0, 0)]))
```

Here both Z planes move when `plate_bottom` changes; the upper expression retains
its authored `.025` offset in the native program. `Parameter` alone is treated as
scale 1 and offset 0 for the order proof. The correlated proof requires the very
same `Parameter` object, identical scales (including their zero sign), and strictly
ascending offsets. Separately created declarations do not qualify, even with the
same name and bounds. Different scales still require independent interval separation.

The correlated proof accounts for rounding: native evaluation first rounds the
shared multiplication, then rounds each offset addition. The exact offset gap
must exceed one binary64 ulp at the largest absolute rounded endpoint output of
either plane. This bounds the sum of both additions' rounding errors throughout
the full declared domain. Endpoint ordering alone is insufficient: tiny offsets
at large magnitudes can collapse to equal represented coordinates, including at
interior parameter values. The sufficient proof conservatively rejects gaps that
do not exceed this bound. It does not rewrite, fuse or pre-evaluate the native
expressions. Negative common scales are supported; zero offset gaps and reversed
planes reject.

Raw Scalar reference mappings lack local bound declarations and are rejected for
planes. Narrow the declared domain or use explicit bounded Parameter references;
do not weaken coordinate or rounding guards. Native geometry, checked ordinary
f32 conversion and precision validation still run on every build, edit and replay;
a binary64 order proof alone does not establish a valid final solid.

Only faces without an occupied six-neighbor are emitted. Every face is an outward
quad. Vertices share exact integer grid corners; unused interior grid corners are
omitted. Cells and vertices sort lexicographically, and faces visit each sorted
cell in `x_min`, `x_max`, `y_min`, `y_max`, `z_min`, `z_max` order. These six
nonempty face groups publish stable semantic roles such as `body.group_x_max`.
Use [count-checked targets](programs.md), resolving revision-scoped IDs anew.
Coplanar adjacent quads stay separate logical faces; cavities receive inward-facing
walls relative to the cavity, outward relative to occupied material.

Separate components are allowed. Edge-only and vertex-only contacts are emitted
with shared grid vertices, without splitting or repair; native manifold validation
rejects these pinch cases. This helper does not claim every occupied cell set is a
valid solid. Native self-intersection, manifoldness and precision rules remain
authoritative.

Plane inputs must be sized sequences. Cells accept sized sequences, sets or
frozensets; inputs are snapshotted. Each axis has 2–16,385 planes;
there are 1–16,384 distinct occupied cells with three non-boolean integer indices
inside the grid. Sparse grids allocate by occupied cells and exposed boundary,
never the grid volume. Topology budgets are checked before position/face arrays
are allocated: at most 16,384 vertices, 16,384 exposed quads and 65,536 corners.
The [indexed action](indexed.md) guards, material bounds and transport request limit
also apply. No generated mesh IDs or candidate-specific recipe data are involved.
