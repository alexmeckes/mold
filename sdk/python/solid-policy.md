# Independent solid policies

These helpers return `{"checks": ..., "export_checks": ...}` for delivery with
`build`, `revise`, or `patch_source`. Targets are authored independently of live
geometry. All coordinates and `tolerance` are metres; `volume_tolerance` is an
absolute cubic-metre tolerance. Delivery's source unit conversion does not rescale
these physical targets. Optional `samples` use the [measurement schema](measure.md).

## Orthogonal unions

```python
from mesh_solid_policy import box_union_policy
policy = box_union_policy([
    {"min": [0,0,0], "max": [2,1,1]},
    {"min": [0,0,0], "max": [1,2,1]},
], tolerance=1e-6, volume_tolerance=1e-8, max_triangles=100)
```

`box_union_policy(boxes, *, tolerance, volume_tolerance, max_triangles,
grid_panels=False, samples=None)` computes the union boundary from independent
coordinate-grid occupancy. Exact oriented boundary determinants give material
volume, including subtraction of enclosed voids. Boundary vertices, edges and
faces determine Euler characteristic; boundary connectivity determines components.
A hollow solid has multiple boundary components even when its material is
connected. Disjoint components and through-tunnels are supported. Edge-only and
vertex-only contacts reject as nonmanifold.

The helper retains the [box union audit](box-check.md): by default this is a
finite surface-sample comparison with closed oriented manifold and shell-count
checks. It does not become exhaustive surface coverage merely because dimensions
were supplied. `grid_panels=True` additionally requires exact exposed-grid panel
correspondence, with its existing tessellation and size restrictions. The
coordinate grid remains limited to 128 boxes, 100,000 grid cells, 1,000,000
occupancy visits and 4,096 exposed rectangles. Panel mode additionally requires
at most 256 vertices, 256 faces and 1,024 corners.

## Regular faceted sections

```python
from mesh_solid_policy import faceted_sections_policy
policy = faceted_sections_policy([
    {"station": 0, "radius": 1},
    {"station": 1, "radius": 1.5, "center": [.25,0]},
    {"station": 2, "radius": .75, "center": [.1,.2]},
], sides=8, tolerance=1e-5, volume_tolerance=1e-4, max_triangles=100)
```

`faceted_sections_policy(sections, *, sides, tolerance, volume_tolerance,
max_triangles, plane="xy", rotation_degrees=0, samples=None)` constructs an
independent indexed cage with oriented caps and side quads. Each section requires
`station` and positive `radius`; `center` defaults to `[0,0]`. There are 2–32
strictly increasing stations and 3–64 sides; all rings share rotation and corner
correspondence. Positive stations follow +Z/-Y/+X in xy/xz/yz. Transverse center
coordinates use the plane's U,V axes. The complete cage must fit the same panel
budgets above. Collapsed coordinates, invalid faces and nonplanarity beyond the
requested tolerance reject. The capped loft has one boundary component, zero
boundary loops and Euler characteristic two. Twists, holes, branches and changing
facet counts are outside this contract.

Ring targets use explicit represented Python arithmetic: angle
`radians(rotation_degrees + 360.0*i/sides)`, then
`center + radius*cos(angle)` and `center + radius*sin(angle)`. They represent
faceted polygons, not analytic circles. Native f32 sampling may differ; choose
tolerances explicitly to cover acceptable differences. No helper changes them.

Exact rational determinants of the represented cage, with each face triangulated
from its first corner, define the signed-volume target. Interval endpoints round
inward within the requested absolute volume error, as in
[dimension policies](dimension-policy.md). Represented side quads can have tiny
rounding-induced warp: the policy checks that the same interval encloses exact
volumes for every combination of side-quad diagonals, and rejects if it cannot.
It never widens the error envelope. The retained panel correspondence audit checks
all faces, orientation and coverage, without prescribing a diagonal. Global
intersection detection is not added by this helper; this bounded monotone shared
orientation ring domain supplies the intended topology.
