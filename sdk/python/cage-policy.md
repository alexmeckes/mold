# Independent closed-cage policy

`cage_policy(vertices, faces, *, tolerance, max_triangles)` returns `checks` and
`export_checks` keyword arguments for ordinary [construction](programs.md),
[parameter edits](programs.md) and [guarded source edits](source-edit.md).
Author the target independently from the inspected or exported result; regenerate
it from requested dimensions for an edit. Coordinates and `tolerance` are metres.

```python
from mesh import Program, build, indexed_surface, cage_policy

vertices = [[0,0,0], [1,0,0], [0,1,0], [0,0,1]]
faces = [[0,2,1], [0,1,3], [1,2,3], [2,0,3]]
program = Program().add("cage", indexed_surface(vertices, faces))
policy = cage_policy(vertices, faces, tolerance=1e-6, max_triangles=100)
report = build(program, binary="target/release/mesh-cli", reference=True,
               out="artifacts/local/my-cage", verify=True, **policy)
```

The helper requires one closed, edge-connected, consistently oriented indexed
polygonal cage with positive exact signed volume. Every edge must have exactly
two opposite uses, and every vertex link must be one simple cycle. Genus is
unrestricted; Euler characteristic is derived from the authored topology. Faces
must be simple, have no collinear corners, and be planar within the explicit
`tolerance`, using the existing [panel guards](panel-check.md). No coordinates
are rounded, reordered, welded or repaired. Returned targets copy caller inputs.

Inputs allow 4–256 vertices, 4–256 faces, 3–64 corners per face and at most 1024
total corners. Indices must be distinct in-range integers within each face; unused
vertices and identical coordinates at distinct vertices reject. Coordinates and
tolerance must be finite, losslessly representable f64 values with magnitude at
most `1e30`; tolerance must be nonnegative. `max_triangles` is a nonnegative signed
64-bit integer and must admit the target's required triangulation. The independent
export auditor also caps actual triangles at 2048, even if the caller's cap is
larger (for example 4000).

Native checks require one component, no boundary loops, the derived Euler
characteristic, authored coordinate bounds within tolerance, the caller's triangle
cap and a nonempty closed mesh with positive signed volume. The independent OBJ
panel audit checks a bijection to authored vertices and complete oriented
triangulation of every authored face. It accepts either valid polygon diagonal;
it does not infer target vertices or faces from native output. There is no volume
error interval: positive volume is an orientation guard, while panel correspondence
checks the authored surface.

This helper and the OBJ panel audit do **not** test global intersections or contacts
between distinct faces. They do not certify that a topological cage is an embedded
solid. Ordinary native construction and publication retain their geometry
validation; a policy accepted in Python may still reject natively. Tolerance applies
to planarity, bounds and export vertex correspondence, and cannot waive edge,
vertex-link, orientation, simplicity or resource requirements. Source formula,
analytic limit-surface, continuous clearance and arbitrary warped-polygon guarantees
are outside this policy.
