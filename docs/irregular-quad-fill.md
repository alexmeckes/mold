# Authored irregular-boundary quad fills

`irregular_quad_fill` fills an existing even boundary with an explicitly indexed
quad disk. Facial cheek, brow and mouth-adjacent gaps can have unequal counts on
opposite semantic sides. Connectivity and interior positions are authored, including
three- and five-valence poles; the operation does not infer anatomy or perform
automatic quad retopology. Use [quad junctions](quad-junction.md) to replace an
existing quad disk and [connected retopology](character-retopology.md) for the
four-sided matched-count patch constructor.

The direct operation is `Operation::IrregularQuadFill { edges, params }`, where
`params` is `irregular_quad_fill::IrregularQuadFillPatch`. Selection edits take an
edge selection and the same parameters. Program edits accept scalar controls in
`program_facial::Fill` and resolve their separately count-checked primary edge
target on every regeneration.

`boundary_anchor` must identify exactly one selected boundary vertex within a
finite positive `anchor_tolerance`. Local boundary indices start there and follow
fill winding, opposite the existing face winding at every shared boundary edge.
Indices `B..B+N` refer to the `N` authored `interior_points` in order, after `B`
retained boundary vertices. These indices are local layout indices, independent
of persistent mesh IDs. `projection_normal` is an explicit unit vector defining
the positive frame for every generated corner and triangle. `material` assigns
the new faces. Optional `reference` is an immutable, explicitly scoped
`character_topology::ReferenceSurface`: projection moves only the interior guides,
within the reference's `max_distance`, and preserves the boundary exactly.

`topology` reuses `quad_junction::QuadJunctionTopology`. The `authored` variant
takes `quads`, an array of four-index arrays. The two pole-quartet presets require
sixteen boundary vertices and nine guides, with the indexing and geometric guide
requirements documented in [quad junctions](quad-junction.md). Selecting a preset
does not adapt connectivity or guide positions to a particular gap.

For example, this six-sample boundary in positive winding:

```json
[[0,0,0],[1,-0.3,0],[2,0,0],[2.2,1,0],[1.3,2,0],[0,1.2,0]]
```

accepts these parameters when its existing neighbors lie outside the gap and have
opposite shared-edge winding:

```json
{
  "boundary_anchor": [0,0,0],
  "anchor_tolerance": 0.0001,
  "projection_normal": [0,0,1],
  "interior_points": [[1,0.8,0]],
  "topology": {
    "kind": "authored",
    "quads": [[6,0,1,2],[6,2,3,4],[6,4,5,0]]
  },
  "material": 7
}
```

This creates three quads meeting at a valence-three interior pole. Choosing four
semantic corner indices `0,2,3,4` yields side counts `2,1,1,2`, demonstrating the
unequal opposite counts. The boundary need not be convex as a whole, but every
generated cell must be strictly convex in the supplied positive projection frame.

Every source vertex, face, corner field and edge remains unchanged, including
boundary positions and IDs, source edge IDs, seam flags and creases. The new faces
use flat shading and one generated UV0 chart: the supplied projection frame defines
deterministic perpendicular axes, and the projected patch bounds normalize each
axis into `[0,1]`. UV1, when present on every boundary owner, uses the same chart;
colors, when present on every owner, are opaque white. Mixed optional channel
presence rejects. Existing discontinuities across the boundary remain untouched;
the new chart does not interpolate neighboring fields or alter seam flags.

Each new face records all boundary-owner faces as ancestry. Named roles are:

- Faces: `fill`, `patch`.
- Vertices: `boundary`, `interior`, `poles_3`, `poles_5`.
- Edges: `boundary`, `interior`.

Boundary order follows the anchor-relative fill winding; interior order follows
the guide list. Pole roles count final interior edge valence. Document outputs
prefix vertex and edge names with `vertices.` and `edges.`. Consume named outputs
or semantic count-checked program targets; references remain revision scoped.

The selection requires one simple oriented loop of 4..64 distinct edges, with an
even count and exactly one incident face per edge. Open chains, multiple loops,
branches and mixed winding reject. The authored output must be an edge-connected
oriented manifold disk with Euler characteristic one, connected vertex fans and
exactly the selected directed boundary. All guides must be used; repeated indices,
extra holes, disconnected components and interior valences outside three through
five reject. Output contains 1..64 quads and 1..64 interior guides.

Strict positive projected corners reject concave, straight-corner, bowtie and
inverted cells. Stored quad diagonals support spatial boundaries and bounded
warped cells, while every resulting triangle must retain positive projected
winding. Coordinates must satisfy the existing `2e-6` feature-relative f32
placement bound and `1e8` origin-to-feature ratio, measured against final edge
lengths and triangle altitudes. Source limits are 32768 edges, 4096 faces, 16384
vertices and 16384 derived triangles; conservative preallocation also limits
source-plus-output to 4096 faces and 16384 vertices. Reference projection retains
the existing [retopology reference bounds](character-retopology.md).

Full source and candidate topology, attributes and spatial validation reject
intersections and incompatible attachment. Failure leaves the document unchanged.
The CPU reference tests check independent area/counts, actual pole valence,
unequal-side attachment, exact boundary and neighboring field preservation,
explicit projection, rejected graph/geometry/channel cases, preview atomicity,
count-checked parameter regeneration, replay and native history persistence:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo test --release -p mesh-model --test irregular_quad_fill --locked
CARGO_PROFILE_RELEASE_LTO=off cargo test --release -p mesh-document --test facial_fill --locked
```

See [flexible quad connections](flexible-quad-connections.md) for generated
three-to-five-spoke fills and bridges supporting additional same-parity ratios.
