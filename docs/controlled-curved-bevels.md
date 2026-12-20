# Controlled curved bevels and corner junctions

`bevel_quad_chain_controlled` adds variable widths and authored endings to the
[curved quad-chain bevel](curved-modeling.md#quad-chain-bevel).
`bevel_quad_corner` replaces a bounded two-edge corner with a miter or central
patch. Both are available through direct Rust operations, named selections,
parameterized programs and JSONL. Optimization remains paused.

Discover the complete contracts and API-specific schemas:

```json
{"command":"describe_operation","operation":"bevel_quad_chain_controlled"}
{"command":"describe_operation","operation":"bevel_quad_corner"}
```

Direct operations put `edges` and `params` inside `parameters`. Selection
operations put `params` beside `kind`; the selection supplies the edges. Program
edits use this same shape and resolve count-checked targets again on regeneration.
All geometric controls retain f64 values, including program Scalar expressions.
Native persistence requires append-only capability `controlled_curved_bevels_v1`,
including usage in history, replay receipts and nested body programs. The original
`bevel_quad_chain` operation retains its previous behavior and wire format.

## Widths and endings

The source must satisfy the existing quad-chain collar contract: 2..64 selected
edges, two oriented quad owners per edge, distinct owners, valence-four interior
chain vertices, simple disjoint outside rails and no selected seam or crease.
Loops require at least three edges. Outside geometry and attachments are retained.

Example selection-operation parameters:

```json
{
  "kind": "bevel_quad_chain_controlled",
  "params": {
    "profile": [[1,0],[0.25,0.25],[0,1]],
    "width": {
      "kind": "stations",
      "interpolation": "smooth_step",
      "stations": [
        {"anchor":{"kind":"vertex","vertex":"rim_start"},"width":0.1},
        {"anchor":{"kind":"vertex","vertex":"rim_end"},"width":0.2}
      ]
    },
    "ends": {"kind":"quad_transition","start_length":0.8,"end_length":0.8}
  }
}
```

Here `rim_start` and `rim_end` are existing, exactly-one-vertex named selections
on the selected chain. In direct operations their values are revision-scoped
VertexIds; in programs they are exactly-one-vertex `Target` objects. Clients must
handle u64 IDs losslessly. For regeneration, prefer semantic vertex targets over
absolute distance anchors, since upstream deformation changes chain arclength.

`width` is either `constant` with a positive finite `width`, or `stations` with
2..64 authored stations and explicit `linear` or `smooth_step` interpolation.
Each station anchors an existing source chain vertex, either by vertex target or
by `{"kind":"distance","distance":...}`. Distance is cumulative physical length
along source edges; it must uniquely match an existing station within `1e-12` times total
chain length. This operation does not insert new source stations or split outside
faces. Stations must be distinct and listed in deterministic chain order. An open
list includes both endpoints. A closed list starts at the first loop vertex and
wraps to its first width, without a duplicate endpoint.

The deterministic open-chain start is the lower-ID endpoint. A loop starts at its
lowest vertex ID, visiting its lower-ID neighbor first. Input edge order does not
change this orientation. Left and right follow incident face winding; they are
not global coordinate directions. Upstream topology changes can change orientation,
so count checks and semantic station ordering remain important.

Between neighboring controls, linear interpolation uses `t = (d-d0)/(d1-d0)`.
Smooth-step uses `3*t*t - 2*t*t*t`; it has zero derivatives at authored stations
and does not overshoot their widths. The function is sampled only at existing
source vertices. This does not imply a smooth mesh or subdivision limit surface.
All authored stations are hard constraints on the **baseline width**. The taper
envelope, when present, multiplies that baseline and can reduce actual setback at
an authored station.

| Ending | Supported construction |
| --- | --- |
| `taper` | Positive `start_length` and `end_length` in source arclength, whose sum is at most total length. Endpoints stay fixed at zero width; triangle fans join them to the sampled sections. |
| `quad_transition` | The same taper controls, with exactly three profile samples. Each pair of endpoint fan triangles is merged into one real quad, subject to quad validity. Existing outside endpoint attachments remain intact. |
| `capped` | Exactly three profile samples and no taper controls. Full-width endpoint sections receive transverse quad caps retaining the source tip. Only source-boundary endpoints with no outside face attachments are supported. |

For a tapered station at distance d on a chain of length L, actual width is
`baseline * min(d/start_length, (L-d)/end_length, 1)`.
Lengths may span several source edges; no endpoint resampling occurs. Closed
loops require `taper` with both lengths exactly zero and use the full baseline.
Other closed-loop ending choices reject. A cap or transition whose geometry
collapses, folds or intersects rejects rather than choosing another template.

Profile coefficients and physical transverse-rail setback follow the original
bevel contract. There are 2..17 monotone convex-weight samples from exactly
`[1,0]` to `[0,1]`. Every active setback is strictly less than half both source
transverse-edge lengths. Width is not a geodesic distance or fillet radius.

Existing shoulder/band material, shading, UV0, optional UV1/color and seam/crease
transfer policies apply. Caps receive deterministic unit UV charts and convex
profile colors; both source side faces are their provenance. Original outer
corners and outside fields remain unchanged. Shortened transverse edge policies
are inherited, including the cap-side descendants. Bevel-band edges are seams.

| Entity | Additional roles beyond the original chain bevel |
| --- | --- |
| Faces | `end_caps`, `transitions` |
| Vertices | `width_stations`, `start`, `end` |

`width_stations` contains the generated profile samples at authored stations,
deduplicated at collapsed tips; it is empty for constant width. `start` and `end`
contain endpoint profile vertices and are empty for loops. Face `tips` includes
taper triangles or transition quads; it is empty for full caps and loops. A
transition quad appears in both face `profile_0` and `profile_1`, since it spans
both original bands. Cap faces are in `faces` and `end_caps`, separately from
`bevel`. Vertex/edge profile roles retain their original sample-row meaning. In a quad
transition, the middle row loses its two endpoint spoke edges, so edge
`profile_1` has E-2 members while the outer rows have E each.
Document output names prefix vertex and edge roles with `vertices.` and `edges.`.

## Two-edge corner junctions

```json
{
  "kind": "bevel_quad_corner",
  "params": {
    "width": 0.2,
    "profile": [[1,0],[0.5625,0.0625],[0.25,0.25],[0.0625,0.5625],[0,1]],
    "junction": "patch"
  }
}
```

Select exactly two adjacent radial edges sharing a complete valence-four center
with four oriented quad faces and a simple eight-vertex outside boundary. The
selected edges share one inner quadrant; the opposite quadrant is the outer one.
Opposite edges, longer chains, missing sectors, triangles and arbitrary branching
networks are unsupported. Each one-edge arm tapers to its retained radial tip.
This is a local corner primitive, not a general bevel-network solver.

Within each quadrant, width determines fractions `x=width/edge_length_1` and
`y=width/edge_length_2` along its two radial edges. A bilinear sample uses weights
`[(1-x)*(1-y), x*(1-y), x*y, (1-x)*y]` on center, first radial neighbor,
opposite corner and second radial neighbor. Width must be positive, finite and
less than half every radial edge length. This radial-travel metric does not
promise constant distance from an angled or warped surface boundary.

Let C be the source center, I/O the inner/outer bilinear samples, and K_A/K_B the
two arm-side quadrant samples. A `miter` uses one shared row:
`P = C + l*(I-C) + r*(O-C)`.
A `patch` uses two rows:
`P_A = C + l*(I-C) + r*(O-C) + 0.5*(1-l-r)*(K_A-C)`, and similarly for B.
The fixed half-weight side displacement makes a bounded lens; the rows share
their endpoints and are joined by central cells. Patch requires
at least three profile samples and every intermediate `l+r < 1`, avoiding a
collapsed central row. The central end cells are triangles; internal cells are
quads. Both choices generate four replacement quad shoulders and triangular arm fans. The
full original/represented geometry audit determines whether the chosen template
is valid on the source.

All four source faces must share material, shading and optional channel presence.
Shared source colors must agree. Inner and opposite shoulders sample their own
UV0/UV1 charts bilinearly. The other two shoulders carry their own original center
UV0/UV1 to the moved corner, preserving chart ownership. Generated shared colors
use the common geometric sample. Band and patch faces get unit UV charts and
profile-weighted colors. Selected marked edges reject; outside policies remain
exact, and the two shortened unselected radial edges inherit seam/crease marks.
Shoulders record their individual source face, arm fans both adjacent source
faces, and central patch cells all four faces as provenance.

| Entity | Named roles |
| --- | --- |
| Faces | `faces`, `shoulders`, `bevel`, `tips`, `junction`, `arm_a`, `arm_b`, `profile_N` |
| Vertices | `rail_inner`, `rail_outer`, `tips`, `profile_N` |
| Edges | `rail_inner`, `rail_outer`, `tips`, `profile_N` |

The `rail_inner` and `rail_outer` vertex roles each contain one setback sample;
the corresponding edge roles each contain its two edges to the arm tips. They
do not describe the retained outside star boundary.

Face `junction` is empty for miter. Vertex `profile_N` contains one miter sample
or the one/two patch row samples; edge `profile_N` contains the connecting patch
edge when present. Face profiles address intervals, while vertex/edge profiles
address samples. Generic explicit-plan roles are available as described in the
[curved modeling guide](curved-modeling.md#precision-transactions-and-continuation).

## Bounds and validation

Both planners retain source caps of 16384 vertices, 32768 edges, 4096 faces and
16384 represented triangles. Before retiring source entities, a controlled chain
requires source vertices plus N*S <=16384 and source faces plus E*(S+1), plus two
for caps, <=4096. N is chain vertex count, E edge count and S profile sample count.
A corner conservatively requires source vertices plus 2*S <=16384 and source
faces plus 3*(S-1)+4 <=4096.

The existing precision policy is unchanged: coordinates are bounded by `1e8`
times local feature size and f32 rounding by `2e-6` times feature size, including
resulting triangle altitudes and edge lengths. Original f64 targets and represented
f32 triangles receive orientation, fold and full-mesh contact/intersection checks.
Unsupported geometry fails before document publication; failed transactions may
reserve IDs but preserve content, history and revision. These primitives do not
establish GPU scaling, cross-backend portability or analytic-surface guarantees.

## Closed shoulder workflow

The [closed shoulder example](examples/closed-shoulder-armor.jsonl) bends a
three-span quad grid through 160 degrees, adds a width/depth surface inset,
authors smooth-step width stations at semantic rim endpoints, and uses quad
transitions to retain an all-quad cage. It then applies thickness **before**
subdivision: 15 cage quads → 38 closed shell quads → 152 subdivision quads.
The coarser source and larger details keep this construction resolvable under the
unchanged precision policy; the older fine open-surface example and its documented
thin-shell rejection remain separate evidence.

The [verification driver](../scripts/verify_controlled_bevels.py) checks independent
cylindrical inset positions, interpolated rail setbacks and shell normal offsets,
plus connected oriented incidence, positive volume, regeneration, rollback,
preview/replay and native continuation. It also runs the separate
[two-edge corner example](examples/curved-bevel-corner.jsonl), switching between
patch and miter. An empty miter `junction` role is valid; resolving an empty named
selection reports the standard empty-selection error, so continue through `bevel`
or another nonempty role.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 scripts/verify_controlled_bevels.py --out artifacts/local/my-controlled-bevel-check
```

This is a bounded modeling acceptance fixture. The low-resolution cage and
concentrated end transitions remain visible after one subdivision step; it is not
an automatic production-quality shoulder asset or a smooth-limit guarantee.

Recorded workflow results and exact limits are collected in the
verification report (`artifacts/controlled-curved-bevels/verification.md`, archived).

For longer two-arm joins, actual interior station cuts and distributed quad endings,
see [connected curved bevels](connected-curved-bevels.md). Those are separate bounded
operations; the contracts in this guide remain unchanged.
