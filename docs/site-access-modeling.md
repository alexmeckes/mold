# Site access and earthworks

`terrain_corridor`, `terrain_earthwork`, `retaining_wall` and `stairs` provide
bounded route, excavation and access geometry. Discover each operation with
`describe_operation` before constructing requests; `schema` includes its direct,
selection and program types. The [access workflow](environment-access.md) composes
these controls. [Terrain site modeling](terrain-site-modeling.md) documents the
underlying grading and network contracts.

The first three operations target 1–2,048 current, unique upward terrain faces.
Select only the top surface, with one height at each XY point. Earthwork and wall
inputs require triangle faces; the corridor uses the network terrain adapter.
Selected faces may contain at most 2,048 represented triangles. Their complete
projected footprint must be covered by the selected terrain.
Earthwork additionally requires one connected terrain disk. Stairs construct an
independent solid without a terrain selection.

CPU planning performs clipping, topology construction and rational predicates.
The configured CPU reference or GPU executor evaluates construction recipes;
CPU validation gates publication. GPU execution does not move these planning
algorithms onto the GPU. Optimization remains paused.

## Elevation-controlled corridor

`TerrainCorridorParams` contains `network: TerrainNetworkParams` and
`elevations: Vec<f64>`. The elevation list must match network node order exactly.
Each height is an absolute centerline elevation before the profile and
`network.vertical_offset` are added. Terrain supplies coverage and triangle cuts;
its relief is not added to the route height.

A straight span linearly joins authored station heights and full widths. Profile
knots supply vertical offsets at transverse fractions. Thus a crown with a
nonzero zero-fraction height also raises the actual centerline above the supplied
elevation. Distances across the route and its thickness are horizontal and
vertical distances respectively, not distances along a terrain normal.

The graph is one open chain of 2–16 nodes with `nodes.len()-1` unique edges.
`junction` must be null. Edge lengths must exceed 1e-8. Edges use authored node indices, not mesh IDs. Chains
traverse from the lowest-index end node; positive profile fractions are left of
that traversal. Profile knots number 3–9, strictly increase from -1 to 1 and
include an exact zero fraction. All controls must be finite; widths and optional
thickness are positive.

Nonstraight interior nodes require explicit `turn: {"radius": ..., "segments": ...}`.
The circular centerline radius exceeds half the node width, segments number
1–16, and turn magnitude is above 1e-6 radians and at most 150 degrees. Adjacent
spans must accommodate their trims. Incoming and outgoing trim-point heights
come from the neighboring authored straight grades. Sampled arc heights
interpolate between those trim endpoints; the original corner elevation need
not occur on the trimmed arc. The node width applies throughout that arc.
The result has at most 96 stations and 1,024 footprint triangles; generated top
triangles are bounded to 16,384. Overlap, folded sections and grazing fragments
reject.

For example, these `params` describe a rising, widening sheet:

```json
{
  "network": {
    "nodes": [
      {"point": [-2, 0], "width": 0.5, "turn": null},
      {"point": [2, 0], "width": 1, "turn": null}
    ],
    "edges": [[0, 1]],
    "profile": [
      {"fraction": -1, "height": 0},
      {"fraction": 0, "height": 0},
      {"fraction": 1, "height": 0}
    ],
    "vertical_offset": 0,
    "thickness": null,
    "junction": null
  },
  "elevations": [1, 2]
}
```

A positive `thickness` adds a bottom vertically below the top and closes the
boundary. The source terrain's coordinates, topology and attributes are retained.
The route is a separate appended body or sheet; it does not excavate terrain.
New faces have material 0 and flat shading. Top UV0 uses world XY, bottom UV0
reverses its corresponding top corners, and side UV0 uses unit quads. New
UV1/colors are absent. Assign those fields downstream when needed.

Roles are `faces`, `top`, `arms`, `junction`, `bottom` and `sides`. `junction` is
empty; `bottom` and `sides` are empty for a sheet. `vertical_offset` moves both
skins and can stage construction clear of existing geometry before assembly
placement.

## Explicit terrain cut and fill

`TerrainEarthworkParams` contains `footprint`, `transition`, `target_triangles`
and `max_displacement`. The inner footprint and outer transition are strictly
convex CCW polygons of 3–16 corners, with matching counts and corresponding
nonfolding annulus corners. The footprint is strictly inside the outer loop.

