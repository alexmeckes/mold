# Composable plant primitives

Three native constructors extend the existing vegetation tools:

- [Branch graphs](branch-graph.md) build one connected acyclic graph with several
  local planar forks in different 3D planes, authored section frames and optional
  terminal caps. Named open collars support later explicit connections.
- [Shaped leaves](shaped-leaves.md) use asymmetric physical margin widths and
  authored outline samples for lobes and serrations, alongside camber, curl and twist.
- [Plant rosettes](plant-rosette.md) join several pointed blades to a shared base,
  producing one connected open sheet suitable for grass tufts and broad rosettes.

Connectable collars are a composition capability: the existing `root_flare` open
collar and `curved_bridge` operation can connect to a branch graph's open terminal.
Keep a finite span between distinct boundary loops, match their counts, and supply
explicit anchors and correspondence. In program output targets, edge-role names
include the `edges.` prefix: use `edges.collar` for a root flare and
`edges.node.root.collar` for the graph. The unprefixed root-flare `collar` names
faces, so an edge-count check correctly rejects it. Coincident disconnected loops
are not a weld.
The existing bridge's precision, attribute and resource guards remain unchanged.
The [combined workflow](environment-composable-plants.md) verifies a truly closed
root-to-trunk connection for both a tree and a shrub.

Use `describe_operation` for `branch_graph`, `shaped_leaf` and `plant_rosette`.
Each has a typed direct `Operation` and independent Scalar program `Action`, with
no same-named selection mutation wrapper. Continuous values evaluate as f64;
counts, graph names, tip choices and cap flags are literal. Native files using
these operations require `composable_plants_v1`, including nested programs,
historical states and abandoned request ledgers. Existing vegetation operations
and their `vegetation_v1` contracts are unchanged.

Use named outputs and count-checked targets; entity IDs remain revision scoped.
After connecting graph and roots, a live `define_component` selection can include
all graph, flare and bridge faces for staging and assembly export. A program
replacement allocates fresh IDs; geometry and attributes can remain unchanged.
Assembly frames retain the existing f32 representation contract even though new
constructor controls are f64. Clients must handle u64 IDs without loss.

New geometry carries deterministic UV0 and explicit materials. Open leaves and
rosettes need intentional double-sided export materials; they do not provide
closed-solid volume. Leaf attachments in the demo are separate reusable scene
instances. Branch and rosette connectivity is real shared topology. No recursive
growth, automatic canopy filling, wind, terrain conformity or packed texture atlas
is implied. CPU topology planning and validation remain separate from configured
GPU recipe construction. Optimization remains paused.
