# Editable indexed polygon surfaces

`indexed_surface` appends an ordinary polygon surface from an authored position
table and polygon loops. A face index refers to the position table in this
operation, starting at zero. Disconnected or open components are allowed when
they satisfy the ordinary mesh and spatial validation. Positions and faces
append to the existing source. Authored vertex order, face winding, material
and optional groups are retained.

A direct operation with a single triangular face looks like this:

```json
{"kind":"indexed_surface","parameters":{"params":{"positions":[[0,0,0],[1,0,0],[0,1,0]],"faces":[[0,1,2]],"face_groups":{"panel":[0]},"vertex_groups":{"anchor":[0]},"coordinate_bound":2,"max_rounding_error":0.000001,"material":0}}}
```

A construction program uses `{"kind":"indexed_surface","params":{...}}`.
Coordinates and both precision bounds can be native Scalars. Changing a named
dimension regenerates the authored topology under the same kernel checks.
Numeric entity IDs can change. Resolve the step's named output for later edits.
A step named `sheet` exposes `sheet.faces`, `sheet.surface`, `sheet.vertices.points`,
and authored groups such as `sheet.group_panel` and `sheet.vertices.group_anchor`.
Discover the current schemas through `describe_operation`.

The operation accepts 3–16,384 positions, 1–16,384 faces, 3–64 distinct local
indices per face, and at most 65,536 face corners. Every position must be used.
Face and vertex groups accept up to 64 names each and 65,536 memberships combined.
Coordinates are authored in f64, checked against the explicit coordinate and
conversion-error bounds, then represented in f32. Each polygon has a single
boundary and must pass ordinary triangulation, planarity, manifold and spatial
checks. Supply explicit triangles and a chosen diagonal for warped side strips.
The aggregate document, triangle, native file and request limits also apply.

[Python builders and ring orientation](../sdk/python/indexed.md) ·
[Program actions and native edits](parameterized-modeling.md)
