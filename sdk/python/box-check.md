# Independent physical box-union checks

`mesh_box_check.check_box_union(path, boxes, *, tolerance, grid_panels=False)` compares a triangular
OBJ with an independently authored union of axis-aligned boxes. The SDK calls
the Rust CPU verifier in `mesh-cli`, which reuses the [OBJ reader and topology
audit](obj-check.md). Standalone SDK calls can locate the binary through
`MESH_GEOMETRY_BINARY`.

```python
from mesh_box_check import check_box_union

report = check_box_union(
    "solid.obj",
    [
        {"min": [0, 0, 0], "max": [2, 1, 1]},
        {"min": [1, 0, 0], "max": [3, 1, 1]},
    ],
    tolerance=1e-6,
)
assert report["ok"], report
```

Every box has exactly `min` and `max`, each containing three XYZ coordinates;
`min` must be strictly below `max` on every axis. Coordinates and `tolerance`
are physical **metres in native Z-up coordinates**. The function does not apply
a scale or swap axes. Author boxes independently of the export. Deriving them
from exported bounds would remove much of the independent check. The explicit
tolerance is a nonnegative Euclidean distance in metres; it is never enlarged.

Overlapping, contained, duplicated and face-touching boxes describe their
**union**. Interior box faces are absent from the expected surface. Coplanar
subdivision, extra surface vertices and alternate face diagonals are accepted
when the OBJ retains closed manifold topology. Multiple separated solids and
sealed cavities are supported. Expected unions with nonmanifold edge-only or
vertex-only contacts raise `ValueError`; they have no supported closed manifold
boundary for this policy. OBJ vertices are never rounded, welded or reindexed.
UV and shading-normal values are parsed but not compared.

The algorithm sorts the exact represented coordinate planes on each axis,
forms compressed coordinate intervals, and marks occupied interval cells by
integer index ranges. It emits a rectangle wherever an occupied cell has an
unoccupied neighbor. This uses no epsilon offsets, midpoint occupancy probes,
tolerance-based plane merging or volume subtraction. Grid subdivisions are
retained even when adjacent exposed rectangles could be merged.

The rectangle boundary must have exactly two incident rectangles per edge and
a connected incident-face link at each vertex. Its number of connected boundary
shells must equal the exported OBJ's number of triangle components. For supported
manifold unions this is the number of face-connected material components plus
the number of bounded face-connected void regions. This detects coincident
duplicate closed shells even if they use different diagonals and have no identical
triangles. A cavity wall has its outward normal pointing into the void; a
negative cavity-shell volume is valid.

The OBJ must pass the separate topology audit, have at least one triangle, and
be closed, manifold and consistently oriented. That excludes detected open
boundaries, duplicate triangles, orphan vertices, zero-area triangles and winding
conflicts. Every triangle is then checked at its three corners, three edge
midpoints and centroid. Every expected rectangle is checked at its four corners,
four edge midpoints and center. The following requirements all apply:

* Each triangle sample is at most `tolerance` from the nearest exposed rectangle.
* Each triangle sample has a rectangle within `tolerance` whose outward normal
  has the same dominant coordinate axis and sign as that triangle's geometric
  normal. OBJ shading normals do not establish orientation.
* Each rectangle sample is at most `tolerance` from the nearest exported physical
  triangle, including the interior of triangles and their edges.

Distances use the represented floating-point coordinates; adaptive exact rational
orientation predicates resolve ambiguous projected inside-triangle tests.
Floating-point distance calculations can conservatively fail with zero tolerance,
especially at large translations or with oblique triangles. No hidden epsilon is
added to make those cases pass.

This is a **finite sampled surface audit**, not an exact union Boolean, continuous
Hausdorff-distance bound, surface-coverage proof, volume proof or general global
self-intersection test. Subsample holes, folded surfaces, overlapping coverage or
deviations between samples can escape detection. A caller's large tolerance can
also make distinct surfaces indistinguishable. The normal test checks dominant
axis and sign, without establishing an angular error bound. A successful report
claims only the listed sample distances, shell-count agreement and topology
checks. Use stronger independent application checks when those guarantees are
insufficient.

## Optional exhaustive grid-panel correspondence

