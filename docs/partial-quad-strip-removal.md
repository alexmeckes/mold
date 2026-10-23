# Partial support-row removal

`partial_quad_strip_remove` removes a bounded open support row inside a quad
cage. Select one all-quad disk containing the row and both endpoint neighborhoods.
Supply the ordered row anchors and explicit replacement connectivity, including
all-quad transitions at both ends. The operation validates the prescribed merged
core and both transitions before publication; it does not infer endpoint topology.

The direct model operation takes `faces` and `params`. The document selection form
takes the same `params` against a named face selection. Program edits use
`partial_quad_strip_remove` with `params`; every coordinate, tolerance and distance
control in `row` and `patch` accepts a scalar literal or parameter expression.
Use a count-checked face target. Discover exact schemas and constraints with
`describe_operation` before constructing a request.

`params.row` contains 4..32 distinct, ordered source vertex anchors. Each must
uniquely identify an interior vertex within `patch.anchor_tolerance`; consecutive
vertices must share an internal edge. The first and last row edges belong to the
endpoint neighborhoods. For each remaining edge, the two adjacent source quads
prescribe one merged core quad with unchanged outer positions. Authored output
must contain each prescribed quad exactly once with the same orientation. The
complete support row retires; guides cannot exactly reinsert its old positions.

`params.patch` uses the [quad patch replacement](subdivision-topology-plan.md)
contract: a unique boundary anchor, explicit interior guides and authored quad
indices. Boundary indices follow the positive oriented source boundary starting
at the anchor; subsequent indices address guides in authored order. Reference
projection and topology presets are unavailable here. New interior guides may
supply transition poles of valence three or five. Output must contain fewer faces
than the selected source disk.

`params.end_transitions` contains two nonempty lists of zero-based authored output
quad indices, in start/end order. These lists partition every non-core output
quad. Each transition must itself be an oriented manifold disk, attach to its own
core end rail, and avoid the opposite end rail. The complete output must be one
oriented manifold disk with the exact original boundary. This rejects gaps,
nonmanifold attachments, disconnected groups and T junctions rather than leaving
an unfinished endpoint. A two-row rectangular cut alone can leave odd endpoint
boundaries; enlarge the selected endpoint neighborhoods and author valid pole
transitions instead of forcing an impossible quadrangulation.

`patch.max_distance` is a positive finite world-space bound, at most `1e6`, on the
bidirectional distance between the complete represented source and replacement
triangle surfaces. The exact rational certificate uses bounded adaptive
subdivision, with depth eight and a shared 2,000,000 triangle-pair work limit.
Uncertifiable bounds reject. This is not a subdivision limit-surface guarantee.
The patch is limited to 64 source/output faces, 64 boundary samples and 64 interior
guides; source budgets and local feature-relative precision checks also apply.

Boundary vertex and edge identities, outside faces and boundary corner fields
stay exact. Material/shading must be uniform, UV1/colors all-or-none and shared
interior corner fields coherent. Retired seams or creases reject. Replacement
interior UV0/UV1/colors sample source triangles, and faces retain source ancestry.
Failures publish no geometry, selections or history changes.

Named face outputs are `faces`, `patch`, `core`, `transition_start` and
`transition_end`. Vertex outputs are `boundary`, `interior`, `poles_3`, `poles_5`;
edge outputs are `boundary` and `interior`. Document roles use the normal
`vertices.`/`edges.` prefixes. Native checkpoints require the append-only
`partial_quad_strip_remove_v1` capability, including retained history and receipts.

## Reusable endpoint template

The [source OBJ](examples/partial-strip-source.obj),
[authored parameters](examples/partial-strip-params.json) and
[complete JSONL session](examples/partial-quad-strip-removal.jsonl) provide a reusable
5-by-4 chart. Run from the workspace root:

```sh
cargo run --release -p mesh-cli -- run --reference < docs/examples/partial-quad-strip-removal.jsonl
```

The source has twenty quads. The local row has anchors `(1,2,0)` through
`(4,2,0)`. The replacement has eighteen quads: one merged core, ten start-transition
quads and seven end-transition quads. It retires all four original row vertices,
introduces ten authored interior guides and preserves all eighteen disk boundary
vertices. Both transition groups are complete all-quad disks; no endpoint is left
for a later repair operation. The fixture uses a conservative `max_distance:0.1`
world-unit certificate; its source and output both occupy the same plane.

Reuse this connectivity for a compatible cage by mapping the source chart,
`row`, `patch.boundary_anchor` and `patch.interior_points` through the same
orientation-preserving coordinate map. Keep the authored quad indices and endpoint
index lists. Scale anchor tolerance and distance bounds to the asset's world
units. For curved mappings, each prescribed core corner must map to the exact
source outer-corner position, and the complete represented output must pass the
same geometry, topology, precision and surface-distance checks. An incompatible
map rejects rather than modifying the requested connectivity. This template is a
bounded construction aid, not a promise that every curved cheek or arbitrary row
has the same valid endpoint layout.

## Generated and solved five-by-four template

`solved_partial_quad_strip_remove` generates the eighteen-quad replacement for
one oriented five-by-four source grid (twenty quads). It needs no authored quad
indices or interior guides. Use the [source cage](examples/partial-strip-source.obj)
and [solved parameters](examples/partial-strip-solved-params.json), or run the
[complete generated-removal session](examples/solved-partial-quad-strip-removal.jsonl).
`boundary_anchor` identifies the lower-left corner in the source winding: the
boundary then runs five bottom edges, four right, five top and four left edges.
`row` identifies the four interior vertices of the middle row, left to right.
The complete source adjacency must match this grid; rotated anchors only work
when they preserve its five-by-four dimensions and row orientation.

The generated layout retains the four core rail corners at their exact source
positions and solves six transition interior positions using uniform graph
harmonic placement with the boundary fixed. `iterations` is 1..4096;
`tolerance` is the maximum represented graph residual divided by the shortest
boundary edge, in (0,1]. An insufficient iteration budget rejects. The inherited
`max_distance` certificate covers both complete represented triangle surfaces.
Nonplanar, folded, intersecting, incompatible-field or protected-edge candidates
can reject even after the harmonic solve converges. This is one bounded template,
not a general strip-layout inference or automatic quad retopology system.

Direct operations use `faces` plus `params`; selection edits use `params` with a
named twenty-face selection. Program edits use a count-checked twenty-face target
and scalar `boundary_anchor`, `anchor_tolerance`, `row`, `tolerance` and
`max_distance`; `iterations` remains an integer. Outputs match the authored
operation, including `core`, `transition_start`, `transition_end`, `patch`, and
boundary/interior/pole roles. Native replay requires
`solved_partial_quad_strip_remove_v1`.
