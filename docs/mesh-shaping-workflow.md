# Editable grip, curved guard and hollow socket

The construction program (`artifacts/mesh-shaping/program.json`, archived) exercises all four
[mesh shaping operations](README.md#modeling-contracts) in a small game-modeling fixture.
It creates a solid grip with an attached curved guard and a separate hollow socket.
The guard has an open end; the socket is deliberately separated by a gap. This is a
modeling example with editable geometry, not a finished game asset.

## Construction and parameters

The heel starts with uneven collinear samples. `space_loop` redistributes its three
edges along the original path, with both chain endpoints pinned automatically.
`spin_extrude` extends an existing grip edge through fourteen rotation segments,
sharing its root vertices with the grip. Solidify closes the whole grip/guard
component; explicit triangulation permits subsequent three-dimensional vertex
normal offsets without silently warping ordinary polygons.

`shrink_fatten` moves all 72 grip vertices along angle-weighted source normals.
A sixteen-corner socket blank is circularized, inset, opened by deleting its center,
and solidified into a genuine annular component. The finished surface carries UV0,
UV1, corner colors and separate grip/socket materials.

| Parameter | Default | Verified regeneration | Meaning |
| --- | --- | --- | --- |
| `spacing_strength` | 0.75 | 1 | Blend toward equal source-arc heel samples |
| `guard_angle` | 140 degrees | 150 degrees | Attached boundary rotation |
| `grip_fatten` | 0.1 | 0.12 | Signed angle-weighted vertex offset |
| `socket_radius` | 0.4 | 0.34 | Circularized outer radius |

Parameter ranges are input bounds, not a guarantee that every combination creates
valid geometry. Feature-relative f32 precision, collision and topology checks still
apply. In particular, very small offsets at this placement can reject rather than
publish imprecise motion. Regeneration resolves every semantic target again; the
program stores no generated numeric IDs.

Named outputs include `heel_spacing.vertices.pins`, `guard.edges.frontier`,
`grip_fatten.vertices.moved` and `socket_round.vertices.moved`. Face counts are
checked inside program dependencies. The fixture has 136 vertices, 338 edges,
204 logical faces and 268 represented triangles, with two closed components.
The grip/guard has Euler characteristic 2; the open-aperture socket has Euler
characteristic 0.

## Verification and reproduction

The verification driver (`artifacts/mesh-shaping/verify.py`, archived) checks independently
calculated heel and spin sample positions, the uninflated shell volume, normal
offset targets, socket radii and annulus volume. It checks manifold winding,
component topology, attached attributes, private preview, replay, rejected
regeneration, undo/redo and native continuation. The native continuation comparison
ignores newly allocated IDs while preserving the attributed geometric graph.

The recorded verification (`artifacts/mesh-shaping/verification.md`, archived) includes the
passing workflow report (`artifacts/mesh-shaping/verified/report.json`, archived), exact
CPU/Metal mesh comparisons, validated GLB exports and
isometric view (`artifacts/mesh-shaping/verified/grip-isometric.png`, archived).

Run in a fresh output directory from the workspace root:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 artifacts/mesh-shaping/verify.py --out artifacts/local/my-mesh-shaping-check
```

The driver requires both the explicit reference executor and a real GPU adapter;
it does not substitute reference execution for GPU failure. Topology planning and
publication validation remain CPU work. The [individual operation guides](README.md#modeling-contracts)
state their geometry and attribute contracts. Optimization remains paused.