Pass `grid_panels=True` to require the stronger
[indexed panel correspondence](panel-check.md) check **in addition to** all
the original sampled surface, normal, shell-count and topology checks:

```python
report = check_box_union("solid.obj", boxes, tolerance=1e-6, grid_panels=True)
assert report["ok"], report
assert report["grid_panels"]["ok"], report["grid_panels"]
```

The checker derives independently expected rectangle loops from the same exposed
compressed coordinate cells and orients each loop outward, including cavity walls.
Their physically coincident corners share one expected vertex. It then calls
`mesh_panel_check.check_panels` with those vertices, loops and the caller's original
tolerance. That checker requires a bijection between all OBJ position records and
the expected physical grid corners, with exactly one unambiguous corner match per
position. Every exported triangle must belong to exactly one expected rectangle.
Every rectangle must have exactly two triangles forming an outward oriented cover
with the correct directed boundary and a paired internal diagonal. Either diagonal
is accepted. The authored and represented projected predicates are exact on their
binary coordinate values; corner displacement and planarity retain the supplied
floating-point distance tolerance.

This policy intentionally constrains tessellation. A large triangle crossing an
artificial coordinate-grid line, a center fan, extra boundary subdivisions or a
missing grid corner fails strict correspondence, even when the default sampled
audit accepts the same physical surface. For example, two face-touching boxes
describe one rectangular prism; the default accepts six large triangulated faces,
while strict mode also requires the surface vertices and rectangles introduced by
the boxes' shared coordinate plane. It does not require an internal face there.

Strict success certifies exhaustive per-rectangle correspondence and projected
coverage within the panel checker's stated planarity/corner tolerance policy.
It is not a general global intersection or exact solid Boolean proof, and it does
not upgrade the separate sample-distance report into a Hausdorff bound. It checks
the particular compressed grid induced by the independent boxes. Its narrower
fixed bounds are 256 expected or exported vertices, 256 exposed rectangle faces,
1,024 expected face corners, and 2,048 exported triangles. Oversized requested
proofs fail closed with `grid_panel_budget_exceeded`; they never fall back to
sampled-only acceptance. `grid_panels` must be a boolean.

The stable report contains `ok`, `tolerance`, `units: "metres"`, `up_axis: "Z"`,
`policy: "bidirectional_surface_samples_v1"`, `counts`, `issues`, `surface`,
`obj`, `grid_panels` and explicit `limitations`. `surface` includes
`triangle_to_union_max`, `union_to_triangle_max`, and counts of failing triangles
or rectangles. `counts` records grid work, rectangles, sample counts, distance
pairs and expected/actual boundary shells. Issue witnesses are bounded to eight:
triangle witnesses are one-based OBJ triangle numbers; rectangle witnesses are
zero-based indices in the checker's generated expected rectangle list. The nested
`obj` field retains the independent topology report. Early export rejection may
leave `surface` or `obj` as `None` and omit counts not yet measured.

The stable `grid_panels` report key is `None` by default. With strict mode requested
it is an object containing `ok`, `scope: "exposed_grid_rectangle_correspondence"`
and `status`. `status: "checked"` includes the panel checker's full report;
`"rejected"` identifies a strict budget rejection; `"not_run"` and `ok: false`
identify failure of prerequisite checks. A requested proof that fails adds
`grid_panel_correspondence_failed` to the outer issues. Outer `ok` is true only
when all requested checks pass.

Malformed expectations/settings or exceeded expectation budgets raise `ValueError`.
Malformed OBJ raises `ObjCheckError`. Well-formed exported geometry that fails a
check or exceeds checker-specific OBJ/work bounds returns `ok=False` with an issue
code and relevant limits/counts. No sampling follows an exceeded distance budget.

All bounds are fixed and checked before their expensive stage:

| Bound | Limit |
| --- | --- |
| Authored boxes | 1–128 |
| Coordinate/tolerance magnitude | finite, at most `1e30` |
| Distinct box coordinate-plane separation | at least `1e-30` metres |
| Compressed grid cells | 100,000 |
| Total per-box occupied-cell visits, including overlap | 1,000,000 |
| Exposed compressed rectangles | 4,096 |
| Exported OBJ vertices / triangles | 8,192 each |
| Nonzero exported triangle edge length | at least `1e-30` metres |
| Total distance pairs | `16 * triangles * rectangles <= 2,000,000` |

