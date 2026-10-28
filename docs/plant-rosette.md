# Connected plant rosettes and grass tufts

`plant_rosette` appends one connected open triangulated disk: a small polygonal
base with several pointed blades. Every blade shares two actual boundary edges
with the base. This is a connected sheet, without thickness, internal cards,
coincident overlapping roots, or a claim of a closed plant solid. Existing source
geometry and attributes are preserved. Discover the current exact request with
`describe_operation` before submitting it.

`origin` is the base center, and `base_radius` defines root endpoints on a
horizontal circle. Each `RosetteBlade` has its own `angle` and `spread`; both are
radians, and spread is an angular **half-width**. The blade root is the chord
between angle-minus-spread and angle-plus-spread, split at its midpoint.
The base fan joins those roots and the intervening gaps. Root sectors must be
strictly separated after sorting angles around the circle. Each uncovered angular
gap between roots must be less than pi so the central fan retains positive area
and orientation. Authored blade order still controls numbered output roles.

For normalized blade station `t`, the centerline is at radial distance
`base_radius*cos(spread) + lean*t + curl*t*t` and height `height*t` above the
base. Lean and height must be positive, and `lean+2*curl` must remain positive.
Positive curl increases outward lean near the tip; negative curl reduces it.
The root's full width is `2*base_radius*sin(spread)`. Width interpolates linearly
from that value to the authored `width` at t=0.5, then to a pointed tip at t=1.
`camber*sin(pi*t)` offsets the middle ridge in the local blade normal direction.
The transverse axis rotates right-handed about the sampled centerline tangent
by `twist*t`. Camber magnitude is bounded by half the middle width, and twist
magnitude by pi/3. These are sampled sheet controls, not botanical growth rules.

Use tall blades with small width and lean for a grass tuft, and shorter blades
with larger width and lean for a broad rosette. Both use the same constructor.
`segments` is explicitly even, from 2 through 32, so the middle-width station is
always present. There are 2 through 16 blades. For B blades and S segments, new
vertex count is `1+B*(3*S+1)` and triangle count is `B*(4*S+1)`; the connected
open disk has `B*(2*S+1)` boundary edges. The maximum is 1553 vertices and 2064
triangles. All polygons are triangles; no corner or warped-face guard is waived.

Authored f64 positions are retained through planning. Finite controls, positive
dimensions, separated roots, positive local triangle orientation, distinct f32
positions and retained authored-to-represented orientation are required.
Authored-f64 and represented-mesh intersection audits both run. A width, twist,
camber or placement edit can reject; the planner does not snap coordinates,
change controls, or relax existing guards to obtain a result. No source content
is published on failure.

Face roles are `faces`, `base`, `blades`, `blade_0` through the authored blade
count minus one, and `tips` (two terminal triangles per blade). The `attachments`
edge role contains two shared root edges per blade. Those edges have UV seam
flags because the base uses local planar physical UV0 and each blade uses U=0,
0.5,1 across its width and V=t along its length. The `tips` vertex role contains
one point per blade. Every generated face receives the authored material.
Use regenerated named roles and count checks, rather than retaining numeric IDs.

Focused CPU tests cover disk topology, shared root incidence, authored tip
positions, rotation, grass/broad parameter changes, source preservation and
rejections. `scripts/plant_rosette_checks.py` independently checks authored
station positions, base area, topology, attachment counts and UV0 with engine-free
negative calibrations. GPU claims require separate actual-adapter execution.
