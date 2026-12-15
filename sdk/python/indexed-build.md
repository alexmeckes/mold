# Build a checked indexed solid

Call `build_indexed_solid` with XYZ positions in metres and ordered, outward-facing polygon loops of zero-based indices. Coordinates are literals. The returned report includes topology and full panel checks, the published OBJ from a fresh native process, and file hashes. Its editable native program retains a single indexed step named `body`. A group name can identify a set of positions in later edits.

```python
from mesh import build_indexed_solid
positions = [[0,0,0], [1,0,0], [0,1,0], [0,0,1]]
faces = [[0,2,1], [0,1,3], [1,2,3], [2,0,3]]
part = build_indexed_solid(positions, faces, vertex_groups={"peak":[3]},
                           tolerance=1e-6, max_triangles=4, binary="./mesh-cli",
                           out="original", reference=True)
```

One drawing supplies both the construction and the geometric expectations. The checker independently reads the delivered geometry. To check against a separately authored cage or to retain parameter bindings in the source, use `build(Program().add("body", indexed_surface(...)), ..., **cage_policy(...))`. [Cage policy](cage-policy.md)

## Height grids on explicit XY stations

Use `height_grid_solid(x, y, heights, *, bottom, diagonal="planar", ...)` for a solid with one flat bottom and a sampled upper surface. XY stations are strictly increasing literal coordinates, with 2–33 stations per axis. Each row of `heights` belongs to a Y station and contains one absolute Z per X station. Heights may also be declared native `Parameter` objects or affine references whose ranges stay above the bottom.

```python
from mesh import build_indexed_solid, height_grid_solid
grid = height_grid_solid([0, .2, .7], [0, .5],
                         [[.1, .2, .4], [.2, .3, .5]], bottom=0)
result = build_indexed_solid(**grid["params"], tolerance=1e-6, max_triangles=100,
                             binary="./mesh-cli", out="original", reference=True)
```

The `top` and `bottom` vertex groups distinguish samples sharing the same XY coordinates. Face groups are `top`, `bottom` and `walls`. Planar mode keeps one quad per upper cell. Choose `southwest_northeast` or `southeast_northwest` to triangulate warped cells along an explicit diagonal. The native indexing limits and precision checks still apply. Full panel verification has smaller [cage budgets](cage-policy.md).

## Transform a counted region

After building, use [`transform_indexed_region`](indexed.md#transform-a-retained-region)
to translate, rotate, scale or shear a named group and/or exact original-coordinate
selection. A finite 3x4 matrix supplies destination XYZ rows, evaluated against the
frozen original coordinates. The same full-cage checks and saved target rules as
counted moves apply; a transform must preserve valid planar polygon faces.
See the [pivot example and CLI](README.md#move-a-retained-indexed-cage-region).
