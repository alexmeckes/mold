# Branching quad detail graphs

`quad_detail_graph` builds sampled raised ribs and recessed channels on a connected
planar quad sheet. A connected source-edge graph can include degree-three T/Y
junctions, degree-four X junctions and closed loops connected to branches. Positive
and negative node depths let a recessed channel meet an interior raised border.
The result is one shared all-quad surface, suitable for subsequent bending, shelling
and finite subdivision when those operations' own bounds are satisfied.

This primitive uniformly refines the entire source face component and displaces its
samples along the source plane normal. Width describes the support of a blended
height field. It is not an analytic fillet radius, a rail setback, a constant-width
bevel profile or automatic quad retopology. Existing [quad bevel routes](quad-bevel-routes.md)
remain the operation for supported nonbranching rail profiles.

## Inputs and limits

Discover the authoritative request types with
`{"command":"describe_operation","operation":"quad_detail_graph"}`.
Direct model operations select `edges` and take controls in `params`:

- `width`: positive finite default support width, in model units.
- `nodes`: exactly one control for every source graph vertex. Each has `vertex`,
  signed finite `depth` and optional positive `width` override.
- `subdivisions`: even integer from 4 through 16, the number of intervals per source
  quad edge. Output size grows with its square.
- `max_displacement`: positive finite bound on authored and represented movement
  from the refined source sheet.

Select 2–64 distinct connected interior edges, supply 2–65 distinct node controls,
and include at least one degree-three or degree-four junction. Maximum graph degree
is four; the junction requirement makes a two-edge selection insufficient in practice.
The connected face component must be a consistently oriented planar disk of at most
256 ordinary convex quads, without holes or explicit diagonals. Every selected edge
has two face owners and every graph node is interior to the disk.

The existing refinement budgets also apply: source at most 4,096 faces, 16,384 vertices,
32,768 edges and 16,384 triangulated triangles; result at most 8,192 faces and 32,768
vertices/triangles. Other source, numerical and contact bounds may reject smaller
inputs. Refined quads declare explicit diagonals and undergo fold, representation and
surface-contact validation before publication. Failure publishes nothing.

## Blended shape and boundary

Each edge uses closest-segment distance. Smoothstep interpolates its endpoint widths
and depths. Inside the interpolated width, its compact weight is
`w = (1 - (distance / width)^2)^2`; outside it contributes zero. The displacement is
the weighted mean of contributing depths multiplied by `1 - product(1 - w)`.
This avoids summing overlapping ribs into unbounded heights and avoids switching
abruptly between nearest-edge depth values at junctions.

Overlapping support blends the controls, including support from nonincident graph
edges. Node depths are field controls; they are not universal exact positional pins.
Transitions depend on graph spacing, widths, node depths and refinement resolution.
Author intermediate values to distribute a channel-to-rib transition, then inspect
the finite subdivided result. No automatic fairness or absence-of-pinching guarantee
is made.

The maximum endpoint support width of each graph edge must remain clear of every
outer boundary segment. This conservative clearance check applies even when signed
depths would cancel at the boundary.

The outer boundary geometry stays fixed while its edges receive refinement samples.
Boundary topology and IDs therefore change. The raised border in the example is an
**interior graph loop**, not the sheet's outer boundary. Material, shading and
per-corner UV/color fields follow the existing face-refinement transfer; source edge
seam and crease policies propagate to their refined descendants. Unrelated face
components remain outside the selected refinement.

## Agent interfaces and continuation

Selection wrappers use a named edge selection and exactly-one-vertex named node
selections. Program edits use a count-checked edge target and separately resolved,
exactly-one-vertex targets for every node. Width, depth and displacement controls
support f64 Scalars. Resolve anchors again on regeneration; do not store generated
IDs as program dependencies.

Face roles are `faces`, `detail`, `junctions` and `transitions`. Vertex roles are
`nodes`, `junctions` and `node_N` in authored node order. Edge roles are `graph` and
`graph_N` in selected edge order. Graph roles follow exact refinement ancestry,
so nearby unrelated edges are excluded. Document selections prefix vertex and edge roles
with `vertices.` and `edges.`. Consume `faces` for whole-sheet bending or shelling;
`detail` is a sampled affected region, not a separate solid.

Native persistence and replay require `quad_detail_junctions_v1`, including retained
history and abandoned replay records. The [minimal program](examples/quad-detail-graph.jsonl)
and [branching forearm](examples/branching-forearm.jsonl) demonstrate semantic anchors,
editable parameters and subsequent operations. Runtime optimization remains paused.

## Recorded workflow

The verification report (`artifacts/quad-detail-junctions/verification.md`, archived) records
the branched forearm, independent shape and topology checks, CPU/Metal comparison,
and an abrupt-versus-distributed depth-control experiment on identical topology.
The full subdivided workflow has 8,704 quads. Several retained history states exceed
the existing 64 MiB native checkpoint limit; editable native continuation is checked
on the smaller flat graph stage. This does not change the checkpoint bound.
