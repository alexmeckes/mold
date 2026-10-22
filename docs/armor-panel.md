# Editable two-piece armor panel

The [program fixture](../artifacts/topology-editing/program.json) combines polygon
triangulation, triangle-pair quad conversion, vertex slide, edge rip and vertex rip
with individual inset and extrusion. It constructs four raised panels on two
separated plate sections. This is an open surface model; the central opening is a
channel reaching the outer boundary, and the underside is not capped.

The program starts with a `4 x 3` plane and a conforming `2 x 2` grid. It publishes
the grid's existing triangles, then joins the four explicitly named diagonal edges
back into quads that retain those diagonals. Two count-checked vertex targets slide
the outer top corners toward their middle neighbor by the shared `factor` parameter.

A top-center edge rip opens the upper end of the central channel by `top_gap`,
keeping its interior tip shared. A second vertex rip duplicates the center and
bottom-center vertices toward the left two-face fan by `bottom_gap`. Duplicating the
center is necessary to finish the separation into two connected plate sections;
ripping only the bottom boundary corner would leave a disconnected center fan.
Every rip names a separate count-checked side-face target.

The moved quads still carry their original authored corner fields and explicit
diagonals. Before converting them back to ordinary planar polygons, the program
**intentionally reauthors UV0 and UV1 from the current planar positions**. After authoring corner colors, it
clears their stored diagonals. This removes the previous diagonal-dependent interior
field by an explicit authoring step. Setting or clearing a diagonal retains exact
corner arrays, but does not promise unchanged interior interpolation. The program
insets every panel independently and extrudes the four named
caps by `height`, preserving the central channel and outer boundary.

All dependencies use semantic, count-checked targets or earlier named output roles;
no generated entity IDs are stored in the program. Parameters are `factor`,
`top_gap`, `bottom_gap`, `inset` and `height`. The reproducible verifier exercises
the default and regenerated forms, private preview/commit, exact replay,
geometry-triggered parameter rejection, undo/redo, native save/load and continued
parameter editing. Actual GPU execution must match the reference mesh exactly.
Native continuation compares the complete attributed oriented polygon/edge graph
while allowing allocator IDs to differ.

## Independent expectations

After the two rips, let `f = factor`, `t = top_gap` and `b = bottom_gap`. The sum of
projected face areas is:

```text
A = 12 - 3f - 0.75t - 2.25b
```

The extra center displacement in the second rip affects both left panels, which
accounts for the coefficient `2.25`. With defaults `f=0.25`, `t=b=0.125`, the area
is `10.875`. With regenerated values `f=0.375`, `t=0.25`, `b=0.1875`, it is
`10.265625`.

Before finishing, the expected mesh has 12 vertices, 14 edges and 4 faces. After
inset `0.125` and extrusion at scale one, it has 44 vertices, 78 edges and 36 faces.
Both forms have two connected components, twelve boundary edges and Euler
characteristic two. Projected winding stays positive, the shared interior edge
orientations oppose each other, sample rays through the central channel miss every
projected face, and points inside both plate sections remain covered.

The area of each inset cap is derived independently from its convex polygon's
perimeter and interior angles using the miter-offset formula:

```text
cap_area = source_area - perimeter*d + d² * sum(cot(interior_angle/2))
cap_perimeter = perimeter - 2d * sum(cot(interior_angle/2))
finished_surface_area = A + height * sum(cap_perimeter)
```

The checks use polygon cross products and these analytic formulas rather than the
kernel's triangulation or construction planner. Final cap heights, cap material,
UV1/color coverage, whole-mesh intersection rejection and full GPU/reference mesh
equality are also checked. These are bounded correctness checks, with no timing or
performance inference.

## Reproduce

From the workspace root, build the pinned locked release and choose a new output
directory under ignored `artifacts/local/`:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 artifacts/topology-editing/verify.py --out artifacts/local/armor-panel-check
```

The standard-library-only driver refuses any existing output directory. It records
binary, program and driver hashes; actual executor/adapter details; complete JSONL
requests and responses; default and regenerated meshes; native checkpoints; an OBJ of the unfinished plates;
and, on the actual GPU path, GLB and a standalone viewer. Its `report.json` records
failures as well as successful checks. Preserve earlier evidence and select a fresh
path for every run.

The focused Rust integration checks are:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo test --locked --release -p mesh-cli --test armor_panel -- --nocapture
```

See [face conversion](face-conversion.md), [vertex slide](vertex-slide.md),
[local rip](rip.md), [individual faces](individual-faces.md), and the
[agent guide](agent-guide.md) for the operation bounds and transaction contracts.
