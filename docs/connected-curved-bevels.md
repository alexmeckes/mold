# Connected curved bevels and progressive terminations

These primitives extend [controlled curved bevels](controlled-curved-bevels.md)
with longer two-arm junctions, distributed quad endings and actual station cuts.
Optimization remains paused. Topology and precision checks run on the CPU; the
configured executor constructs the geometry recipes, followed by CPU publication
validation. GPU mode never silently falls back to reference execution.

## Insert interior stations

`insert_quad_chain_stations` takes a connected, two-sided interior chain or loop
of 2..64 distinct edges (at least three for a loop) and `params.distances`,
1..64 strictly increasing physical arclength distances. Traversal uses the existing deterministic chain ordering.
Distances must lie strictly inside source segments; existing vertices, locations
within `1e-12 * total_length` of them, and the closing endpoint reject. This
operation inserts new vertices rather than snapping to existing stations.

Each cross-section propagates through opposite edges of neighboring convex planar
quads.
Every crossed edge is split consistently on both sides, including attached faces
outside the immediate bevel collar. Unsupported nonquad/warped faces, crossing
propagation directions and cuts encountering another selected chain segment reject.
At most 2,048 source edges may be cut. For curved forms, insert the stations on a
planar or faceted blank before bending. This differs from
[boundary collar resampling](quad-resample-boundary.md), which reconstructs a mouth
against a fixed opposite ring.

Original vertices remain fixed. New positions interpolate source edge endpoints;
planar replacement quads retain the represented geometric surface within numerical
checks. Face-owned UV0, optional UV1 and colors interpolate at the new boundary
samples. Arbitrary non-affine interior attribute fields can change under the new
triangulation. Split source edges inherit their seam/crease policies; untouched
faces and fields remain exact. Every replacement face records its source owner.

Use `edges.chain` for the refined chain, `vertices.station_N` for each authored
station (one vertex, zero-based), and `edges.cross_section_N` for its transverse
cut. `vertices.chain` includes retained and inserted chain vertices;
`vertices.inserted` includes all propagated insertions. `faces` contains replacement
faces, not the complete connected body. Insertions can make `edges.chain` exceed
the bevel planners’ 64-edge limit; keep the intended downstream selection bounded.
Use semantic vertex outputs for subsequent anchors: represented f32 positions may
shift measured arclength slightly from the original authored insertion distance.

## Connect two longer bevel arms

`bevel_quad_chains_connected` takes one open path of 4..64 edges with exactly one
adjacent-edge corner. Each arm contains at least two edges. Every other interior
station must traverse opposite edges of a complete valence-four quad collar.
The corner retains the four-quad star contract; overlapping arms, multiple corners,
branches and selected seams/creases reject.

Parameters are `width`, `profile` and `junction` (`miter` or `patch`). Width is
positive physical travel along the transverse source rails, less than half each
active rail. At the corner, bilinear quadrant samples use the existing
[corner construction](controlled-curved-bevels.md); these are sampled local offsets,
not geodesic widths or analytic fillets. Profiles contain 2..17 strictly progressing
convex weight pairs from `[1,0]` to `[0,1]`. Patch junctions need at least three
samples and strictly interior intermediate weights.

The complete collar is replaced atomically. Ordinary arm sections retain the same
profile, with the two rows sharing a miter or meeting across the explicit patch.
Far endpoints stay fixed and taper over the last source segment; their fans can
contain triangles. Patch endpoints can also be triangular. Use the separate
termination primitive below for distributed all-quad endings on a straight-through
collar; it does not yet attach those endings to this connected-junction operation.

The collar requires uniform material/shading, consistent optional UV1/color
presence and coherent shared colors. Shoulders sample their own source UV charts;
generated bands and junction faces receive unit charts. Unchanged outer geometry
and outside attachments stay fixed. Source provenance and surviving edge policies
are retained.

Face outputs include `faces`, `bevel`, `shoulders`, `arm_a`, `arm_b`, `junction`,
`tips` and `profile_N`. Vertex/edge outputs include `profile_N`, `rail_inner` and
`rail_outer`; `vertices.junction_profile_N` identifies the corner samples and
`vertices.start`/`vertices.end` identify the retained endpoints. Arm naming follows
topological orientation, not the order of submitted edge IDs.

## Distribute a bevel ending across quad rows

`bevel_quad_chain_terminated` takes an open 2..64-edge straight-through quad collar
with the same transverse-rail and source-field requirements as the controlled
chain operation. Parameters are positive `width`, an odd 3..17-sample `profile`,
positive `start_length`/`end_length`, and `start_poles`/`end_poles` arrays.

