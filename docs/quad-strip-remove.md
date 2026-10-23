# Curved quad strip removal

`quad_strip_remove` removes one unnecessary closed support row from an authored
quad cage. Select the internal edge loop between two regular quad rows. The
operation merges each adjacent quad pair into one explicit-diagonal quad,
retains both outer rings, and retires the middle ring and its incident edges.
It supports curved eye or mouth inset rings when their local topology satisfies
these bounds; it does not infer which row is visually unnecessary.

Use `describe_operation` for direct and selection schemas, and `schema` for
program schemas before constructing a request. A direct operation has this shape:

```json
{"kind":"quad_strip_remove","parameters":{"edges":[101,102,103,104],"params":{"max_surface_error":0.01}}}
```

The IDs illustrate the schema only. Resolve current named edge outputs or a
count-checked program edge target, check its cardinality, and apply at that
revision. Do not store generated numeric IDs as modeling dependencies.

## Surface-error certificate

`max_surface_error` is a finite nonnegative distance in world units. A successful
edit certifies a conservative bound on the complete represented piecewise
triangular strip, in both directions. It does not estimate an analytic
Catmull–Clark limit surface or promise preservation of the subdivided shape.

For each quad pair, the algorithm constructs a common convex two-dimensional
domain from a strictly convex coordinate projection of the four retained outer
corners. Each removed middle vertex has a parameter given by its orthogonal
projection onto its replacement rail, strictly between that rail's endpoints.
The source triangles and each valid candidate replacement diagonal triangulate
that same domain. Their exact triangle overlay partitions the domain into convex
polygons. The difference between their three-dimensional maps is affine on each
polygon; its norm is therefore bounded by its values at polygon vertices.

Every projection parameter, clipping intersection, barycentric evaluation and
squared-distance comparison uses exact rational arithmetic from the represented
`f32` positions and the authored `f64` threshold. There is no finite sampling
policy or rounding allowance in this certificate. The smaller certified bound
among valid replacement diagonals is selected, with `zero_two` winning ties.
A common-domain correspondence covers both surfaces, so its maximum distance
bounds their bidirectional Hausdorff distance. The correspondence bound can be
larger than the actual closest-point distance, and may conservatively reject
an edit that another correspondence could permit.

A straight, coplanar support row can pass with zero error. A row raised by
0.25 above an otherwise planar retained strip requires at least 0.25. Curved or
warped explicit-diagonal quads use their declared source triangles throughout;
ordinary planar source quads use their validated triangulation.

## Topology, fields and limits

- Select exactly one simple closed internal loop of 4–64 distinct edges. Every
  selected edge must have exactly two incident faces, with one distinct regular
  quad per segment on each side. Source winding must be consistent.
- The two outer rings and middle ring must be disjoint and have equal counts.
  Rails must connect corresponding ring vertices. Transitioned rows, branches,
  holes, extraordinary middle vertices and attachments from middle vertices to
  faces outside the two rows reject. Outer vertices may remain attached to the
  surrounding sheet. Replacement rails must not already exist.
- Every output segment needs a strictly convex common coordinate projection;
  middle vertices must project strictly inside their replacement rails.
  Degenerate, collapsed, folded or intersecting output geometry rejects through
  the normal quad and mesh validation paths.
- Any seam or nonzero crease on a retired edge rejects. Both outer ring edge
  IDs, seam flags and crease values remain exact. Generated rails are uncreased
  and are not marked as seams.
- Material and shading must match across all retired edges. UV0, optional UV1
  and corner colors must agree exactly at shared retired-edge endpoints; optional
  channels must be present on both adjacent faces or absent on both. Surviving
  outer corner values are copied bit for bit from their respective parent
  faces, including discontinuities against the surrounding sheet. Removed
  middle-corner samples are retired: this is a geometry-error bound, not a bound
  on interpolation changes to interior UV/color fields. Unaffected faces and
  their fields remain exact.
- Source limits are 4,096 faces, 16,384 vertices, 16,384 derived triangles and
  32,768 edges. These are checked before source spatial validation. At most
  128 quads are replaced by 64 quads; no vertex is inserted or moved. Existing
  dimension-relative placement and final-feature precision audits still apply
  to both retained and retired position operands. No source budgets are relaxed.

Failures publish no partial mesh. Topology planning and exact error certification
run on the CPU. Geometry construction uses the configured recipe executor;
reference execution is explicitly CPU diagnostic execution.

## Named outputs

| Entity | Role | Meaning |
| --- | --- | --- |
| Face | `faces`, `strip` | Replacement quads, one per selected loop segment |
| Vertex | `boundary_a`, `boundary_b` | The two retained outer rings |
| Vertex | `boundary` | Both retained rings |
| Edge | `boundary_a`, `boundary_b` | Edges of the respective retained rings |
| Edge | `boundary` | Both retained ring edge sets |
| Edge | `rails` | New edges spanning between the retained rings |

Document edge and vertex roles use the `edges.` and `vertices.` prefixes.
The `a`/`b` labels follow a deterministic traversal of the current selected loop;
they do not imply anatomical inside/outside or a stable identity after
regeneration. Each new face records the two merged source faces as provenance.

For new support rows, see [internal offsets](internal-edge-offset.md) and
[faceted support loops](surface-support-loop.md). For ordinary coplanar polygon
merges, see [dissolve](dissolve.md). For changing one boundary's density while
retaining its opposite ring, see [quad boundary resampling](quad-resample-boundary.md).
