# Sampled surfaces and authored rows

`mesh_surface` provides two standard-library constructors returning ordinary
[`IndexedMesh`](polygons.md) values. Use a point callback for a regular parameter
grid, or authored rows for explicit profile correspondence and end poles. Both
produce triangles, so a curved or warped sampled cell has an explicit physical
diagonal. Native [`PolygonDocument`](polygons.md) import validates the resulting
geometry. These are sampled meshes, without analytic continuity claims.

Run from the workspace root with `PYTHONPATH=sdk/python` and an existing
`target/release/mesh-cli`. This complete example creates a fresh native model,
independently reopens it, and exports its geometry using explicit CPU reference
execution. No Rust build occurs in Python.

```python
from pathlib import Path
import tempfile
from mesh_kernel import Client
from mesh_polygon import PolygonDocument
from mesh_surface import sampled_surface

Path("artifacts/local").mkdir(parents=True, exist_ok=True)
out = Path(tempfile.mkdtemp(prefix="sampled-surface-", dir="artifacts/local"))
source = sampled_surface(lambda u, v: (u, v, 0.2 * u * v),
                         u_count=5, v_count=4)
with Client("target/release/mesh-cli", reference=True) as client:
    doc = PolygonDocument(client)
    doc.build(source)
    doc.save(out / "surface.mesh")
    expected = doc.inspect()["mesh"]
with Client("target/release/mesh-cli", reference=True) as client:
    doc = PolygonDocument(client)
    doc.load(out / "surface.mesh")
    assert doc.inspect()["mesh"] == expected
    doc.export_obj(out / "surface.obj")
    doc.export_glb(out / "surface.glb")
print(out)
```

`PolygonDocument.build` replaces the ordinary document. Use a fresh session when
creating a source, and subsequent native edits for changes to the existing model.
Saving persists the geometry and native history; callbacks and Python files are
not required to reopen it. This facade does not enter a precise or asset session.
Omit `reference=True` to request GPU execution, which never falls back to CPU.

## Two constructors

```python
sampled_surface(point, *, u_count, v_count,
                u_range=(0, 1), v_range=(0, 1),
                wrap_u=False, wrap_v=False, flip=False)

profile_surface(rows, *, wrap_u=False, wrap_v=False, flip=False)
```

`point(u, v)` returns an XYZ sequence of three finite Python `int`/`float` values.
The callback is invoked once per sample, with u varying fastest. Both domains
require finite increasing endpoints and a finite positive span. An open domain
includes both endpoints at `lo + (hi-lo)*(i/(count-1))`; both endpoint samples retain exactly
the authored endpoints. A periodic domain samples
`lo + (hi-lo)*(i/count)`, preserving the first endpoint and omitting the upper endpoint. Counts must be Python integers,
with at least two samples in an open dimension and three in a periodic dimension.
Booleans are not counts or coordinates. The wrap and flip options require booleans.

`rows[v][u]` contains authored XYZ points. All regular rows have the same number of
points; no correspondence matching, reversal or resampling occurs. `rows`, each
row and each XYZ point must be sized sequences, such as lists or tuples. Iterators
and generators reject, allowing counts to be checked before reading coordinates.
An open row sequence requires at least two rows, and a periodic one requires at
least three. Row width requires two points when open in u, or three when periodic.
Inputs are snapshotted; subsequent list edits do not change the result.

A single XYZ point in the first or last row explicitly declares an end pole. One
or both end rows can be poles; at least one regular row is required. Pole rows
are allowed only when v is open. Each uses exactly one vertex and a triangle fan
to its neighboring row. With open u the fan has two boundary spokes; with periodic
u it closes around the pole. A pole is never inferred from repeated coordinates.

```python
from mesh_surface import profile_surface

source = profile_surface([
    [(0, 0, -1)],
    [(1, 0, 0), (0, 1, 0), (-1, 0, 0), (0, -1, 0)],
    [(0, 0, 1)],
], wrap_u=True)
assert len(source.points) == 6
assert len(source.faces) == 8
```

