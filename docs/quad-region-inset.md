# Authored quad region inset

`quad_region_inset` adds spatial support rings around **several connected quads**.
It retains the original disk boundary and outside geometry, and repeats the source
quad graph on its cap. This supports eye and lip regions on curved subdivision
cages. It requires an authored layout; it does not infer anatomy or a chart.

Discover the exact direct and selection input schemas with
`{"command":"describe_operation","operation":"quad_region_inset"}`.
The [runnable scalar program](examples/quad-region-inset.jsonl) constructs four
quads, adds two spatial rings, then regenerates their depth. Run from the root:

```sh
cargo run --release --locked -p mesh-cli -- run --reference < docs/examples/quad-region-inset.jsonl
```

The direct operation is `{"kind":"quad_region_inset","parameters":{"faces":[...],"params":{...}}}`.
Its `params` has `boundary_anchor`, positive `anchor_tolerance`, and `rings`.
Each ring is an array of world-space `[x,y,z]` positions, one per source boundary
vertex. The first point corresponds to the boundary vertex uniquely identified by
the anchor; remaining points follow source face boundary winding. Every ring is
absolute, including depth. These coordinates are neither a physical width nor an
automatically computed surface offset. Coherent curvature must be authored.

Selection edits use `{"kind":"quad_region_inset","params":{...}}` on a named
face selection. Program edits use the same shape, with every coordinate and
anchor tolerance accepting a scalar literal or parameter reference, and a
count-checked face target with bounds inside `2..32`. Targets resolve again on
regeneration; no generated IDs appear in the example.

The selected patch must be one oriented edge-connected manifold quad disk with
no holes. It may contain nonplanar explicit-diagonal quads. All source and output
quads must have convex projected corners and positive triangle winding in the
source aggregate area frame. This bounds supported curvature and rejects folds.
The cap keeps exactly the selected source connectivity. Its boundary copies move
to the final ring; its interior vertices retain their original coordinates.
Interior vertex and face IDs regenerate. A narrower cap that conflicts with an
unchanged interior point rejects; author a compatible ring or use a smaller patch.

There are 1..4 rings and 2..32 selected quads. The shared audited disk constructor
allows at most 64 new guides (ring points plus source interior vertices), 64 output
quads, interior valences 3..5, 16384 total vertices, 32768 source edges and 4096
output faces. It rejects invalid winding/diagonals, local precision loss and
full-mesh intersections. Outside attachments to retiring interior vertices reject.

Attributes follow the [quad-junction](quad-junction.md) field policy: source
material/shading must be uniform; UV0, optional UV1 and colors must agree at shared
source vertices, with optional channels present on all selected faces or none.
New corner values sample the nearest source triangle at each guide. Cap fields
are sampled at their new positions rather than copied from the old boundary.
Outside faces, source boundary vertices and persistent boundary edge attributes
remain exact. Interior source seams or creases reject; newly created edges are
unmarked. Apply crease policies explicitly to the new named edge roles if needed.

`cap` contains the repeated original source quads. `band` is all ring faces,
`band_N` is one one-based ring band, and `faces`/`patch` contain all generated
faces. `edges.loop_0` and `vertices.loop_0` identify the retained boundary;
`loop_1` begins authored rings. `outer` and `inner` alias the first and last loop,
and `edges.loops` collects them. Resolve current outputs after each topology edit.
Native intent, history and abandoned transaction receipts require the appended
`quad_region_inset_v1` capability. Reference execution uses the CPU diagnostic
executor; GPU recipe execution remains separately configured.
