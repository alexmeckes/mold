# Curve-guided sculpting

`curve_sculpt` evaluates one authored brush field along a
[surface corridor](surface-trace.md). Its path uses the same triangle routes and
barycentric endpoint anchors, including curved, open and closed paths. The
operation edits positions only; it neither inserts topology nor changes UVs,
colors, materials, edge metadata or entity IDs.

The primary target is a selected triangle-face set. Editable vertices are the
union of its corners. `pins` is a separate selected vertex target; `masks` are
disjoint selected vertex groups with editable weights in `[0,1]`. Unspecified
vertices have weight one and pins have effective weight zero. Selection and
program edits resolve these groups separately, just as
[character shaping](character-api.md) does. Program route entries remain ordered,
count-checked exactly-one-face dependencies and resolve on every regeneration.

Parameters are `path`, `samples`, `brush`, `falloff` and optional `symmetry`.
There is one `{width, depth}` sample for every span endpoint, so sample count is
span count plus one. Width is a radius, finite in `(0, 1e6]`; signed depth must
satisfy `abs(depth) <= width/2`. Width and depth interpolate linearly in each
unfolded span's parameter. Closed paths require identical first/last controls.
The path's `mark_seam` field is ignored by this position-only operation.

Distance is an explicit edge-graph approximation. Each traced interval seeds only
its owning triangle's three corners, using each corner's closest point on that
interval. Dijkstra propagation follows edges belonging to selected faces only.
A propagated vertex retains that seed's path parameter. Each vertex uses the
interval with the smallest distance/width ratio; exact ties retain authored
interval order. This is a source-space field evaluated once, not accumulated
repeated stamps, an exact continuous-surface geodesic brush, or a nearest-point
search across layers. A disconnected nearby sheet receives no influence. A
connected folded sheet can receive influence only through its selected graph.

Brushes use the owning interval's oriented source triangle normal:

- `clay` displaces along that normal by signed depth.
- `flatten` attracts toward the parallel plane through the closest curve point
  offset by signed depth. Its normal displacement is depth minus signed current
  plane distance.
- `pinch` attracts tangentially toward the curve by depth/width; negative depth
  pushes away. It does not move in the owning triangle's normal direction.

`linear`, `smooth`, `sharp` and `constant` falloff multiply the chosen brush
movement by the effective pin/mask weight. `constant` still stops at the width
boundary. Sufficient cage density is required to represent a narrow crease;
this operation does not adaptively remesh.

Optional symmetry has the existing explicit character semantics: a world-space
plane and positive correspondence tolerance reconstruct unique reflected pairs,
require both members in the selected vertex set, preserve selected edge
connectivity and require identical effective pin/mask weights. Stronger influence
wins and reflects to its partner; equal influence averages reflected proposals.
Vertices on the plane stay on it. The represented final positions must satisfy
the requested tolerance. No persistent global symmetry constraint is installed. The shared symmetry
correspondence helper additionally limits the complete source to 4,096 vertices.

The source/path budgets and triangle requirements are those of `surface_trace`.
Masks permit at most 4,096 disjoint entries/groups. Incident unselected geometry
is checked too. The planner rejects triangle inversions/collapse, invalid final
polygons, self-intersections, incompatible pins/symmetry, and movement that cannot
survive local-feature-bounded f32 placement. Error is bounded by the minimum
incident source, proposed and represented triangle edge/altitude, with the
existing coordinate conditioning limit. A wholly quantized nonzero edit rejects.
All final geometry and attributes are validated before publication.

Named outputs are `faces` (all incident affected faces), `vertices.selected`,
`vertices.moved`, `vertices.influenced` (including mirrored influence), and
`vertices.pinned`. Face provenance retains the original face. Use the native
checkpoint to retain editable program intent; exported OBJ/GLB snapshots do not
encode the brush or its corridor. Discover the exact protocol types with
`describe_operation` and `schema`; see the [agent guide](agent-guide.md) for
revision guards and atomic recovery.
