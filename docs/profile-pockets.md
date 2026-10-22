# Profile pockets and through-openings

`profile_pocket` cuts a bounded, face-local footprint into an existing closed solid.
It edits the selected face into a retained rim with a named hole and adds walls
that join the existing topology. `blind` adds a floor. `through` connects the
entrance to an explicitly selected, parallel, oppositely oriented exit face and
retains both rim faces. This operation does not append a disconnected cutter.

The model operation is `Operation::ProfilePocket { face, params }`; its geometry
contract lives in [profile_pocket.rs](../crates/mesh-model/src/profile_pocket.rs).
Use [operation discovery](agent-guide.md#discover-before-constructing-requests)
for the direct, selection and program input shapes. A program's through exit uses
a count-checked semantic face target, resolved again during regeneration.

## Placement and shape

`params` contains `anchor`, `tangent`, `profile`, `termination` and `name`.
The world-space anchor is projected onto the selected face's plane. The projected,
normalized tangent defines local X; the outward face normal cross X defines local
Y. Positive depths enter the solid along the inward normal. An anchor may therefore
be reused on a translated pocket floor, including a second, smaller through cut
which creates a stepped seat in one housing.

The footprint accepts the existing [`ProfileShape`](profiles-and-holes.md) shapes: arbitrary
simple polygons, slots, rectangles, circles, regular polygons and rounded rectangles.
Sampling and validation use the existing profile implementation and normalize the
outer loop to counterclockwise order. A footprint contains one loop, with 3–64
corners; islands inside the removed footprint are outside this operation's scope.
The `name` becomes the hole name on each retained rim and must be a unique ASCII
alphanumeric/underscore/dot/hyphen string of 1–64 bytes on that face.

`termination` is either `{"kind":"blind","depth":1}` or
`{"kind":"through","exit_face":...}` in the direct model input. Blind depth is
finite and positive. Through depth is derived from the selected exit plane; the
exit must differ from the entrance, face inward toward it, and lie strictly deeper
along the entrance's inward normal. Normals must be opposite within `1e-10` in dot
product. The footprint is strictly inside the filled area of both faces.

## Geometry and rejection bounds

Inputs are validated, closed, consistently oriented solids with at most 4,096
faces and 16,384 derived triangles. Shell nesting must have alternating outward
and inward orientation. Both entrance and exit are ordinary planar polygon faces;
explicit warped quads are rejected. Existing named holes are supported and retained.
Each rim has at most 16 holes after the edit, with the ordinary polygon boundary
budget of 1,024 total corners. The exact represented-f32 profile predicates reject
crossing or touching the outer boundary, existing holes, or the new footprint
itself. Nested or overlapping holes are rejected.

The smallest sampled footprint edge and the depth determine a local precision
scale. Generated coordinates must have f32 rounding error at most `2e-6` times that
scale and magnitude at most `1e8` times it. This rejects collapsed or unrepresentable
features before publication. Normal and attribute interpolation are planned on the
CPU; every output vertex and face uses ordinary GPU construction recipes. Executor
failure never chooses CPU execution implicitly.

The complete candidate receives the kernel's exact represented-triangle contact
audit, closed-shell orientation and nesting checks, and normal attribute/topology
validation. A blind pocket cannot penetrate an unselected surface; a through cut
cannot cross an intervening surface or consume an enclosed void. A selected exit
does not bypass intervening geometry. All errors return without modifying the
source; document transactions publish the entire candidate atomically.

## Attribute policy

The fixed policy preserves every original corner on retained faces, including
UV0, UV1, colors, material and shading. Existing boundary edge IDs, seam flags and
crease weights survive. Newly added rim corners and blind floor corners sample
the entrance's affine face fields. An exit rim samples its own fields independently.
The blind floor retains entrance material and shading. Walls retain entrance
material, use flat shading, and sample entrance colors along their vertical rails.

Retriangulating a rim must preserve its attribute field. Each source UV0, optional
UV1 and optional color channel is audited against one affine field over the face,
with tolerance `2e-6 * max(1, max absolute channel value)` at every source corner.
Non-affine face fields are rejected explicitly; interpolation never blends charts
from different faces. Barycentric coefficients are bounded by `1e6` in magnitude.

Every generated transfer also receives a separate output precision audit. Its
actual f32 weighted UV0, optional UV1 and color values are compared with the f64
barycentric field evaluated before rounding the weights. Nonfinite values or
residuals above `2e-6 * max(1, max absolute source channel value)` reject the edit.
This catches cancellation from thin source triangles even when the source field
is affine and the coefficient bound passes. The same helper audits cover and
gasket field sampling in integrated panel seats. These are bounds for each
transfer relative to its immediate source field. Numerical errors can accumulate
across successive edits; the bound is not a universal bound relative to the
original field after an arbitrary chain of operations.

Walls get a generated UV0 strip with cumulative boundary distance as U and inward
depth as V. A wall gets the same generated UV1 chart when the entrance has UV1.
Optional channels follow their own source face: an exit with UV1 or colors keeps
them even if the entrance lacks those channels, while generated walls and floor
follow the entrance's channel presence. New rim, floor/exit and vertical rail edges
are seams with crease weight 1, providing explicit separation between cap and wall
charts and preserving the flat wall corners.

## Named results and checks

Face roles are `rim` (the original entrance face), `walls`, `floor`, `exit_rim` and
`faces` (all changed/generated faces). `floor` is empty for through cuts and
`exit_rim` is empty for blind cuts. Vertex and edge roles are `rim` and either
`floor` or `exit_rim`. Generated walls/floor retain entrance provenance; retained
rim faces retain their own provenance. Bind these roles through semantic outputs
instead of persisting generated numeric IDs.

Focused reference tests in
[profile_pocket.rs](../crates/mesh-model/tests/profile_pocket.rs) independently check
removed volume, opposite edge incidence, concave and slot footprints, stepped
construction, affine corner samples, retained attributes and protected edges,
rotated/tilted placements, and atomic rejection of overlap, penetration,
unrepresentable precision and ambiguous charts. Run them from the workspace root:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo test --locked --release -p mesh-model --test profile_pocket
```

This command uses the explicit CPU reference recipe oracle. Actual GPU execution
and cross-layer replay/persistence require their respective integration tests;
reference agreement alone is not a GPU result. See the
[contributing guide](../CONTRIBUTING.md#scope-and-checks).
