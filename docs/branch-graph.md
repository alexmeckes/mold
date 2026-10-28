# Named 3D branch graphs and terminal collars

`branch_graph` appends one connected sampled branch surface from an explicitly
named acyclic graph. Its forks share topology with their connecting stems. This
extends the separate [single planar Y constructor](branch-network.md) without
changing that operation. It supports several forks in different planes and
individually open or capped terminals. It is a bounded authored constructor, not
a recursive growth model, arbitrary tube Boolean union, or smooth-limit surface.
Optimization remains paused.

Discover the exact request with `describe_operation` before constructing requests.
All positions, radii and frame guides remain f64 through planning and Scalar
program controls. Generated geometry uses ordinary f32 representation.

## Graph and station controls

`BranchGraphParams` contains `nodes`, `edges`, `radial_segments`,
`collar_segments` and `material`.

Each `BranchGraphNode` has a unique `name`, `position: [x,y,z]`, and either:

- `kind: "fork"`, `normal: [x,y,z]`, and positive `radius`;
- `kind: "terminal"`, positive `radius`, and `cap: true` or `false`.

Names are 1–32 ASCII letters, digits or underscores. A fork has exactly three
incident edges; a terminal has exactly one. The complete graph must be connected
and acyclic. Each edge has its own unique name, named `start` and `end` nodes,
and 2–32 `stations`. Every station has a finite world `center: [x,y,z]`, positive
`radius`, and nonzero `up: [x,y,z]` frame guide. Edges are sampled centerline
polylines, not cubic controls or automatically resampled curves.

A terminal's endpoint station must exactly equal its node position and radius.
At a fork, the endpoint station is a **mouth**, separate from the fork center:
its radius equals the fork radius exactly, and its guide equals the authored
fork normal exactly. Its center lies in the authored fork plane, at least twice
the radius from the fork center. The next station away from the fork must lie
exactly on the same radial line, in the forward direction. These equalities and
planarity/collinearity tests use the original f64 values as exact dyadics; nearly
matching controls reject instead of being projected, rounded or snapped.

Each fork's three rays must form three distinct sectors, each strictly below
180 degrees. Different forks may have different plane normals. A connecting edge
can leave one local plane, bend and change its section frame in 3D before reaching
the next local plane. Positive station radii may widen or taper. Successive
nonzero centerline segment directions must have positive dot product.

## Frames, fork topology and terminal composition

The first and last tangents follow their endpoint spans; a fork endpoint uses its
radial ray, directed consistently along the edge. Interior tangents follow the
chord between neighboring stations. At each ordinary station, the `up` guide is
normalized and projected perpendicular to that tangent, then normalized again.
The perpendicular projection must exceed 1e-8 of the guide length. This is an
explicit frame-guide interpretation; station positions are never projected.
The circular polygon starts along this radial guide; its second radial direction
is tangent cross guide. Adjacent station rings use deterministic angular corner
correspondence. Supply intermediate guides when changing frame twist over a stem.

A fork has two common poles along its normal and three sampled semicircular
half-seams toward neighboring ray bisectors. Three collars interpolate from
pairs of these shared half-seams to the mouth rings. Every seam is referenced by
both neighboring collars with opposite edge orientation. Connecting stems reuse
those mouth vertex IDs, including the reversed angular order required at an
edge's end fork. The result is one coherent graph surface, not independent
intersecting Y solids.

A capped terminal has a fan of triangles. An open terminal has precisely its
one exposed polygonal collar. Use the named collar edges or vertices for
count-checked existing boundary/bridge operations, for example connecting an open
root to a separately authored root-flare top with the same radial count. Assembly
placement alone does not weld collars; an explicit bridge is required to make
that connection shared topology. Correspondence and anchors remain explicit.

## Named roles

The global face roles are `faces`, `junctions`, `branches`, and `caps`.
Additional face roles are `edge.EDGE.sides`, `node.NODE.port.EDGE` for each fork
collar, and `node.NODE.cap` for terminals. An open terminal has an empty cap role.

Vertex roles `edge.EDGE.station_I` identify all authored section rings.
`node.NODE.poles` identifies each fork's two shared poles.
Vertex and edge roles `node.NODE.port.EDGE` identify fork mouth rings;
`node.NODE.collar` identifies a terminal's ring, whether open or capped.
Edge roles `node.NODE.seam_I` identify the three shared half-seams in angular
order. Terminal collar order is outward from the graph, including the reversed
order at an edge's start. Generated numeric IDs are revision scoped; use named,
count-checked targets when composing edits. Rust plan role maps use the raw names
above; program/JSON output targets qualify edge and vertex roles, for example
`edges.node.root.collar` and `vertices.node.root.collar`.

New faces use the explicit material and deterministic UV0 charts: radial fraction
and centerline distance on stems, normalized distance on fork collars, and local
fan charts on caps. Existing positions, faces, UV0/UV1/colors and edge attributes
remain unchanged. New UV1/colors and face provenance are not invented. Stem
arclength V intervals must remain finite and strictly increasing after f32 UV
placement. A long accumulated distance can otherwise erase a shorter valid
geometric interval; such UV collapse rejects without changing authored stations
or distances.

## Validation and limits

Bounds are 2–16 nodes, a tree's 1–15 edges, 2–32 stations per edge, an even
`radial_segments` count from 4 through 16, and 1–8 `collar_segments`.
The source is bounded by 8192 vertices and faces; combined source/result is bounded
by 32768 vertices and faces. Standard spatial triangle/candidate budgets still
apply and reject when exceeded.

Both authored ideal positions and represented f32 surfaces undergo full surface
intersection/contact checks. Distinct generated vertices may not collapse to one
represented position. Every authored and represented triangle must have positive
area, and represented normals must retain the authored orientation. Every new
edge must have two opposite oriented incidences, except exactly the authored open
terminal collar edges, which must have one. Full mesh publication validation
follows. Rejections are atomic; no partial graph or silently repaired controls
publish. These checks certify represented validity, not a dimension-relative
fidelity tolerance or unsampled sweep guarantee.

Appending preserves the source surface; source/result surface contact and
intersection reject. This is not a volumetric containment or Boolean-union test.
Planning and topology run on the CPU. Standard explicit recipes construct on the
configured executor, followed by validation. CPU diagnostic tests do not certify
GPU execution or performance.
