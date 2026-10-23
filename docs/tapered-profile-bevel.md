# Tapered profile bevel

`tapered_profile_bevel` fades an authored bevel to zero at either or both ends of
an open reference-face rim chain. Each zero endpoint remains one shared source
vertex. Terminal profile bands are real triangles with three distinct vertices;
there are no coincident station vertices, collapsed quads or closing tip caps.
Optimization is paused.

The direct `Operation::TaperedProfileBevel` takes `edges`, an explicit
`reference_face`, and the existing `VariableProfileBevelParams`:

```text
widths: [{ vertex: VertexId, width: f32 }, ...]
profile: [[x, y], ...]
```

Widths cover selected-edge vertices exactly once, with no extra vertices. They
must be finite and nonnegative. Only the two degree-one endpoints of the open
chain may have zero width. Every interior width is strictly positive; an all-zero
selection rejects. A single selected edge supports one zero endpoint, and a chain
of at least two edges supports two zero endpoints. Positive open-chain endpoints
are also accepted. Closed rims reject; use
[variable profile bevel](variable-profile-bevel.md) for a strictly positive closed
rim. That operation continues to reject every zero width.

The authored profile has 2–17 normalized samples, starts at `[0,1]`, ends at
`[1,0]`, and moves monotonically right/down without duplicate samples. Horizontal
and vertical steps are supported. Width is signed perpendicular plane offset:
for source corner `V`, local width `w`, reference normal `n`, selected-side normal
`m`, and profile sample `[x,y]`, the generated point `P` satisfies
`n · (P − V) = −w*y` and `m · (P − V) = −w*x`. The unselected endpoint-side plane
has zero offset. Positive interior corners use shared three-plane miter stations.
At a zero endpoint, every station uses `V` itself. The profile is linearly scaled
along each generated station edge. This is a sampled, piecewise planar surface.

A band contributes exactly one face per selected edge. A zero endpoint produces
one triangle in each band; a positive-to-positive edge produces one quad with the
explicit `zero_two` represented diagonal, which may be nonplanar. Retained
reference and side charts remain in their original planes and connect directly
to the strips. A positive endpoint expands its existing termination face around
the profile; a zero tip preserves that face's existing corner.

The bounded source contract matches
[variable profile bevel](variable-profile-bevel.md): 1–64 unique connected rim
edges on a convex planar reference face of at most 128 corners, closed uncreased
trivalent neighborhoods, simple planar touched faces, globally convex supporting
incident planes, and stable three-plane miters. Every positive width is less than
one quarter of every incident edge length. Retained chart affine fractions stay
nonnegative within tolerance and strictly below 0.4. Miter travel is at most eight
local widths. Dihedral sine is at least `1e-3`, and the absolute three-normal
determinant is at least `1e-4`, including at a tip.

Source budgets, checked before validation, are 8,192 vertices, 8,192 faces, 16,384
edges and 32,768 corners. Width entries are bounded to 128 before exact coverage
checks; a connected open chain has at most 65 selected vertices. At most 1,105
vertices and 1,024 band faces can be added. Zero tips reuse source vertices and
consume no added vertex budget. The smallest positive width-scaled profile
feature is at least `1e-6` of the largest width. Zero widths are excluded from this
initial feature minimum, but every final affected triangle, including terminal
bands and retained faces, participates in the final precision audit. Ideal
altitudes exceed `max_width*1e-8`; stored triangles preserve winding and at least
99.9% of ideal altitude. The f32 coordinate error is bounded by `feature*1e-5`.
Original source coordinates, intermediate solve terms and world positions must
be within `feature*1e8`, where the final feature also includes affected triangle
altitudes. Whole-mesh topology, represented intersection and contact checks apply.

Retained faces preserve identity, material, shading and independent affine UV0,
UV1 and color fields. Nonaffine touched charts reject. Generated triangles and
quads use reference material/shading, local orthonormal metric band UV0, the same
UV1 chart when present, and reference mean corner color. UV1 and colors must each
be present on both selected-edge parents or absent on both. Generated chart
boundaries are seams; retained seam rails preserve their seam policy. Unaffected
edge metadata remains intact. Retained provenance names the original face;
generated provenance names both original edge parents.

Named face roles are `faces`, `modified_faces`, `bevel_faces`, `termination_faces`
and `profile_band_0` through `profile_band_15` as present. `termination_faces`
contains positive-endpoint termination faces; zero tips add no termination cap.
The vertex role `tips` contains the original zero-width endpoint vertices in
ascending source-ID order, exposed as `vertices.tips` in documents. It is empty
when all widths are positive. Roles are deterministic under input edge/width
reordering. Consume named outputs or count-checked targets after regeneration;
references are revision scoped, and clients must preserve u64 IDs losslessly.

Selection edits take vertex width groups `{selection,width}` and a separate
reference-face selection. Program edits take count-checked `{target,width}` vertex
groups and a count-checked exactly-one-face `reference_face` target. Overlapping
groups reject. Program width and profile values accept scalar parameters, and
all secondary targets resolve again on regeneration. Rejected edits publish
nothing.

Discover the contract with
`{"command":"describe_operation","operation":"tapered_profile_bevel"}`.
The [runnable example](examples/tapered-profile-bevel.jsonl) fades one box edge
from zero to a parameterized positive width and resolves the shared tip:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/tapered-profile-bevel.jsonl
```

Focused model tests independently integrate squared linearly varying width to
check removed volume, verify both tip orientations and exact cube-plane offsets,
check two-tip chains and manifold incidence, and audit retained affine fields,
generated triangle fields, deterministic roles and rejection cases. These are
CPU reference-executor checks and make no GPU or performance claim.
