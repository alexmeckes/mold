# Boundary resampling and curved bridges

`resample_boundary` changes the actual number of vertices on an existing closed
boundary. `curved_bridge` joins two existing, equally sampled boundaries along an
explicit cubic center path. Both are polygon modeling operations with CPU
planning, literal construction recipes, and final topology, field, precision and
spatial-contact validation. They support direct operations, document selections,
construction programs, history, regeneration and native checkpoints.

Run the self-contained examples with an explicit reference executor:

```sh
cargo run --locked --release -p mesh-cli -- run --reference < docs/examples/resample-boundary.jsonl
cargo run --locked --release -p mesh-cli -- run --reference < docs/examples/curved-bridge.jsonl
```

Each example constructs its source, resolves a named result, then regenerates a
bounded continuous parameter. The examples use count-checked targets and no
generated numeric IDs. Remove `--reference` to request a GPU executor; failure to
initialize or execute a GPU never selects reference execution implicitly.

## Resampling

The direct operation takes `edges`, one `seed` vertex, explicit `pins`, and an
integer output `count`. Select 3..64 distinct boundary edges forming one closed
loop, request 3..64 output vertices, and provide 1..count distinct pins including
the seed. The selected source winding, starting at the seed, fixes the ordering;
the order of the edge and pin arrays does not affect the result.

Each pin interval receives at least one output edge. Remaining edges are
allocated in proportion to the source polyline lengths using largest remainder,
with equal remainders ordered from the seed. Samples within an interval have
equal source arc length. Pins retain their IDs and represented positions. An
unpinned original vertex may disappear; omitting a bend from the pins can replace
that bend with a chord. Pin every corner when the perimeter must retain its exact
piecewise-linear shape. Source edges merged into one output edge must have equal
seam and crease values; pin transitions between differing policies.

Two bounded topologies are supported:

- The complete boundary of one ordinary planar face without holes or external
  vertex attachments. The face keeps its ID. UV0, UV1 and colors interpolate in
  f64 on the actual source edge; exact pins retain their source corner fields.
- A planar open mouth with exactly one planar quad per selected boundary edge,
  forming a complete collar and one disjoint, fixed opposite ring. Explicit
  quad diagonals are accepted when the source quad is planar. The collar is
  removed and rebuilt as a deterministic zipper of `old_count + count`
  triangles attached to the existing opposite ring. Unused old mouth vertices
  are removed. Other faces may attach to the opposite ring, but may not attach
  to mouth vertices outside the selected collar.

The collar requires uniform material and shading, all-or-none UV1 and colors,
and equal corner colors at shared source collar vertices. Its new triangles own
unit UV0 charts and matching UV1 charts when that channel exists. Mouth colors
sample the original source boundary; opposite-ring colors are exact source
values. Existing opposite-edge policies survive, resampled mouth edges inherit
their source policies, and fresh interior edges are seams with zero crease.
The reconstructed collar contains triangles, so the same collar cannot be
resampled again by the quad-collar path. General triangular or warped collars,
holes, branching boundaries and external mouth attachments reject atomically.

Face roles are `faces` and `resampled_faces`; vertex roles are `loop`, `pins` and
`inserted`; the edge role is `loop`. A collar additionally publishes vertex and
edge `opposite` roles. Existing single faces retain self-provenance; each new
collar triangle records the complete replaced collar as its source ancestry.

For a document selection operation, the primary selection contains boundary
edges, while `seed` and `pins` name vertex selections. Program edits use separate
count-checked vertex `Target`s for those fields. Request exactly one seed.

## Curved bridges

Select two disjoint, equally sized closed loops of 3..64 existing boundary edges.
The primary program target supplies `first`; a separately count-checked edge
target supplies `second`. Direct operations take both edge arrays. World-space
`first_anchor` and `second_anchor` each select the unique nearest boundary vertex
within positive `anchor_tolerance`. Ambiguous anchors reject. The first loop
follows source face winding, while the second reverses its source winding,
starting at its anchor. Edge-array ordering and generated IDs do not define the
correspondence.

The loop centroids are cubic Bezier endpoints. `controls` supplies the two
world-space control points, and `segments` supplies 2..64 explicit path intervals.
For sample fraction `t`, let `B(t)` be this cubic, `A_i` and `C_i` be corresponding
source positions relative to their respective centroids, and `T(t)` be the unit
cubic tangent. Interior ring positions are:

```text
envelope = sin(pi*t)
scale = 1 + (bulge_scale - 1)*envelope
angle = twist_radians*envelope
position_i = B(t) + scale*rotate_about(T(t), angle, (1-t)*A_i + t*C_i)
```

`bulge_scale` is finite in `(0,16]`, with 1 neutral; `twist_radians` is finite
within `[-4*pi,4*pi]`, with 0 neutral. Scale and twist return to neutral at both
ends, where the actual source vertices are reused. The profile interpolation
uses world-space relative vectors; it does not parallel-transport a profile
frame along the tangent. Path and correspondence choices that fold, intersect,
collapse or exceed numerical bounds reject atomically. Zero sampled tangents and
coincident endpoint centroids also reject. A sampled cubic is a polygonal surface,
not an analytic smooth surface.

Each generated quad retains an explicit valid diagonal. Source faces and endpoint
edge policies are retained. Each strip uses the first loop's incident face
material and shading, owns a unit UV0 chart, and owns a matching UV1 chart when
both corresponding source owners have UV1. Colors blend the two corresponding
source boundary corner colors by the path sample fraction. The two source charts
must agree on optional channel presence. Fresh edges are seams; intermediate
circumferential creases use the maximum corresponding endpoint crease, while
fresh longitudinal creases are zero. Every generated quad records both source
incident owners as provenance.

Face roles are `faces` and `bridge`. Vertex roles are `first`, `second`,
`inserted`, and `ring_1` through `ring_(segments-1)`; edge roles are `first` and
`second`. Document output names prefix edge/vertex roles with `edges.` and
`vertices.` respectively.

## Bounds and validation

Both operations limit the source to 4096 faces, 16384 vertices, 32768 edges and
16384 derived triangles before full source validation. The bridge additionally
reserves its generated face and vertex budgets before validating source geometry;
the resulting limits are 16384 faces and 65536 vertices. At most 4096 bridge quads
or 128 replacement collar triangles are generated by the operation parameters.

Construction uses f64 geometry and retains original targets for final f32 error
audits. The final smallest edge, rail and triangle altitude tighten those bounds;
the bridge includes its last path interval and checks control/profile operands.
Ordinary resampled faces and source collar quads also have local-feature
planarity checks. Excessive translation, unresolved small samples, conflicting
fields and new spatial contacts produce errors without publishing partial edits.

See the [agent guide](agent-guide.md) for revision-scoped selections, atomic
preview/commit recovery, and schema discovery through `describe_operation`.