Python integers must be losslessly representable as binary floating-point values;
booleans and nonnumeric coordinates are rejected. These bounds keep intermediate
distance arithmetic finite. Numerically degenerate triangle frames are rejected.
The OBJ reader's separate byte/line/record limits apply before the smaller checker
limits. Expected boundary and occupancy work remain bounded by the grid/rectangle
limits. There is no optional unbounded mode.

Focused CPU-only tests: `python3 scripts/test_mesh_box_check.py`.

## Rectangular profiles with through-openings

`mesh_profile_check.check_extruded_profile(path, outer, holes, *, axis, interval,
tolerance, grid_panels=False)` accepts an independently authored rectangular outer
profile and up to 16 pairwise disjoint, strictly internal rectangular openings.
Each rectangle has `min` and `max` pairs. The profile axes are the two remaining XYZ
axes in increasing order; `axis` is `"X"`, `"Y"` or `"Z"`, and `interval` is its
increasing two-coordinate extrusion range. Coordinates are native Z-up metres.
Openings extend through the entire extrusion. Touching holes are rejected. This
bounded interface does not accept general orthogonal polygons.

```python
from mesh_profile_check import check_extruded_profile
report = check_extruded_profile(
    "frame.obj", {"min": [0, 0], "max": [4, 4]},
    [{"min": [1, 1], "max": [3, 3]}],
    axis="Z", interval=[0, 1], tolerance=1e-6,
)
assert report["ok"], report
```

The same options are available as `export_checks["extruded_profile"]` in the
native authoring SDK. `outer`, `holes` (including an empty list), `axis`, `interval`
and `tolerance` are required. `grid_panels` is optional and defaults to false.

The helper decomposes material into coordinate-grid boxes (at most 128), then
runs the unchanged box-union topology, orientation and sampled-distance audit.
After successful prerequisites it additionally requires **exhaustive exact
projected coverage**, accepting arbitrary triangle diagonals and triangles that
cross artificial grid lines. Each triangle must lie exactly on one represented
observed coordinate plane with the expected outward orientation. Rational
arithmetic on represented binary coordinates clips every triangle against the
nonoverlapping material rectangles; its full area must be covered. Positive-area
pairwise triangle overlaps are rejected, and total triangle area on each oriented
plane must equal expected rectangle area. These three conditions establish full
projected coverage and exclude triangles spanning openings, including cases whose
vertices all lie on legal material. Edge and vertex contact is allowed.

The additional `coverage` report records `ok`, its exact coverage `policy` and
`pairs`, or a failure `reason`. Failure adds `profile_coverage_failed` to outer
issues. Prerequisite failures record `prerequisite_failed` without running coverage.
At most 2,000,000 rectangle-clip plus triangle-overlap pairs are permitted;
exceeding that limit fails closed. Existing box-union limits also apply.

Coverage uses an explicit bounded coordinate transport to accommodate float32
exports. The checker collects each triangle's exact constant coordinate plane,
then pairs sorted observed and authored planes on each axis. Counts must agree;
every plane must have exactly one counterpart within the original tolerance in
both directions. Extra, missing, unmatched or ambiguous planes fail closed. The
sum of the squared maximum per-axis plane displacements must not exceed the
squared tolerance, using exact rational arithmetic. An increasing piecewise affine
map between paired planes is therefore a bijection with Euclidean displacement
at most tolerance throughout the authored domain. Expected rectangles are
transported to those observed planes for the exact coverage proof; exported
vertices and the authored inputs to the original sampled audit are unchanged.
The `coverage` report records `transport_policy` and maximum per-axis displacement.

Triangles must remain exactly axis-planar on the represented observed planes;
this is not a general tolerance-aware mesh or self-intersection checker. Exact
coverage establishes the boundary of the transported authored solid, whose
coordinate transport has the stated displacement bound. The separate sampled
report retains its original limitations. Optional `grid_panels=True` further
constrains tessellation against the original authored grid as described above;
it is unnecessary for the profile coverage proof.

Focused CPU-only tests: `python3 scripts/test_mesh_profile_check.py`.