The target consists of 1–128 finite, positive CCW XYZ triangles. Their XY domains
must exactly partition the footprint without gaps or area overlap. Heights are
absolute. Shared vertices and vertices on another target triangle must agree in
height, including T junctions. Every footprint corner must occur as a target
vertex. Additional vertices on a footprint edge must match the linear height
between its endpoint controls, since the annulus uses that edge's endpoint
heights. Author a connected disk without holes or independent overlapping layers.

Inside the footprint, the terrain follows the piecewise linear target. Annulus
triangles carry weight one on the inner edge and zero on the outer edge. They
interpolate the inner target heights toward zero and combine that field with
`(1-weight) * original_terrain_height`. Generated vertices sample this field;
the published transition consists of ordinary triangles. It is not an analytic
smooth blend. Terrain at the outer boundary and outside it retains its original
height. Unaffected source vertex coordinates remain exact.

These `params` excavate a sloping rectangular channel from flat terrain:

```json
{
  "footprint": [[-2, -0.5], [2, -0.5], [2, 0.5], [-2, 0.5]],
  "transition": [[-3, -1.5], [3, -1.5], [3, 1.5], [-3, 1.5]],
  "target_triangles": [
    [[-2, -0.5, -0.75], [2, -0.5, -0.25], [2, 0.5, -0.25]],
    [[-2, -0.5, -0.75], [2, 0.5, -0.25], [-2, 0.5, -0.75]]
  ],
  "max_displacement": 1
}
```

`max_displacement` is a strict positive vertical bound no larger than 1e6.
Both authored generated points and published f32 points are checked against the
original terrain. A rounding overshoot rejects; the guard is not expanded.
Bounds include 8,192 cut regions, 8,192 generated vertices and 16,384 generated
faces. The same topology and neighboring-face guards as `terrain_grade` apply.

Roles `pad`, `transition` and `outside` partition `faces`, the selected top
surface after replacement. Material, shading and corner UV0/UV1/colors transfer
from source triangles; split seam/crease segments retain authored fields.
Conforming shared edges can replace neighboring faces while preserving their
native triangle interpolation. Affected neighboring faces with holes reject;
unrelated holed faces remain unchanged. Outside heights and fields are preserved,
but clipping or neighbor conformance can subdivide faces and retire their IDs.
Resolve downstream selections from current outputs or live components.

## Retaining walls

`RetainingWallParams` contains an open XY `path`, full `thickness`,
`top_elevations`, `top_mode`, `vertical_offset` and `material`. A path has 2–32
finite points and positive-length segments. It forms a simple mitered footprint;
reversals, overlaps, folds and miters longer than ten half-widths reject.

With `top_mode: "sloped"`, supply one absolute top elevation per path point.
Each transverse station has its corresponding height and each segment is
triangulated between stations. With `top_mode: "stepped"`, supply one elevation
per segment; constant-height tops meet through vertical step faces. The bottom
follows exact cuts of the represented terrain. The top must remain strictly
above that bottom throughout every clipped piece. `vertical_offset` translates
both skins after this check; it is a staging offset, not extra wall height.

```json
{
  "path": [[-2, 0], [0, 0], [2, 1]],
  "thickness": 0.5,
  "top_elevations": [2, 3],
  "top_mode": "stepped",
  "vertical_offset": 5,
  "material": 4
}
```

The wall is an appended closed body, with source terrain unchanged. Terrain cuts
and shared step columns are welded within the wall. Top skins are bounded to
16,384 triangles and total generated faces to 32,768. Roles are `faces`, `top`,
`bottom` and `sides`; step faces belong to `sides`. Generated faces are flat,
use the requested material and zero UV0, and have no UV1/colors. Source fields
are preserved rather than copied onto the wall.

## Straight stairs with landings

`StairsParams` contains XY `origin`, XY `direction`, `start_elevation`,
`end_elevation`, full `width`, integer `riser_count`, `tread_depth`,
`bottom_elevation`, positive `start_landing` and `end_landing` lengths, and
`material`. Direction is normalized and must be finite and nonzero. Origin is
the center of the near edge of the lower landing. Positive travel follows the
direction; width extends equally on its two sides.

