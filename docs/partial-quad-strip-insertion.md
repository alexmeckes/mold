# Local support-row insertion

`solved_partial_quad_strip_insert` adds a short support row to two adjacent quads.
The source is one oriented two-quad disk with six boundary vertices. A world-space
`boundary_anchor` uniquely matches one endpoint of its shared edge, within positive
`anchor_tolerance`. No connectivity arrays or interior guides are required.

Orient the source faces as `[a,b,c,d]` and `[b,a,e,f]`, where `a` is the anchor.
The template creates `[a,u,c,d]`, `[u,v,b,c]`, `[b,v,e,f]`, `[v,u,a,e]`.
It solves the two interior vertices with the fixed graph harmonic stencils
`u=(3a+3c+b+e)/8` and `v=(a+c+3b+3e)/8`. Placement evaluates in f64, then
checks the local dimension-relative f32 representation bound. Both new vertices
have valence three; the retained `c` and `e` gain one incident edge. Existing
boundary/outside vertices and edges remain exact. The existing shared edge retires.

This adds two quads and two interior vertices. The ordered row `[a,u,v,b]` is open,
with retained boundary endpoints and two one-quad endpoint transitions. It is a
short local insertion suitable for an explicitly chosen eyelid or lip neighborhood;
it does not discover anatomy, propagate a longer strip, or loop the whole mesh.
The two original quads are reshaped inside the fixed boundary rather than merely
subdivided along their original shared edge.

`max_distance` must be finite in `(0,1e6]`. It conservatively bounds both directions
between the complete represented source and replacement triangle surfaces, using
`quad_patch_replace`'s exact rational audit and bounded work. Curved or skewed
neighborhoods can reject for convexity, folding, global mesh validation, numerical
precision, or an uncertifiable distance bound. No planar or analytic-surface
preservation is implied for curved input.

UV0, optional UV1 and colors sample the source surface; exact boundary fields,
uniform material and shading, and outside faces remain intact. Field seams,
incompatible material/shading and protected retired seams/creases reject.

Named face outputs are `patch`, `faces`, `core` (two faces), `transition_start`
and `transition_end` (one each). Vertex roles include ordered `row`, `interior`,
`boundary`, `poles_3`, `poles_5`; edge roles include ordered `row`, `interior`,
`boundary`. Resolve `vertices.row` and `edges.row` after publication.

The general `partial_quad_strip_insert` accepts a bounded explicit authored patch
and 4..32 ordered row anchors. Intermediate anchors must identify newly positioned
interior guides. Endpoints may be preserved boundary vertices. Each central row
edge must have a distinct oriented two-quad core pair; continuous outer rails must
be disjoint from intermediate row vertices. Two nonempty output face-index groups
partition all remaining faces, each forming an endpoint disk attached to both split
edges at its own end only. Output face count must increase. This is an authored
local connectivity tool, not an automatic continuation solver.

Both forms expose direct Rust, named face selection, scalar program and JSONL APIs.
The solved selection form is:

```json
{"kind":"solved_partial_quad_strip_insert","params":{"boundary_anchor":[0,0,0],"anchor_tolerance":0.0001,"max_distance":0.1}}
```

Programs use the same `params` with scalar expressions for the three controls and
an independently count-checked face `target`. Generated IDs must not be stored as
program dependencies. Native checkpoints require `partial_quad_strip_insert_v1`
for either operation, including history and receipt ledgers.

Run [the selection and scalar-program example](examples/partial-quad-strip-insertion.jsonl)
from the workspace root with `mesh-cli run --reference`. Its source is
[a two-quad fixture](examples/partial-row-insert-source.obj).
