# Footprint-driven building roofs

`building_roof` appends one closed, oriented roof solid, preserving existing
geometry and attributes. Discover its exact typed request with
`describe_operation` before constructing requests. Geometry uses XY plan
coordinates and Z elevation. This is a bounded constructor; it does not infer roof
layouts from arbitrary polygons or join arbitrary existing roof meshes.

`BuildingRoofParams` retains f64 footprint coordinates, elevation, pitch,
overhang and thickness through planning. `pitch` is positive rise per horizontal
unit. `eave_height` is the upper skin elevation at a low eave; `thickness` is a
positive **vertical** separation between matching upper and lower skins, not a
normal shell thickness. Generated positions must remain valid after f32
representation. Collapsed edges, lost thickness, overflow or invalid represented
faces reject the entire operation. Source geometry is neither rounded nor moved.

## Rectangles

`footprint.kind: "rectangle"` takes `min: [x,y]` and positive `size: [x,y]`.
The constructor supports three `style` values:

- `shed`: height rises in positive Y by `pitch * expanded_depth`.
- `gable`: the ridge runs along X, halfway across the expanded Y depth.
- `hip`: height is pitch times the minimum distance to the four expanded edges.
  Equal width and depth produce a pyramid. Unequal dimensions orient the ridge
  along the longer dimension.

`overhang` expands every exterior boundary by that horizontal distance. The
upper low-eave height remains `eave_height`; expanding the span therefore raises
ridges. For a rectangle with expanded width W and depth D, projected roof area is
W D, enclosed volume is W D times vertical thickness, and the gable rise is
pitch D / 2. Hip rise is pitch min(W,D) / 2. A shed has its high boundary at
`eave_height + pitch D`.

## Explicit perpendicular joined wings

`footprint.kind: "joined_wings"` describes a main rectangle
`[0,main_length] × [0,main_depth]` and a perpendicular wing
`[0,wing_width] × [0,wing_length]`, translated by `min`.
All dimensions are positive, `main_length > wing_width`, and
`wing_length > main_depth`. Only `gable` style is supported for this footprint.
Both wings share the authored eave elevation and pitch. This explicit union has
one genuine L notch; mirrored, rotated and offset junctions require separate
construction or placement.

In the overlap, the upper skin is the maximum of the two transverse gable
heights. Outside the overlap it follows the corresponding wing. A common planar
arrangement splits every slope change, ridge and valley before solid
construction. Shared boundary vertices and matching edge subdivisions produce
one coherent upper skin, one matching lower skin and exterior fascia only.
There are no overlapping independent wing solids or interior closing walls.
A valley is a real concave crease of this upper skin.

Overhang offsets the L boundary: expanded dimensions are each original dimension
plus twice the overhang, and the common origin moves by `[-overhang,-overhang]`.
The inner notch consequently contracts. For expanded dimensions W, D, B and L,
projected roof area is W D + B (L-D). Enclosed volume is this area times vertical
thickness, independently of pitch. The maximum rise is
`pitch * max(D,B) / 2`.

## Outputs, limits and execution

Face roles are `faces`, `roof`, `underside` and `fascia`. Edge roles are `ridges`,
`valleys` and `eaves`; empty roles are valid, for example shed ridges and
rectangular valleys. Roles may contain multiple collinear edges because every
arrangement intersection is retained. Use named/count-checked targets rather
than generated entity IDs. Eaves address the complete upper-skin perimeter,
including high shed edges and gable-end slopes.

New faces use the requested material and planar XY UV0 coordinates. Existing source
attributes remain unchanged. No source faces are consumed and no face provenance
is invented. The fixed arrangement uses at most six splitting lines and three
initial rectangles, so complexity does not depend on authored dimensional scale.
Topology intersections, point identities, positive areas and collinearity use
exact rational arithmetic over the derived f64 controls. Positive slivers are
retained and reject if they collapse at represented precision. Ridge and valley
roles use exact analytic slope labels rather than a dihedral-angle threshold. These are finite polyhedral roofs,
not curved roof surfaces or a general straight-skeleton implementation.

Planning runs on the CPU. Construction uses the standard explicit recipe plan on
the configured executor, followed by publication validation. CPU tests or recipe
agreement alone do not establish GPU execution or performance.
