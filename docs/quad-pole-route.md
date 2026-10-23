# Atomic quad pole routes

`quad_pole_route` propagates one supported valence-three/valence-five pair along
an explicitly authored corridor of two to sixteen diagonal rotations. It reuses
[one-step pole relocation](quad-pole-relocate.md), with its compatible fields,
interior quad-star, protected-edge, convexity and collision restrictions.
No vertex moves. The patch boundary and outside faces/fields remain exact.
Sources are limited to 4,096 faces, 16,384 vertices and 16,384 represented triangles.

Discover the complete shape with
`{"command":"describe_operation","operation":"quad_pole_route"}`.
Direct input takes `edge` and `params`. A named selection or program edit consumes
exactly one seed edge. `params.steps` entries contain `endpoints`, two world-space
positions, and `rotation` (1 or 2). Each endpoint pair must uniquely identify one
edge of the evolving candidate within positive `anchor_tolerance <= 1`; endpoint
order is immaterial. The first resolved edge must equal the seed. Resolve positions
from the current revision before authoring the route. Program endpoint coordinates,
anchor tolerance and distance bound support scalar controls and regenerate together.

Every subsequent step must consume exactly the previous step's new three/five
pair. It cannot silently switch to another pole pair. Repeated pole states reject,
including a forward-and-back pair. Unsupported, ambiguous, protected or interrupted
later steps reject the entire operation before the executor receives any recipe.
There is no automatic route search, anatomical inference or partial publication.

Finite `max_distance` in `(0,1e6]` bounds each local hop. A separate conservative
bidirectional audit then compares the **original and final represented triangle
surfaces** across the complete union of touched faces. The final bound does not
sum per-step tolerances. Both audits use exact rational predicates and fixed work
and subdivision budgets; difficult uncertifiable bounds reject. They do not bound
subdivision limit surfaces or certify deformation quality. Topology planning and
audits run on the CPU; the configured executor constructs one final explicit plan.

`patch` and `path` face roles contain the final affected faces. Face provenance
unions original-source ancestors across every intermediate edit. Vertex roles
`vertices.pole_3` and `vertices.pole_5` identify the final pair;
`vertices.initial_poles` identifies the original pair, and `vertices.path` contains
all vertices that held the pair. `edges.path` contains inserted route edges still
present in the final mesh. These are set-valued roles, not ordered step records;
retired edges never appear as live outputs. Consume final roles after publication.
Native recovery requires `quad_pole_route_v1` in programs, history and replay receipts.

The [runnable example](examples/pole-route.jsonl) imports a
[two-collar source fixture](examples/pole-route-source.obj) and uses
[explicit two-step controls](examples/pole-route-params.json). It moves the pair
twice, resolves its final roles and regenerates the scalar distance bound:

```sh
cargo run --release -p mesh-cli -- run --reference < docs/examples/pole-route.jsonl
```

The fixture has a harmonic horizontal quartet and two regular surrounding collars.
Authored points `(0,1)` and `(-1,0)` are shifted to `(-0.15,1)` and `(-1.15,0)`
to keep both route hexagons strictly convex. All source, intermediate and final
quads have positive corner turns. The final three/five poles lie at `(-1.15,0)`
and `(-1,-1)` respectively; source positions and total face/edge counts stay fixed.
