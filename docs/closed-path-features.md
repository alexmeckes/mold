# Closed planar path grooves and ribs

`closed_path_feature` edits one ordinary planar face of a closed, oriented solid.
Its cyclic centerline produces a constant-width annular groove or raised rib. The
central island stays at the original face plane and remains connected to the solid.
The operation creates an annular floor/cap, inner and outer walls, and a separate
island face for further features. It uses explicit topology construction and does
not invoke Boolean union, clipping or repair.

Discover the direct and selection schemas using
`{"command":"describe_operation","operation":"closed_path_feature"}`. Direct
operations, named selections and count-checked [program edits](parameterized-modeling.md)
are supported. Programs parameterize the frame, path coordinates, width and depth/height.

## Runnable example

From the workspace root:

```sh
cargo run --release -p mesh-cli -- run --reference < docs/examples/closed-path-features.jsonl
```

The [example](examples/closed-path-features.jsonl) cuts a rectangular perimeter
channel into a `10 × 8 × 4` box, then uses `channel.island` for an inner vent and
`vent.rim` for an inner reinforcing rib. Check every response's `ok` and the named
selection counts before dependent work. The channel floor, island and final rib cap
each contain one face. The channel has eight wall faces. Its outer rectangle is
`4.5 × 2.5`, its island is `3.5 × 1.5`, and its annular area is `6`. The final volume
is `320 - 6 × 0.5 - 1 × 0.5 × 0.25 + 0.8 × 0.15 × 0.25 = 316.905`, within represented
f32 precision. Remove `--reference` to request actual GPU execution; initialization
or execution failure does not choose a CPU fallback.

To raise a closed rib instead, use `"feature":{"kind":"rib","height":0.75}`.
The same centerline and width add volume `4.5`; the annular terminal role is `cap`.
The island still remains at the original plane.

## Geometry and bounds

- `path` contains **3..32 finite samples** with implicit last-to-first closure.
  Do not repeat the first point. Both winding directions are accepted. Straight,
  concave and explicitly sampled curved loops use the same polygonal rules.
- `corner` is explicitly **`"miter"`**. The offset support lines intersect at each
  sample. Miter displacement is limited to **four half-widths**. Round and bevel
  joins are unavailable. Sampling a curved centerline produces more miter joins,
  with flat polygonal walls; it does not request an analytic curve or round join.
- Width, depth and height are finite and positive. Zero-length edges, reversals,
  centerline self-crossings or contacts, offset collapse/reversal, crossed or touching
  offset rings, and loss of a strictly contained island reject. Features never trim
  themselves to fit.
- The outer footprint must lie strictly inside the source boundary. Existing source
  holes wholly inside the inner footprint move to the island with their names,
  boundary vertex IDs and exact corner attributes. Holes wholly outside the outer
  footprint stay on the retained rim. A hole crossing or touching either boundary,
  lying in the annulus, or enclosing the channel rejects. Existing blind vents and
  through-openings can remain inside the island.
- The source is limited to **4096 faces / 16384 triangulated triangles**. Rim and
  island each support at most **16 holes**, including the new perimeter hole on the
  rim. The new name uses **1..64 ASCII alphanumeric, `_`, `.` or `-` bytes** and must
  be unique among all holes on the original source face.
- Full spatial validation and closed-shell orientation certification reject a groove
  that reaches another solid boundary or void and a rib that contacts other geometry.
  Disconnected intersecting surfaces and inverted shells are unsupported.
- Offset construction uses f64, with f32 rounding error bounded by `2e-6` times the
  smallest width or centerline/offset edge length; local coordinate magnitudes are
  bounded by `1e8` times that scale. World ring coordinates and projected old hole
  coordinates also satisfy these bounds relative to width, depth/height and offset
  edge lengths. Unrepresentable small or distant features reject.

## Attributes and named results

The retained rim keeps the original face ID. All original vertices and unrelated
faces, edges and attributes stay unchanged. Existing hole corners transferred to the
island retain their exact UV0, UV1 and colors. New rim, island and floor/cap samples
use the source affine chart, including the source UV/color transfer residual audit.
Non-affine source charts reject. Rim, island and floor/cap inherit source material
and shading. Walls inherit material, use flat shading, perimeter/distance UV0 strips,
optional generated UV1 strips and source colors interpolated across their height.
Generated edges are seams with crease `1`.

| Role | Contents |
| --- | --- |
| `rim` | One retained source face outside the channel |
| `island` | One face at the original plane, including retained inner holes |
| `floor` | One annular floor for a groove; empty for a rib |
| `cap` | One annular cap for a rib; empty for a groove |
| `outer_walls`, `inner_walls` | N faces each for an N-sample loop |
| `walls` | All 2N wall faces |
| `faces` | Retained rim, island, floor/cap and walls |

Vertex and edge roles name the four N-vertex loops: `outer_rim`, `inner_rim`, and
`outer_floor`/`inner_floor` for grooves or `outer_cap`/`inner_cap` for ribs. Document
outputs prefix these with `vertices.` and `edges.`. All generated faces trace
provenance to the selected source face. Resolve these revision-scoped roles and check
counts; do not persist generated IDs.

Preview, atomic rejection, request replay, undo/redo and native save/load follow the
[document contract](modeling-foundation.md). CPU planning constructs recipes; the
configured executor evaluates them and CPU validation checks publication. Focused
model tests separately check analytical area/volume, winding, connectivity, concave
and sampled loops, old holes and exact attribute retention. Dedicated document tests
cover parameter regeneration and named-island continuation; dedicated GPU tests use
an actual adapter and compare constructed geometry and attributes with reference.
