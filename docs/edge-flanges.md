# Attached straight-edge flanges

`edge_flange` adds a rectangular mounting ear outside an existing body's outline.
It shares vertices and edges with the body, removes its attachment patch from the
incident side wall, and adds five faces. It uses no Boolean operation or appended
intersecting solid. Planning is CPU topology work; the configured executor constructs
the resulting recipe, and publication validates the complete candidate.

Read [the agent guide](agent-guide.md) before selecting entities. Discover the exact
request schemas with `describe_operation` for `edge_flange`. The direct operation
requires a support `face`, an `edge`, and `params`:

```json
{"kind":"edge_flange","parameters":{"face":9,"edge":19,"params":{"span":[1,3],"reach":2,"thickness":1}}}
```

Those IDs are illustrative and revision-scoped. Use named document selections or
count-checked program targets, as in the [runnable example](examples/edge-flanges.jsonl).
The selection wrapper applies to one support face and takes `edge_selection`, a
second named selection resolving to exactly one edge. The program edit takes an
`edge` target and scalar-valued `span`, `reach`, and `thickness` parameters. Resolve
both targets again on every regeneration.

`span` gives physical distances along the chosen edge **in the support face's outer
boundary winding**, regardless of the edge table's endpoint ordering. Require
`0 < start < end < edge length`. `reach` extends outward in the support plane;
`thickness` extends inward along the support normal. Both must be positive and
finite. For a box with dimensions `[8,6,4]`, the top front edge runs from
`[-4,-3,2]` to `[4,-3,2]`. A span `[1,3]`, reach `2`, and thickness `1` adds volume
`4`, extends the front bound from `-3` to `-5`, and keeps the top at `z=2`.

## Supported neighborhood and limits

The input must be validated, closed, consistently oriented, and correctly nested.
The selected edge must be on the support's outer boundary with exactly two incident
faces. Both faces must be ordinary planar polygons, with an outward orthogonal
side wall. The side wall must have one boundary; the rectangular attachment strip
must fit strictly inside it except along the selected edge. Other side boundaries
must remain farther away than the dimension-relative audit tolerance. A neighboring
step, cavity, bevel, hole or previous attachment can therefore make a particular
span unsupported.

The support may retain named holes, so disjoint pockets, through openings and path
or loop grooves can compose with attachments. The support shape remains unchanged:
the operation only inserts two boundary vertices and adds a separate coplanar flange
top. For several ears along one side, choose a remaining segment of the original
edge with a fresh semantic query and measure the next span from that segment's own
start. `edges.remaining` contains two edges and requires an additional spatial
selection when one edge is needed. Interior flange-top pockets and through openings
can subsequently provide mounting holes.

The source is limited to 4096 faces and 16384 triangles. The support boundary needs
room for two additional corners and the side for four, within the existing
64-corner boundary limit. Each operation adds eight vertices and five faces.
Candidate intersection validation and exact shell nesting certification reject both
crossing geometry and a remote shell wholly swallowed by the added volume.
Dimension-relative f32 placement and represented span/reach/thickness checks reject
unrepresentable small features at large coordinates. These are bounded rectangular
attachments; arbitrary-angle, curved or bent flanges require other operations.

## Attributes and named outputs

Original support and side corners, materials, shading, UV0, UV1 and colors are
retained. New corners interpolate each source face's own affine chart; nonaffine
UV/color charts on either edited face are rejected before publication. Other faces,
attributes and surviving edge policies remain unchanged. Both remaining pieces of
the original edge inherit its seam and crease settings.

Each of the five generated faces has a separate metric UV0 chart and, when the
support has UV1, a matching explicit UV1 chart. Generated faces use the support's
material and flat shading. RGBA repeats the support-edge samples across reach and
thickness. Generated edges are seams with crease `1`; retained attributes are never
averaged across incident charts.

| Role | Contents |
| --- | --- |
| `support` | Original support face with the split edge |
| `attachment` | Original side face with its attachment patch removed |
| `top`, `bottom` | One generated flange face each |
| `walls` | Three generated end/outer walls |
| `faces` | All seven edited/generated faces |
| `edges.root` | Shared coplanar support/flange-top edge |
| `edges.outer` | Outer edge of the flange top |
| `edges.remaining` | Two retained segments of the original edge |
| `vertices.flange` | Eight attachment vertices |

Document output prefixes qualify these names. Each edited or generated face records
its source face provenance. Failed selections, bounds, chart transfer, collisions,
precision audits or later commands leave the transaction unpublished; program
parameter failures preserve the previous definition, mesh and revision. Native
checkpoints, undo/redo, preview and request replay retain the operation's intent.