There are 1–29 ascending equal risers. End elevation exceeds start elevation,
and bottom elevation lies strictly below start elevation. Width, tread depth
and both landing lengths are strictly positive. Each riser has one following
tread; the final tread and end landing are separate faces at the exact authored
end elevation. Total horizontal run is
`start_landing + riser_count*tread_depth + end_landing`. Riser height is
`(end_elevation-start_elevation)/riser_count`.

This is a complete direct-operation value, requiring no selection:

```json
{
  "kind": "stairs",
  "parameters": {
    "params": {
      "origin": [0, 0], "direction": [1, 0],
      "start_elevation": 1, "end_elevation": 3,
      "width": 2, "riser_count": 4, "tread_depth": 0.5,
      "bottom_elevation": 0, "start_landing": 1, "end_landing": 1,
      "material": 3
    }
  }
}
```

The result is one closed solid with level treads/landings, vertical risers,
planar side contours and a horizontal bottom. Roles are `faces`, `treads`,
`risers`, `landings`, `sides` and `bottom`. There are exactly `riser_count`
tread and riser faces, two landing faces, four side faces and one bottom face.
Generated faces are flat, use the requested material and zero UV0, and have no
UV1/colors. Existing source geometry and fields remain unchanged. Stairs do not
automatically derive terrain support, a foundation or their connection to a
building; author matching elevations and inspect assembled contact separately.

## Direct, selection and Scalar program shapes

Direct operations have `kind` plus `parameters`. For corridor, earthwork and
wall, `parameters` contains `faces` and `params`; `faces` are current
revision-scoped u64 face IDs. Selection operations instead use
`{"kind":"terrain_earthwork","params":...}` against a named face selection.
Use lossless u64 handling in clients and count-check the selected terrain.

Program terrain operations are `edit` actions with a face target and
`operation: {"kind": ..., "params": ...}`. For example, this step targets exactly
eight faces from an earlier heightfield and uses the corridor params above:

```json
{
  "name": "route",
  "action": {
    "kind": "edit",
    "target": {
      "source": {"kind": "output", "step": "terrain", "role": "top"},
      "entity_kind": "face", "min_count": 8, "max_count": 8
    },
    "operation": {
      "kind": "terrain_corridor",
      "params": {
        "network": {
          "nodes": [
            {"point": [-2, 0], "width": 0.5, "turn": null},
            {"point": [2, 0], "width": 1, "turn": null}
          ],
          "edges": [[0, 1]],
          "profile": [
            {"fraction": -1, "height": 0},
            {"fraction": 0, "height": 0},
            {"fraction": 1, "height": 0}
          ],
          "vertical_offset": 0, "thickness": null, "junction": null
        },
        "elevations": [1, {"parameter": "arrival", "scale": 1, "offset": 0}]
      }
    }
  }
}
```

Define `arrival` in the enclosing version-1 program's parameters, for example
`"arrival": {"value": 2, "min": 1.5, "max": 2.5}`. Earthwork and wall use the
same edit wrapper with their respective params. Stairs are an independent program
action, `{"kind":"stairs","params":...}`, rather than an edit. Continuous
numeric controls use Scalar literals or parameter expressions evaluated as f64.
Node indices, segment counts, riser counts and material IDs remain integers.
Named outputs are resolved afresh on regeneration.

## Precision, publication and recovery

These are ordinary mesh operations: authored controls and Scalar arithmetic
remain f64, rational clipping retains exact authored domains, and stored mesh
positions are f32. Final planarity, orientation, collision, coverage and resource
checks still apply. Arbitrary directions, very large origins, tiny dimensions or
nearly coincident boundaries can fail represented geometry validation. Distinct
authored controls collapsing to one represented coordinate reject; controls are
not snapped or rounded to obtain acceptance. These operations do not use the
separate precise-document representation.

Separate appended solids may need a construction offset and assembly placement
to avoid prohibited coincident source contacts. Such placement does not weld
bodies or cut terrain. Inspect the final assembly and use earthwork explicitly
where terrain must meet a route or recessed footprint.

All four operations use native capability `site_access_v1`. Document transactions,
previews, replay and native program regeneration use the existing atomic
publication path. [Current-state checkpoints](current-state-checkpoints.md)
retain current content while explicitly retiring saved historical replay. No
CPU/GPU equivalence, workflow acceptance or performance claim follows merely
from the API description; use exact executor-labeled workflow reports for those
claims.
