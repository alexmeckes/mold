# Authored quad junction patches

`quad_junction` replaces one connected existing quad disk with an explicitly
indexed quad disk. It supports controlled three- and five-valence pole insertion,
relocation, and edge-loop flow termination in a local cage patch. The outer
boundary stays attached to its existing neighbors. Interior guide positions and
connectivity are authored; this operation does not infer anatomical flow or perform
automatic all-quad remeshing.

Use it for a knuckle or finger-web transition whose boundary is already established.
Use [quad edge rotation](character-api.md) for a two-face connectivity change,
[quad transition bridges](quad-transition-bridge.md) for a fixed 2:1 annular count
change, and [branch surfaces](branch-surface.md) for an authored three-port surface.

## Inputs and templates

The direct operation is `Operation::QuadJunction { faces, params }`, where `params`
is a `quad_junction::QuadJunctionPatch`:

- `boundary_anchor`: a world-space point uniquely identifying one boundary vertex
  within `anchor_tolerance`, which must be finite and positive.
- `interior_points`: one to 64 explicit finite world-space guide positions.
- `topology`: one of the layouts below.
- `reference`: optional immutable `character_topology::ReferenceSurface`. Only
  interior guides project to its explicit face subset within its `max_distance`.
  Boundary positions remain exact.

Boundary indices start at the anchored vertex and follow the selected source
faces' directed outer boundary. Indices `B..B+N` address the `N` interior guides in
list order, where `B` is the boundary count. Indices are small local indices, not
persistent entity IDs.

| `topology.kind` | Boundary / guides / quads | Intended use |
| --- | --- | --- |
| `horizontal_pole_quartet` | 16 / 9 / 16 | Redirect the central horizontal edge; two interior poles have valence three and two have valence five |
| `vertical_pole_quartet` | 16 / 9 / 16 | Rotate that layout by one quarter turn to move the transition across the patch |
| `authored` | 4..64 / 1..64 / 1..64 | Supply `quads`, an array of four-index face arrays; every interior valence must be three, four, or five |

The presets use a 4-by-4 quad disk. Boundary corners are indices `0, 4, 8, 12`;
indices run along the bottom, right, top, and left sides in its positive frame.
Interior indices `16..25` run left to right, bottom to top. The vertical preset
rotates **connectivity**; callers must provide corresponding valid guides. Both
presets expose their complete connectivity through
`QuadJunctionTopology::quads(boundary_count)`. Rust preset variants are empty
struct variants, such as `HorizontalPoleQuartet {}`. Unknown fields reject.

A square source boundary with coordinates from zero to four can use these explicit
horizontal-preset guides, in index order:

```json
[
  [1.1408955, 1.3498507, 0],
  [2.146085, 1.0530884, 0],
  [3.0641103, 0.9975201, 0],
  [0.67683125, 2.0912974, 0],
  [2.3793342, 1.8649827, 0],
  [3.1103559, 1.936992, 0],
  [0.8895982, 2.9240413, 0],
  [1.8815614, 2.604868, 0],
  [2.9979794, 2.885465, 0]
]
```

These are an authored harmonic layout for this particular square and connectivity.
A regular equally spaced interior grid does not make all redirected quads strictly
convex. Geometry is independently checked, so selecting a preset alone does not
promise that arbitrary guides, boundaries, or projection targets will fit.

## Preservation, ancestry and outputs

All selected source faces and their interior vertices/edges retire. Every original
boundary vertex keeps its position and ID; every original boundary edge keeps its
ID, seam flag and crease. Unselected faces and their fields remain unchanged.
Interior source vertices attached to unselected faces reject, as do retired seams
or nonzero creases.

Selected faces require uniform material/shading and all-or-none UV1 and corner
color membership. UV0, UV1 and colors must agree exactly at shared selected
vertices. Discontinuities across the *outer* patch boundary remain intact because
the selected side's boundary corner values are copied exactly. Interior values
sample the nearest original selected triangle barycentrically at the final guide
position, with a maximum source sampling distance of `1e6`. Optional external
projection changes positions; attributes still sample the original selected patch.
Existing piecewise field derivatives and interior samples are not preserved by a
change of tessellation.

