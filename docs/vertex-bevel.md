# Vertex bevel: planar corner truncation

`bevel_vertices` cuts selected convex corners at a physical distance `width` along
each incident source edge. It accepts closed, consistently oriented solid meshes,
including meshes with remote polygon holes, and vertex fans of valence 3 through 16.
The equal-distance cut ring must be planar and strictly convex. This is a local
polygon operation; the whole solid need not be convex.

`segments` is **planar cap refinement**, not a rounded fillet control. At `segments:1`
the cut produces one cap polygon. Values 2 through 8 produce concentric homothetic
rings about the cap's vertex centroid, joined by quads, plus a central polygon.
The represented cut surface and removed volume stay the same. A valence-N corner
produces `N*(segments-1)+1` cap faces and `N*segments` new vertices. These editable
rings can subsequently receive explicit deformation or subdivision.

A unit corner cut from a box removes a tetrahedron of volume `width^3/6`. A skew
valence-four corner may have a nonplanar equal-distance ring and is rejected;
there is no implicit triangulated or curved cap surface.

## Bounds and rejection

- Select 1 through 32 unique existing vertices. Selected vertices must not share
  any source face; adjacent selected corners are rejected atomically.
- Width must be finite, positive and strictly below half of every incident source
  edge length. Its plane must separate the selected corner from all other corners
  of every incident face, including all hole boundaries.
- Only vertices on outer face boundaries are supported. Incident faces must be
  planar, and the incident fan must be one closed convex manifold fan.
- Source budgets are 4096 faces, 16384 vertices and 16384 triangles.
  Output budgets are 8192 faces, 32768 vertices and 32768 triangles.
- Source and candidate undergo full topology/geometry validation, exact intersection
  rejection and closed-shell orientation/nesting certification. Invalid, intersecting,
  open, inverted or unsupported concave fans fail before publication.
- New coordinates must survive f32 conversion within `width*1e-5` per coordinate.
  Cut-ring planarity and convexity use width-relative checks. A large coordinate
  offset with a small cut may therefore be rejected.

## Attributes and output roles

All unmodified face corners retain UV0, optional UV1, colors, material and shading.
New corners on retained faces linearly interpolate that face's own endpoint fields;
there is no interpolation across UV seams. Hole boundaries and names survive
unchanged, with offsets updated when a new outer corner is inserted. Modified
faces retain their original material and shading and clear their quad diagonal.

Generated cap faces use a fresh planar physical-distance UV0 chart. If any incident
source face has UV1, every cap face receives the same fresh planar chart as UV1.
All incident faces must have colors or all must omit them. Each cap boundary color
samples the original edge endpoints on the lowest-ID incident source face containing
that edge. Inner-ring colors interpolate toward the arithmetic mean of the cap
boundary colors. This deterministic generated color field can differ from the
neighboring retained face's chart. Cap material comes from the lowest-ID incident
face; cap shading is flat.

Unchanged source edges retain their IDs and seam/crease policy. Each shortened
source edge inherits its original seam and crease. Cap boundary edges are seams
with crease 1. Internal refinement edges have seam false and crease 0; cap charts
are continuous across them.

Face roles are `faces`, `modified_faces` and `bevel_faces` (every cap patch face).
Vertex role `cut_vertices` contains all new boundary and refinement vertices.
Edge roles `bevel_boundary` and `trimmed_edges` identify the cut perimeter and
shortened original edges. Document vertex and edge roles receive `vertices.` and
`edges.` prefixes. Named roles and count-checked program targets avoid persisting
generated IDs across regeneration. See the [agent guide](agent-guide.md).

The [runnable program](examples/vertex-bevel.jsonl) selects one box corner with
an inclusive `vertex_bounds` query and an exact count of one, then creates a
four-ring planar cap. Run it from the workspace root:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo run --locked --release -p mesh-cli -- run --reference < docs/examples/vertex-bevel.jsonl
```

Every response must have `ok:true`. The box has 16 faces after this example;
`beveled.bevel_faces` contains 10 faces and `beveled.vertices.cut_vertices`
contains 12 vertices. Set the `width` parameter to regenerate the corner cut.
