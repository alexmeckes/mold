# Generated support strips and physical row profiles

These operations edit explicitly chosen local quad neighborhoods. They do not
infer eyelids, lips or anatomy, and do not traverse a loop around the entire mesh.
The existing two-face `solved_partial_quad_strip_insert` contract is unchanged.

## Generate a longer row

`solved_quad_strip_insert` takes 3..16 distinct faces forming one regular,
one-face-wide open quad strip. The selected face adjacency must form a path;
all selected vertices are on the disk boundary. Four strip corners have local
boundary valence two; all other selected boundary vertices have valence three.
Branching strips, interior source vertices, holes and nonquads reject.

`start_anchor` and `end_anchor` identify source boundary vertices within positive
finite `anchor_tolerance`. They lie one boundary edge inward from opposite endcaps,
on opposite rails. They divide the oriented patch boundary into equal edge spans.
The operation resolves orientation automatically; no connectivity arrays or interior
guides are required. For a four-by-one planar strip with vertices `[x,y,0]` at
integer `x=0..4`, `y=0..1`, put those faces in a named selection and use this
selection operation:

```json
{"kind":"solved_quad_strip_insert","params":{"start_anchor":[1,0,0],"end_anchor":[3,1,0],"anchor_tolerance":0.00001,"max_distance":0.1}}
```

For `n` source quads, the result has `2n` quads and `n` new interior vertices.
The ordered row is `[start,new_0,...,new_(n-1),end]`, with `n+1` edges.
Its endpoint transition disks contain one quad each; the remaining `2(n-1)`
faces form the regular core. New end-row vertices have valence three, middle
row vertices have valence four. Two retained strip corners gain one incident
edge; on a regular closed cage these become valence-five poles. Pole roles
from the patch engine describe new interior vertices, not retained boundary poles.

Placement solves a fixed-boundary uniform graph Dirichlet system in f64.
For the planar four-face example, the four new points are
`[6/7,1/2,0]`, `[11/7,1/2,0]`, `[17/7,1/2,0]`, `[22/7,1/2,0]`, represented in f32.
All original source vertices, boundary edges and outside faces remain exact.
The source's internal strip edges retire. Interior connectivity and positions
are reshaped; this is not a subdivision retaining every original internal edge.

UV0, optional UV1 and colors sample coherent source fields. Materials and shading
must be uniform. Incompatible corner fields and protected retired seams/creases
reject. Boundary/outside fields remain exact. Face ancestry records the selected
source patch. Resolve new outputs after replacement.

Face roles: `faces`, `patch`, `core`, `transition_start`, `transition_end`.
Vertex roles include ordered `row`, `interior`, `boundary`, `poles_3`, `poles_5`;
edge roles include ordered `row`, `interior`, `boundary`. In document APIs these
become `prefix.vertices.row`, `prefix.edges.row`, and so on.

## Profile spacing along an existing row

`profile_quad_row` takes 3..33 distinct edges forming a connected open path.
`start_anchor` orders the path. Endpoints are pinned automatically;
optional `pin_anchors` retain distinct interior landmarks. Every anchor must
resolve uniquely within `anchor_tolerance` on its eligible vertex set.

Each unpinned row vertex needs one explicit rail:

```json
{"vertex_anchor":[0.857142857,0.5,0],"toward_anchor":[0,1,0]}
```

The rail target must be an adjacent vertex outside the selected row. Rails must
cover every unpinned interior vertex exactly once; pinned vertices must not have
rails. Different vertices may select different rail directions. Targets stay fixed.

`profile` contains 2..32 `{at,distance}` samples. `at` strictly increases from zero
to one. `distance` is a nonnegative physical world-space advance along the frozen
rail segment, rather than the uniform fraction used by `curved_edge_slide`.
For source cumulative row arclength `s_i`, total length `L` and pinned landmark
arclengths `s_p`, the effective advance is:

```text
u_i = s_i / L
D_i = piecewise_linear_profile(u_i)
if taper_length > 0:
    D_i *= min(1, min_pinned(abs(s_i - s_p)) / taper_length)
target_i = source_i + D_i * unit(source_rail_target_i - source_i)
```

`taper_length=0` disables attenuation. Both profile interpolation and taper use the
frozen source row, including physical arclength distance to internal pinned landmarks.
Pins remain exactly fixed regardless of sampled values. This is neither geodesic
surface width nor a projection to an analytic surface. Moving along a rail reshapes
adjacent represented faces; the operation certifies that changed surface separately.

Every advance must remain below `rail_length*(1-1e-6)`. At least one represented
vertex must move. Samples and taper are finite and bounded by `1e6`. Output preserves
all topology, IDs, corner fields, face diagonals, materials, shading and seam/crease
metadata exactly. Unselected and pinned positions remain exact. Ordinary source
quads retain their planarity requirement; warped quads retain their explicit diagonal.

Face role `faces` contains affected faces. Vertex roles are `row`, `moved`,
`pinned`; `row` vertices and edges follow the path order. `moved` includes only vertices whose
represented positions changed. Face provenance maps each affected face to itself.

## Bounds and replay

Both operations validate source meshes up to 4096 faces, 16384 vertices,
16384 triangles and 32768 edges. A spacing profile affects at most 256 faces.
Source, ideal target and represented candidate geometry must satisfy local edge/
triangle-altitude bounds: f32 placement error at most `2e-6` of local feature scale
and coordinate conditioning at most `1e8`. Triangle reversal, collapse, invalid
quads or global intersections reject atomically. Curved or strongly skewed strips
can reject even if the corresponding planar template succeeds.

Both require positive finite `max_distance<=1e6`. The complete source/candidate
represented triangle surfaces are bounded in both directions by the conservative
exact rational `quad_patch_replace` audit, with depth-eight and shared 2,000,000
triangle-pair work limits. Failure to certify rejects; this is not a sampled test.
For spacing, the surface comparison covers all incident affected faces.

Direct Rust, named selection, scalar program and JSONL APIs are available. Program
controls use `Scalar` for anchors, anchor tolerance, sample coordinates/distances,
taper length and surface bound. Use count-checked face targets for insertion and
edge targets for profiles. Geometric anchors resolve afresh on regeneration; changing
upstream geometry may require updated anchors. Generated numeric IDs are never valid
persistent program dependencies. Native replay requires `quad_support_rows_v1`,
including current state, history and retained receipts.

Run [the direct selection example](examples/quad-support-rows.jsonl) or
[the scalar regeneration example](examples/quad-support-rows-program.jsonl) from the
workspace root with `mesh-cli run --reference`. They use a
[four-quad source strip](examples/quad-support-strip.obj). The latter embeds the
[reusable program definition](examples/quad-support-rows-program.json), with a
nonuniform physical profile, nonzero taper and one pinned interior landmark.