This is a closed, outward-oriented sampled surface. A regular callback grid with
an entire row of coincident pole points retains those distinct vertices; native
validation will reject its degenerate triangles. Declare a single-vertex row
instead when authoring a pole.

## Winding, diagonal and seams

Points are flattened in row order. For adjacent regular rows, define
`a=(v,u)`, `b=(v,u+1)`, `c=(v+1,u+1)`, `d=(v+1,u)`. Every cell emits
`(a,b,c)` and `(a,c,d)`, using diagonal a–c. The default orientation follows
`du × dv` for a regular parameterization. A lower pole emits `(pole,c,d)`;
an upper pole emits `(a,b,pole)`. `flip=True` reverses every triangle's winding,
including fans, while preserving positions and the diagonal. Degenerate or
self-intersecting parameterizations are not repaired.

`wrap_u` connects each last column to column zero. `wrap_v` connects the last row
to row zero. Both can be enabled together. A seam shares existing vertex indices;
there are no extra seam vertices, endpoint welds or generated caps. For authored
rows, omit duplicate closing points and duplicate closing rows. The caller owns
periodic correspondence and shape quality at the seam. For example:

```python
import math
from mesh_surface import sampled_surface

source = sampled_surface(
    lambda u, v: (math.cos(u), math.sin(u), v),
    u_count=12, v_count=3, u_range=(0, math.tau), wrap_u=True)
assert len(source.points) == 36
assert len(source.faces) == 48
```

This wraps in u and leaves the two v boundaries open. Its default normals point
outward. The constructor returns plain geometry suitable for further point/face
composition with `IndexedMesh`, or direct native import. It supplies no UVs,
materials, smoothing groups or persistent output roles; the native importer uses
the same default zero UVs, material 0 and flat shading as other indexed input.
Input indices are local array addresses, not native entity IDs. After publication,
use count-checked semantic selections for native edits.

## Bounds and rejection

Both constructors check the 100,000 point and 100,000 triangle native item limits
before calling the callback or reading authored coordinates or allocating geometry
arrays. Dimension and row lengths are inspected first; counts over 100,000 reject
immediately. For regular width m and n rows, with P single-vertex pole rows:

- Points: `(n-P)*m + P`.
- u segments U: `m` when periodic, otherwise `m-1`.
- v segments V: `n` when periodic, otherwise `n-1`.
- Triangles: `U*(2*V-P)`.

These are fixed sample counts. The constructors never lower resolution to fit a
budget. Nonfinite numbers, malformed row widths and invalid pole locations reject
in Python. Geometry is still unvalidated until native import: intersections,
zero-area triangles, coincident vertices, topology and ordinary f32 conversion
remain the native kernel's responsibility. Native rejection preserves the existing
document. Authored coordinates are serialized without intermediate f32 rounding;
`PolygonDocument.build` defaults to `coordinate_bound=1e6` and
`max_rounding_error=1e-5`. Choose bounds explicitly when needed; a rejection never
loosens them automatically.

The underlying OBJ transport also enforces 200,000 records, 16 MiB input and
1 MiB per line, plus native geometry limits. `build` uses `repair="reject"` and
`triangulate=False`: these faces are already explicit triangles. No epsilon weld,
exact-coordinate weld, topology shortcut or automatic repair is requested.
Follow the [client recovery contract](README.md) if delivery times out; mutations
are never retried automatically.

Run the focused checks from the workspace root:

```sh
python3 scripts/test_mesh_surface.py
```

They use an existing CLI with explicit reference execution for an open patch,
each periodic direction, a doubly periodic surface and pole fans. They check
winding, boundaries, strict native rejection, independent native reopening and
existing indexed quad/local-edit behavior. They do not build Rust or validate GPU
execution.
