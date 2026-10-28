# Joined walls and openings

`wall_path` appends one bounded level wall graph to the source mesh. Its nodes
are authored XY coordinates; directed segments address node indices. Thickness,
base elevation and top elevation apply to the whole graph. Coordinates and
opening arithmetic remain f64 until the explicit represented f32 boundary.

The initial contract supports orthogonal segments, butt ends, square joined
corners, consistently directed closed loops (including concave L footprints),
and explicit degree-three T nodes. Split each intersecting segment at its shared
node. Unsplit crossings, nearby nonincident segments, overlapping collinear
branches, unused nodes, zero length segments and branches of degree above three
reject. Every segment must be longer than the wall thickness. Bounds are 16
nodes, 24 segments, 16 openings, 200,000 prospective grid cells and 50,000 new
boundary faces. This is an architectural wall graph constructor, not a general
planar Boolean or arbitrary-angle offset API.

Each opening addresses a semantic segment index. `position` is tagged `kind:
"fraction"` or `kind: "distance"` with a `value`; it locates the opening center
along the directed segment. `width` measures along that segment, `sill` measures
above the wall base, and `height` measures vertically. Sill zero creates a door.
Openings pass through the full thickness and retain jambs, headers and (for
windows) sills. They must clear both segment endpoints by half the thickness,
leave positive lintel height and remain separated from other openings.

Openings are constructor controls: editing the wall recipe regenerates them in
the same operation. Fraction positions follow changed segment lengths; distance
positions preserve authored physical offsets. Width, sill and height preserve
their authored dimensions. No generated face IDs identify the opening, and no
approximate generic Boolean is involved.

The result is a welded oriented closed boundary with no coincident internal
faces. Orthogonal coordinate cells subdivide exposed walls and top surfaces;
there can be more faces than visually apparent panels. Source geometry and its
attributes are preserved. New faces use the authored material, with physical
coordinate UV0 projection on their face plane. Topology, coordinate collapse or
resource failures reject the plan without modifying the source.

Named face roles are `faces`, `inside`, `outside`, `left`, `right`, `top`,
`bottom`, `ends`, `reveals`, `jambs`, `sills`, `headers` and `opening_N` (zero-based
authored opening index). `opening_N` contains its reveal surfaces. On consistently
directed closed loops, inside/outside account for the loop winding. On open and
branched graphs, inside/outside mean directed left/right. `left` and `right`
always use segment direction. At a square joined corner the first incident
segment that supports that plane supplies its side classification. Roles can be
empty (for example, a closed loop has no ends and a door has no sill).

Planning and independent analytic volume tests run on the CPU. Publication uses
the configured recipe executor; those CPU tests alone do not establish GPU
execution or cross-backend agreement. Optimization remains paused.
