# Heightfields, terrain strips and rigid support

These bounded modeling tools build explicit polygon meshes. Optimization remains
paused. Topology planning, clipping and validation run on the CPU; new geometry
uses the configured recipe executor. `inspect_surface_support` is a read-only CPU
diagnostic on both reference and GPU sessions.

Discover request shapes with `schema`, `describe_operation` for `terrain_strip`,
and `describe_command` for `inspect_surface_support`. Native programs that use
these constructors require the appended `terrain_modeling_v1` capability.

## Heightfield constructor

Use program `game_surface` with a `heightfield` surface:

```json
{
  "name": "ground",
  "action": {
    "kind": "game_surface",
    "surface": {
      "kind": "heightfield",
      "size": [4, 4],
      "divisions": [2, 2],
      "heights": [0, 0.5, 0, 0, 1, 0, 0, 0.5, 0],
      "diagonal": "southwest_northeast",
      "base": -1
    },
    "origin": [0, 0, 0],
    "material": 2
  }
}
```

The XY grid is centered on the origin. Heights run across X first, then Y:
`heights[y * (nx + 1) + x]`. Each division count is 1–32. Supply exactly
`(nx + 1) * (ny + 1)` finite heights and positive finite XY dimensions.
The required diagonal is `southwest_northeast` or `southeast_northwest` for every
cell. This is a piecewise triangular surface, not a smoothed or analytic terrain.
Changing a diagonal can change the volume beneath a nonplanar cell.

Omit `base` or use null for an open sheet. A finite horizontal base strictly below
every height adds a matching triangulated bottom and perimeter walls. Face roles
are `faces`, `top`, `side`, `bottom`; vertex roles include `created`, `top`,
`bottom`, `border` and compass sides. Edge `boundary` means actual open incidence;
the top perimeter remains available through `border` and compass roles on a solid.
Top and bottom UV0 use normalized XY; walls use per-quad charts. The constructor
preserves existing geometry and attributes. Heightfield program dimensions,
heights and base accept scalar expressions; divisions and diagonals are discrete.
Ordinary mesh positions retain the existing f32 representation boundary.

## Terrain-following strips

`terrain_strip` accepts selected terrain faces and these parameters:

```json
{
  "path": [[-1.5, 0.2], [1.5, 0.2]],
  "width": 0.4,
  "thickness": 0.1,
  "vertical_offset": 0.15,
  "miter_limit": 4
}
```

The path is an open XY polyline of 2–64 stations. Width is measured across its
straight runs; miter joins use a dimensionless limit of 1–16. Reversals, collapsed
segments, folded corners and overlapping footprints reject. This first operation
does not provide rounded joins, banking, intersections or a road network.

Targets must contain 1–2048 unique upward-facing faces with at most 2048 triangles
and no overlapping XY interiors. The entire strip footprint must lie on that
target. Exact predicates and rational clipping/coverage checks preserve authored f64 target
boundaries. Shared crossings are constructed from the same rational values, then
converted to ordinary mesh coordinates and checked by precision and topology guards. Unrepresentable slivers
reject. Output is split at terrain triangle boundaries so it follows the sampled
surface between path stations. At most 16384 top triangles are allowed.
The represented top must remain one connected oriented disk with one simple
boundary before walls are added. Cracked or nonconforming tessellations reject;
the operation does not repair arbitrary terrain T-junctions. Touching target
triangles must also agree on height along their shared XY boundaries.

`vertical_offset` moves the top along world Z. Optional positive `thickness` adds
a bottom at that vertical distance and closes the boundary. Thickness is vertical,
not measured along surface normals. Source terrain remains unchanged. Face roles
are `faces` (the complete new strip), `top`, `bottom`, and `sides`.
New faces use material 0, XY UV0 on top/bottom and per-quad wall UVs; use existing
attribute edits to finish them. This is appended geometry, so source intersection
guards still apply. The example leaves its lower surface above the source terrain.

## Multi-point rigid support

```json
{
  "command": "inspect_surface_support",
  "target_selection": "ground.top",
  "params": {
    "points": [[-0.5,-0.5,0],[0.5,-0.5,0],[0.5,0.5,0],[-0.5,0.5,0]],
    "xy": [0,0],
    "yaw": 0,
    "orientation": "align_surface",
    "embedding": 0.02,
    "max_gap": 0.3,
    "max_distance": 2
  }
}
```

Supply 3–256 finite local support points. `upright` preserves world Z; `align_surface`
averages sampled terrain normals to derive one rigid frame for the whole object.
Yaw is in radians. The inspector rechecks the oriented support locations and solves
one vertical translation. It does not bend individual vertices or fit a foundation.
Targets have the same upward, single-valued bounds as strips.

The report contains `axes` as **columns**, `translation`, indexed contacts with
terrain points and signed vertical `gap`, `passed`, diagnostics and
`sampled_scope: true`. Frame values use the ordinary f32 boundary, stored as f64.
Negative gap means penetration. Nonnegative `embedding` permits a uniform downward
offset; each sample must satisfy `gap + embedding <= max_gap` and
`abs(gap) <= max_distance`. `max_distance` must be in (0, 1000000].

A passing result certifies only these support samples. It does not certify a
continuous footprint, general collision freedom or every vertex after separate
assembly arithmetic. Use actual contact vertices and independently inspect the
placed geometry when those properties matter. The response includes document ID
and revision; applying the frame is a separate assembly/client action. Invalid
targets and missed samples reject without changing the document. The Python client
provides `inspect_surface_support(target_selection, params)`.

Stylized vegetation is a separate [parameterized tree recipe](tree-controls.md)
built from existing sweeps. It is not a botanical growth or branch-union primitive.
