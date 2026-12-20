# Rounded-edge modeling

`fillet_edges` and `fillet_network` now accept authored seams, UV1 and corner colors.
The bevel family also supports a bounded crease policy. These broaden existing
operation domains; there are no new request fields or operation names. Discover
exact shapes through `describe_operation`. Optimization remains paused.

## Fillet charts and attributes

Retained faces keep their own material, shading and chart interpolation. UV1 and
colors follow independent source stencils captured before rounded position recipes
become audited constants. At a partial chain's degree-one end, arc samples in the
end plane interpolate that original face's UV0, UV1 and color fields.

Generated cylindrical strips use profile/length UV coordinates. Generated spherical
corner patches use normalized barycentric UV coordinates when the neighborhood has
seams or relevant optional channels. Historical seamless, channel-free spherical
patches retain their original UV0 mapping. Generated UV1 equals the generated UV0
chart. Each generated patch requires all or none of its parents to carry UV1, and
independently all or none to carry colors; partial presence rejects atomically.

Generated colors use the lowest-ID incident parent chart. A strip extends its two
original endpoint colors across its circular profile; a spherical corner uses that
parent's original corner color. This deterministic ownership does not average
across seams and does not promise color continuity with every adjacent chart.
Generated material/shading retain their existing policies. Boundaries between new
charts and other charts receive seam marks; internal edges within one chart do not
receive blanket seam marks. Authored shortened seams follow exact trim ancestry.
The existing whole-mesh UV0-discontinuity scan can also mark previously unmarked
chart boundaries; this historical behavior is unchanged.

## Crease policy

The following applies to `bevel`, `bevel_edges`, `chamfer_network`, `fillet_edges`
and `fillet_network` only:

- A selected edge's crease is consumed when it is replaced by the bevel or rounded
  surface. New patch edges start with zero crease.
- Unselected source edges that shorten retain their exact authored crease value,
  including fractional sharpness. Untouched edges retain their values.
- At a trivalent affected vertex, creases are supported for one selected edge or
  all three selected edges. Any incident nonzero crease at a two-selected-edge
  junction rejects; redistribution through that miter remains unsupported.

Ancestry comes from construction stencils, independently of rounded coordinates.
There is no proximity matching or automatic crease redistribution. This policy
broadens previously rejected inputs; other rounded/bevel operations retain their
own contracts. Seam-free historical fillet chart behavior remains unchanged.

## Geometry and compatibility bounds

Fillets still require convex orthogonal supporting geometry with trivalent mesh
vertices and ordinary unholed affected faces. Partial fillets accept connected
chains/cycles with selected degree one or two and 1..16 segments. Complete networks
require all three edges at each affected vertex and 1..8 samples per quarter arc.
Their existing radius, topology, precision and intersection bounds remain in force.
The rounded surface is sampled polygonal geometry, not an analytic limit surface.
General nonorthogonal, concave and variable-radius rounded junctions are not added.

Current native snapshots retain exact mesh data; older engines may reopen snapshots
but reject regeneration of newly accepted attributed/creased edits. No native wire
capability or request shape was added. Named outputs, count-checked selections,
private previews, replay and parameter regeneration use the existing interfaces.
The separate bridge-shell precision rejection and precise-path work remain open.

## Frozen enclosure workflows

The [frozen programs](examples/rounded-edge-modeling/README.md) author material,
UV1 seams and RGBA on a box, then round either its bottom edge cycle or its complete
edge network, inset the top panel and extrude it. Radius regenerates from .125 to
.25. Independent circular/spherical coordinate gates, retained planar chart checks,
closed topology and exact fields accompany CPU/Metal mesh and export comparisons.
The driver also checks replay, preview/discard, atomic failure, undo/redo and native
reopening with continued parameter editing.

```sh
python3 scripts/verify_rounded_edge_modeling.py \
  --mode both --out artifacts/local/my-rounded-enclosures
```

Use a fresh output directory. Baseline failures and new results are kept separately;
workflow equality alone is not an independent geometric correctness proof because
both executors share the CPU planner.

Retained verification (`artifacts/rounded-edge-modeling/verification.md`, archived) records
the exact tests, executors, baseline failures and accepted frozen workflows.