Lengths measure source-chain arclength inward from the deterministic endpoints;
their sum cannot exceed the chain length. Width follows the existing linear taper
envelope. Each end has exactly `(profile_samples-3)/2` authored pole anchors.
An anchor is a numeric inward distance or `{"vertex": ...}`: a direct VertexId, named vertex
selection, or exactly-one-vertex program Target in the corresponding API. Numeric
distances must uniquely match an existing source station within
`1e-12 * total_length`; semantic vertices must belong to the selected chain.
Anchors follow inward order and lie strictly inside their transition length.
Insert stations first when the source sampling is unsuitable, then consume their
semantic vertex outputs to avoid recomputing represented arclength.
Pole placements need a preceding row, their next inward station at or before the
transition length, and at least two station indices between successive placements.
At least two complete profile stations must remain between opposed pole pairs,
so their inward three-valent poles stay distinct.

The first interior section has three samples and collapses to the retained endpoint
vertex. Moving inward across each authored placement introduces two additional
profile rows. A five-valent center pole at
the authored station pairs with a three-valent center pole at the next inward
station. All replacement faces are actual quads. Five or more profile samples
therefore distribute topology across multiple rows; three samples reduce to a
compact quad ending. This provides explicit edge-flow control without guaranteeing
an unpinched subdivision limit surface.

Use `vertices.poles_five`, `vertices.poles_three`, `vertices.start`,
`vertices.end` and the `transitions` face role to inspect the ending. That role
includes tip quads and faces incident on pole pairs, rather than every
reduced-profile row. The usual
`faces`, `bevel`, `shoulders`, `tips`, `profile_N`, `rail_left` and `rail_right`
roles remain available. Profile vertex lists contain only active samples;
individual profile paths can terminate at a pole rather than spanning the chain.

## API, bounds and recovery

All three operations expose direct Rust operations, named-selection edits,
Scalar construction-program edits and JSONL `describe_operation`/`schema`.
Every geometric control remains f64 through the program layer. Programs require
count-checked edge targets and resolve them again on regeneration; semantic pole
anchors independently resolve exactly one vertex per target. Consume named
outputs after topology changes; numeric entity IDs remain revision scoped.

Source limits are 4,096 faces, 16,384 vertices, 32,768 edges and 16,384 triangles,
with conservative operation-specific output preflight bounds. Original f64 targets
and represented f32 geometry must satisfy local precision, winding and fold checks;
final candidates undergo full validation including contacts. Incompatible layouts
reject rather than silently clamping widths or moving attachments.

Native persistence uses `connected_curved_bevels_v1`, including operations retained
only in history or replay receipts. Preview, replay, failed-edit rollback and
undo/redo use the existing document transaction contract.

Runnable single-operation examples cover [station insertion](examples/insert-quad-chain-stations.jsonl),
[connected junctions](examples/bevel-quad-chains-connected.jsonl) and
[progressive endings](examples/bevel-quad-chain-terminated.jsonl). Each includes
count-checked construction and parameter regeneration. Run from the workspace root:

```sh
./target/release/mesh-cli run --reference < docs/examples/bevel-quad-chain-terminated.jsonl
```

The [insert-and-terminate program](examples/progressive-bevel-stations.jsonl)
uses non-dyadic distances and semantic pole targets, then regenerates the station
position. It demonstrates direct composition despite f32 arclength rounding.

Check every response for `ok:true`; process exit status alone does not establish
that a JSONL session succeeded. Omit `--reference` to require the configured GPU.


## Connected shoulder-guard workflow

The [editable guard](examples/connected-shoulder-guard.jsonl) inserts four stations
into a planar blank, forms a raised two-arm rim and a separately terminated
recessed channel, bends the connected cage through 110 degrees, shells inward,
and subdivides once. These are two separate local collars in one connected body;
the workflow does not claim one bevel network combining both ending styles.
Direct model tests separately exercise junctions on already-curved input.

| Stage | Vertices | Edges | Faces |
| --- | ---: | ---: | ---: |
| Station-cut blank | 143 | 262 | 120 quads |
| Curved cage | 194 | 369 | 176 mixed faces |
| Inward shell | 388 | 1,158 | 772 triangles |
| Subdivision | 2,318 | 4,632 | 2,316 quads |

The mixed-face shell triangulates both skins before subdivision. The final
smooth-shading assignment improves exported normals, but cage faceting and
triangulation-related ripples remain visible in inspection. This is an engineering
acceptance fixture, not a finished game asset or proof that subdivision pinching
has been eliminated. Narrower channel/thickness settings can still reject under
unchanged feature-relative precision checks.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --release --locked -p mesh-cli
python3 scripts/verify_connected_bevels.py --out artifacts/local/my-connected-guard
```

Use a new output directory. The default runs explicit reference and actual GPU
executors; `--mode reference` or `--mode gpu` selects only one. The driver checks
independent station positions, pole valences, oriented incidence, connectedness,
positive volume, semantic regeneration, private preview, replay, atomic rejection,
undo/redo and native continuation. Both-executor mode also compares all stage
meshes and exported GLBs. It retains large raw transaction/checkpoint logs under
ignored `artifacts/local/`; these are disposable run outputs, not new fixtures to
commit wholesale.

See the recorded verification (`artifacts/connected-curved-bevels/verification.md`, archived)
for executor details, independent geometry checks, exports and reviewed limitations.