Each new face records all replaced source faces as ancestry. Named roles are:

- Faces: `faces`, `patch`.
- Vertices: `boundary`, `interior`, `poles_3`, `poles_5`.
- Edges: `boundary`, `interior`.

Document outputs prefix vertex/edge roles with `vertices.` / `edges.`. Boundary
vertex role order is anchor-relative; interior vertex role order follows the guide
list. Pole roles refer to final **interior edge valence**, not boundary face counts.
Consume named outputs or count-checked program targets rather than generated IDs.

## Bounds and rejection

Source and output must each be connected consistently oriented manifold disks,
with one simple boundary, Euler characteristic one, and connected vertex fans.
Every authored guide must be used. Faces require four distinct valid local indices;
interior valences outside three through five reject. Replacement preserves the
exact directed boundary, including every sample.

Source and replacement corners must be strictly convex when projected into one
positive area frame computed from the selected source triangles. This bounds
curvature and rejects folded, inverted, straight-corner, and concave layouts.
Explicit quad diagonals retain supported spatial quads. Output edges and triangle
altitudes determine the local feature scale: coordinates must satisfy the existing
`2e-6` feature-relative f32 placement bound and `1e8` origin-to-feature ratio.
Full source and candidate topology/spatial validation rejects intersections,
collapses and incompatible attachment. Errors publish no partial edit.

Selection and output each contain at most 64 faces; boundary and guide lists each
contain at most 64 vertices. Source audit limits are 4096 faces, 16384 vertices,
32768 edges and 16384 derived triangles. Conservative preallocation checks also
require source-plus-output faces at most 4096 and source-plus-guides vertices at
most 16384. Reference projection retains the retopology reference limits.

The focused CPU reference tests independently check face/edge/vertex counts,
Euler characteristic, signed planar area, actual pole edge valences, retirement,
attached neighbors, boundary identity/policies, UV0/UV1/colors, explicit projection,
invalid connectivity and attributes, and atomic rejection. Run from the workspace
root:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo test --release -p mesh-model --test quad_junction --locked
```

## Solved preset placement

`solved_quad_junction` chooses `horizontal_pole_quartet` or
`vertical_pole_quartet` connectivity and computes the nine interior positions.
It accepts a quad disk with exactly sixteen boundary samples. Its `params` fields
are `boundary_anchor`, `anchor_tolerance`, `topology`, `iterations`, `tolerance`
and optional `reference`; there is no `interior_points` field. Direct operations
include `faces`; selection edits consume a face selection, and scalar programs
consume a count-checked face target. Program anchor, anchor tolerance and residual
tolerance support scalar expressions; the iteration count is an integer.

The solver starts all nine interiors at the boundary centroid, then performs
simultaneous uniform graph Laplacian updates in deterministic index order using
f64 arithmetic. If a reference is supplied, every update is projected to that
explicit surface, within `max_distance`, before residual measurement. The boundary
never projects or moves. This is a projected fixed-point solve, with no guarantee
that a particular reference admits a valid solution.

`iterations` must be 1..4096; `tolerance` must be finite in `(0,1]`. Convergence
requires the maximum interior update distance divided by the minimum boundary
edge length to be at most `tolerance`. The final represented f32 output is checked
again using a fresh update, including reference projection. A residual that cannot
be represented at the requested tolerance rejects. Failure to converge rejects the operation.
A converged solution still must pass every source/output topology, strict convexity,
precision, intersection and attribute check described above. A loose solver tolerance
does not relax those checks. Attributes, ancestry and named outputs match the
authored operation. No anatomical layout inference or automatic retopology is implied.
Native replay requires `solved_quad_junction_v1`.

The [runnable scalar example](examples/solved-quad-junction.jsonl) builds a planar
4-by-4 disk, solves its horizontal pole quartet and regenerates with a tighter
tolerance. Run it through `mesh-cli run --reference` and check every response.
