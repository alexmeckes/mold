# Mixed-face quad patch replacement

`quad_patch_replace` replaces one explicitly selected triangle, quad or polygon
disk with an authored all-quad disk. Use it to replace a local triangulated or
mixed cage patch before building eye and mouth loops. The boundary remains attached
to neighboring faces. It does not infer anatomical flow, correspondences or topology.
[Quad junctions](quad-junction.md) retain their narrower existing-quad contract;
this operation shares their topology, corner-field and precision audits.

The direct operation is `Operation::QuadPatchReplace { faces, params }`, with
`quad_patch_replace::QuadPatchReplaceParams`:

- `boundary_anchor` and positive finite `anchor_tolerance` uniquely identify the
  first retained boundary vertex.
- `interior_points` contains zero to 64 finite authored world-space guides.
- `topology` is the [quad junction layout](quad-junction.md#inputs-and-templates):
  `authored` supplies one to 64 four-index `quads`; the two pole quartet presets
  each require 16 boundary vertices and nine guides.
- `max_distance` is finite and in `(0, 1e6]`. It bounds both directions between the
  complete represented source and replacement triangle surfaces using the exact
  rational audit below.
- `reference` optionally projects only the interior guides onto an explicit
  immutable reference face subset within its own `max_distance`. The replacement
  distance bound still compares against the selected original source patch.

Indices below boundary count `B` address retained boundary samples in the source
faces' directed boundary order, rotated to the anchor. Indices `B..B+N` address
interior guides in list order. Every guide must be used. A triangulated square can
be replaced by a single authored quad with `interior_points: []` and
`topology: {"kind":"authored","quads":[[0,1,2,3]]}`. Indices are local construction
indices, never persistent entity IDs.

The selection wrapper takes a named face selection. Programs use a count-checked
face `Target`; authored guide positions, connectivity and the optional reference
snapshot are explicit parameters. Discover authoritative request shapes through
`describe_operation` / `schema` as described in the [agent guide](agent-guide.md).

## Preservation and outputs

Selected source faces may mix triangles, quads and simple planar polygons without
holes. They must form one connected, consistently oriented manifold disk with a
simple boundary, Euler characteristic one and connected vertex fans. Source
triangles must have positive winding in one source area frame. Unlike the existing
quad-only junction operation, source polygon corners can be collinear or concave.
Replacement quads require strictly convex projected corners in that same frame;
explicit diagonals support bounded spatial quads. Interior edge valences must be
three, four or five.

Every source boundary vertex retains its exact position and ID, and every boundary
edge retains its ID, seam and crease policy. Unselected faces and their corner
fields remain exact. Selected interior vertices and edges retire. Interior vertices
attached to outside faces reject, as do retired seams and nonzero creases.

Selected material and shading must be uniform. UV0 and any UV1/colors must agree
exactly at each shared selected vertex; UV1 and color membership is all-or-none.
Boundary corner values copy exactly from the selected side. Interior guide fields
sample the nearest original selected triangle barycentrically at the final guide
position. Optional reference projection changes positions only. Piecewise interior
field derivatives and samples can change with tessellation; field discontinuities
inside the selected patch reject. Each new face records all selected faces as its
ancestry.

Named outputs match quad junctions:

- Faces: `faces`, `patch`.
- Vertices: `boundary`, `interior`, `poles_3`, `poles_5`.
- Edges: `boundary`, `interior`.

Document role names prefix vertices and edges with `vertices.` and `edges.`.
Boundary vertices follow anchor-relative order; interior vertices follow guide order.
Use named outputs or count-checked program targets for subsequent steps.

## Whole-surface distance bound and limits

The audit compares the actual stored source and replacement triangle surfaces in
both directions. For each source triangle, it seeks one target triangle for which
all three vertex-to-triangle distances are within `max_distance`. Distance to one
convex triangle is convex, so the largest of those three distances bounds the
entire source triangle. This certificate is conservative: crossing a target
triangulation can fail it even when both surfaces coincide.

A failing triangle is split at all three edge midpoints and all four subtriangles
are checked. No interior portion is omitted. Subdivision is limited to depth eight,
and both audit directions share a budget of 2,000,000 triangle-pair evaluations.
Failure to certify within either budget rejects atomically. Choosing a very small
bound can therefore reject an otherwise valid replacement; there is no sampled
fallback or automatic relaxation. Source/output f32 coordinates and the f32 bound
convert losslessly to exact rational values. Triangle distances, midpoint
subdivisions and squared-distance comparisons use exact rational arithmetic; no
arbitrary numerical allowance enlarges the requested bound. This certifies the
stored triangle surfaces, rather than analytic subdivision limit surfaces or
matching surface derivatives.

Other bounds match [quad junctions](quad-junction.md#bounds-and-rejection): 64
selected faces, 64 output quads, 4..64 boundary samples and at most 64 guides;
4096 source/output faces, 16384 vertices, 32768 edges and 16384 derived source
audit triangles. Selected source/output distance surfaces additionally each contain
at most 2048 triangles. Interior field projection samples within `1e6` of the source.
Full source and candidate topology/spatial validation, intersection checks and
feature-relative f32 placement audits apply. No partial result publishes on error.

Focused CPU reference tests independently check mixed face arities, planar area,
fields, identity and policies, attached faces, zero-guide replacement, seam and field
rejections, shape bounds, and two smooth Catmull–Clark subdivision levels of a
curved cage. They use the CPU reference executor, not GPU construction:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo test --release -p mesh-model --test quad_patch_replace --test quad_junction --locked
```
