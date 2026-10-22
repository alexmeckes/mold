# Individual face inset and extrusion

`inset_faces_individual` and `extrude_faces_individual` operate on each selected
face independently in one atomic plan. Faces need not share a plane or be
connected. Every face uses its own oriented normal, material, shading and corner
channels. This differs from [region modeling](attributed-planar-regions.md), which edits the
boundary of one connected coplanar region.

Discover the current schemas and contracts before submitting requests:

```json
{"command":"describe_operation","operation":"inset_faces_individual"}
{"command":"describe_operation","operation":"extrude_faces_individual"}
```

An inset moves each boundary edge inward by positive `distance` in that face's
plane, intersects adjacent offset edges with a miter, preserves the original
boundary, and adds a new cap plus one rim quad per original edge. Concave simple
polygons are supported while their miter offset preserves topology. Collapsed or
reversed edges, ambiguous miters, crossings, and targets leaving the source polygon
are rejected. There is no automatic split into multiple islands at a medial-axis
event.

An extrusion moves each face's new cap by signed `distance` along its own oriented
unit normal. Positive distance follows the normal; negative distance opposes it.
`scale` must be positive and finite. It scales the cap uniformly in its original
plane about the original face's **surface-area centroid**, calculated from its
triangulation, before normal translation. This is not the average of polygon
vertices. A cap corner `p` becomes `centroid + scale * (p - centroid) + distance * normal`.
The cap retains the source face ID; every edge receives an independent side quad.

Adjacent selected faces are accepted when the complete result is valid. Direct
extrusion of adjacent coplanar faces with scale one creates coincident walls and
is rejected. Inset first, then extrude the aggregate `cap` output to obtain
separate raised panels with space between their walls. Noncoplanar faces likewise
use their own normals and are rejected if generated geometry intersects another
panel or any other source surface. Negative heights and large positive scales
are subject to the same complete-mesh contact and solid-orientation checks.

## Bounds and validation

- Select 1..1024 distinct existing faces; every selected face must be an ordinary
  planar simple polygon with 3..64 corners. Faces with holes and explicitly stored
  quad diagonals are rejected. Unselected faces may contain those features.
- Source meshes are bounded to 4096 faces, 16384 vertices and 16384 derived
  triangles. Derived source-triangle and generated-output budgets are checked
  before spatial validation and construction.
- A plan may create at most 16384 faces and 65536 vertices. An inset counts its new
  caps and rims; an extrusion counts new walls and reuses cap IDs.
- Placement must survive f32 conversion within `2e-6` times the smallest relevant
  feature dimension: minimum source boundary edge, generated cap boundary edge, absolute distance,
  and scaled minimum edge when shrinking. Coordinates are also bounded to `1e8` times that
  dimension. A represented cap must remain in its prescribed plane within
  `4e-6` times that dimension.
- Inputs and complete candidates undergo topology and whole-mesh spatial contact
  validation. Closed source meshes must have certified solid orientation before
  and after the edit. Invalid geometry fails without publishing partial panels.

## Attributes and outputs

Extruded caps transport UV0, optional UV1, and corner colors exactly, retaining
material and shading. Inset cap corners sample those channels at the represented
inward positions using barycentric interpolation in the source face's deterministic
triangulation. Optional channels are handled independently for each owner; one
selected face can have UV1 while another does not. Interpolation is bounded to
`2e-6` times source channel scale. This guarantees new corner samples; a nonaffine
polygon chart may have a different interior field after cap retriangulation.

Each rim or wall receives its own unit UV0 chart, and a matching unit UV1 chart
when its source face has UV1. Wall colors repeat source edge endpoint colors at
the cap; inset rim colors use source boundary colors outside and interpolated cap
colors inside. All generated face perimeters are explicit seams. Surviving source
edge crease values remain unchanged; corresponding cap edges inherit source
crease values, and new radial or vertical edges have zero crease. Remote faces,
positions and channels are retained.

Face roles are `cap`, `sides`, plus `inset` and `rim` for inset, or `top` and
`side_faces` for extrusion. Every source also publishes `source_0.cap`,
`source_0.sides`, `source_1.cap`, and so on, in ascending selected source FaceId
order. These indices describe that request's source ordering; they are not stable
identities across parameter regeneration. Every cap and generated face records
its one source face as provenance. Vertex role `top` and edge roles `top` and
`root` expose the complete generated cap vertices and boundary edges.

Document output prefixes expose, for example, `panels.cap`,
`panels.source_0.cap`, `panels.vertices.top`, and `panels.edges.root`.
[Programs](parameterized-modeling.md) should consume aggregate roles with
count-checked targets, or resolve an individually identified source again when
using an indexed source role. References remain revision scoped and u64 IDs must
be handled losslessly.

Run the [example](examples/individual-faces.jsonl) explicitly on the reference
executor:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --locked --release -p mesh-cli -- run --reference < docs/examples/individual-faces.jsonl
```

The example creates a box, selects four adjacent subdivided top faces through a
count-checked program query, insets them together, extrudes their named cap output,
and regenerates height and scale parameters. Recipe construction can also run on
the actual configured GPU. CPU planning and publication validation remain part of
that path; GPU execution never silently falls back to reference execution.
