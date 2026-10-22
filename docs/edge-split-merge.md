# Polygon edge splits and vertex merges

`split_edges` inserts the same shared vertices into every face incident to each
selected edge, including named hole boundaries. It changes polygon topology; it
does not triangulate the editable faces. `merge_vertices` welds an edge-connected
set of vertices to an explicit existing vertex or position. These operations are
separate from the older triangle-only midpoint `edge_collapse` operation.

Discover the direct, selection and program input shapes with
`describe_operation`, and use count-checked semantic targets in construction
programs. [The runnable example](examples/edge-split-merge.jsonl) uses semantic
edge queries, named vertex outputs and parameter regeneration. Run it from
the workspace root with `mesh-cli run --reference` for the explicit CPU executor;
omit `--reference` to request actual GPU recipe construction. Planning and final
validation run on the CPU in either case.

## Edge splits

The direct operation accepts `edges` and `fractions`. Supply 1..256 distinct
existing edge IDs and 1..32 finite fractions, strictly increasing with
`0 < t < 1`. Every fraction is measured from `PolyEdge.vertices[0]` toward
`PolyEdge.vertices[1]` in the source edge table. Resolve the source edge at the
current revision before interpreting this direction. Oppositely wound incident
faces receive the same vertices in reverse boundary order.

Each face retains its ID, material, shading, original corners and hole names.
Every new corner linearly interpolates that face's own UV0, optional UV1 and RGBA
corner values along the source segment. Adjacent face charts are independent;
splitting a seam never averages across them. Every descendant edge inherits the
source edge's seam and crease. Unaffected vertices, faces and edges retain IDs.
Named outputs are `faces` for incident faces, `vertices.inserted` for fresh
vertices, and `edges.descendants` for all resulting selected-edge segments.

Ordinary planar polygons and holes are supported. Incident explicit warped
quads are rejected because inserting corners would invalidate their stored
diagonal representation. Result rings must remain within 64 corners; source
meshes are bounded to 4096 faces, 16384 vertices and 16384 triangles, with at most
32768 result triangles. Positions are computed in f64, converted to f32 and
audited against `2e-6` times the shortest requested subsegment length. Fractions
that cannot be represented accurately at the source coordinates are rejected.

## Vertex merges

The direct operation accepts `vertices` and a tagged `target`:

```json
{"kind":"vertex","vertex":123}
```

or:

```json
{"kind":"position","position":[0,0,0]}
```

The numeric ID above illustrates the direct type only. Use revision-qualified
resolved IDs in interactive clients and semantic targets in programs. An existing
target vertex joins the weld set even when omitted from `vertices`, and retains
its ID and exact position. An explicit position retains the smallest selected
vertex ID. Supply 1..64 distinct selected vertices; the complete weld set must
contain 2..64 existing vertices connected through source edges. Position values
must be finite. `vertices.merged` names the survivor and `faces` names all affected
faces. Unrelated entity IDs survive.

Every incident ring replaces consecutive selected corners with one survivor
corner. That corner retains the target vertex's original corner values when the
target occurs in the run; otherwise it retains the corner belonging to the
smallest original vertex ID in that run. The same choice applies to UV0, UV1 and
RGBA independently in each face. Other corners, materials, shading and hole
names are preserved. No cross-face chart averaging occurs.

The operation preserves every face and hole. It rejects a ring collapsing below
three corners, a repeated nonadjacent survivor, a merge joining separate rings,
an inverted or degenerate face, nonplanarity, geometric intersections, and
nonmanifold edge or vertex fans. This permits boundary and interior polygon
edge collapses when their complete neighborhoods remain valid. Triangle edge
collapses that would remove incident triangles are intentionally outside this
operation's contract. Incident explicit warped quads are unsupported.

Removing a seam or creased edge is rejected. Rewired edges inherit their source
policies; if several old edges map to the same pair, their seam and crease values
must agree. Conflicting policies reject the whole weld. Source budgets are 4096
faces, 16384 vertices and 16384 triangles. Target coordinate resolution is audited
against the shortest surviving incident segment with a dimension-relative f32
bound; distant coordinates with insufficient local precision reject.

Both operations validate the complete candidate before publication. A failed
operation leaves its source mesh unchanged. Document previews, replay,
undo/redo and native checkpoints follow the [transaction recovery
contract](agent-guide.md#revisions-previews-and-recovery). Generated references
are revision-scoped; clients must preserve u64 IDs losslessly.
