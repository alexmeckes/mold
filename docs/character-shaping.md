# Character shaping and replayable sculpt strokes

`character_shape` edits positions on the logical polygon mesh. It provides
connected soft transforms, masked and pinned relaxation with enclosed-volume
preservation, correspondence-based symmetrization, and authored grab, inflate,
crease and smooth strokes. Geometry planning runs on the CPU; the configured
recipe executor constructs the planned result. This is separate from the resident
triangle experiments. Optimization is paused.

Discover the current direct, selection and program schemas with
`describe_operation` for `character_shape`. The [agent guide](agent-guide.md)
explains revision checks, private previews, named outputs and recovery. The
[runnable example](examples/character-shaping.jsonl) uses count-checked semantic
program targets and the explicit reference executor.

## Inputs and influence

The direct operation has `vertices`, `seeds`, `pins`, `masks`, and `params` fields.
`vertices` is a nonempty set of distinct live candidate vertices. Seeds and pins
are separate vertex sets contained in that candidate set. A mask group contains
`vertices` and a finite `weight` in `[0,1]`: zero protects a vertex and one permits
full influence. Unspecified vertices have weight one. Groups must be nonempty,
disjoint and contain only selected vertices. Pins force the effective weight to
zero and keep their represented positions exactly.

Selection edits name their secondary vertex selections; program edits use
separately count-checked targets for seeds, pins and each mask group. Resolve all
targets on every regeneration. A sculpt stroke's `seed_index` indexes the
separately resolved seed target; it is not a generated vertex ID.

Soft selection uses deterministic Dijkstra shortest paths along the source mesh's
**edges**, weighted by their current world-space lengths. This is an edge-graph
surface distance, not an exact continuous-surface geodesic. Traversal may pass
through unselected or protected vertices; only selected editable vertices move.
Disconnected components never transmit influence, even when their surfaces are
spatially close. Within one connected folded surface, influence follows connecting
edges rather than jumping across a spatial gap. A polygon's stored triangulation
diagonal is not an edge for this distance calculation.

For distance `d < radius`, define `t = 1 - d / radius`. Falloffs are `linear: t`,
`smooth: t²(3-2t)`, `sharp: t²`, and `constant: 1`. At and beyond the radius,
influence is zero. Multiply this weight by the editable mask weight. Multiple
transform seeds use their nearest graph distance. The public model helper
`soft_selection_weights` returns the raw selected weights without masks or pins.

## Transform and enclosed-volume relaxation

`masked_transform` has explicit `center`, `matrix`, `offset`, `radius`, `falloff`
and optional `symmetry`. Its target is
`center + matrix * (position - center) + offset`. Influence blends each source
position toward that target. An affine transform with constant falloff can
therefore scale an entire connected cage about an authored landmark.

`volume_relax` accepts `iterations` in `1..64`, `strength` in `(0,0.5]`, and
optional symmetry. Every selected connected component must be complete, closed,
oriented and have nonzero, well-conditioned signed enclosed volume. Open sheets,
partial component selections and nearly zero-volume shells reject. Masks and pins
control movement within those complete components.

Each iteration first performs simultaneous uniform-neighbor Laplacian relaxation.
A weighted signed-volume gradient projection then restores **each component's own
original volume**, leaving zero-weight vertices fixed. The solver permits at most
32 projection steps per relaxation iteration and rejects nonconvergence or
singular/incompatible constraints. Optional symmetry alternates with this projection;
it cannot silently exchange volume between disconnected mirrored components.
After f32 representation, each component's relative signed enclosed-volume error
must be at most `2e-6`. This is a constrained numerical volume guarantee, not the
ordinary shrink-prone Laplacian or a claim about local tissue volume. A fully
protected cage can produce an exact no-op.

## Explicit symmetry

`SymmetryPlane` contains world-space `origin` and nonzero `normal`.
`SymmetryConstraint` contains that plane and a positive finite world-space
`tolerance`. The reusable public `symmetry_mapping` helper finds a unique vertex
within tolerance of every reflected selected source vertex. It rejects missing or
ambiguous matches, unselected partners, non-involutive mappings and inconsistent
selected-edge connectivity. This is correspondence on an already matching cage;
it does not create a mirrored half, weld a seam or retopologize unmatched anatomy.

`symmetrize` copies `negative_to_positive`, `positive_to_negative`, or averages the
two sides. Vertices mapped to themselves project onto the plane. Nonzero masks
must be binary for this operation; partial copying would conflict with the
symmetry constraint. Protected pairs retain their positions, subject to the final
tolerance audit.

Transform, relaxation and sculpt parameters can carry the same explicit symmetry
constraint. Each edit reconstructs correspondence from its current source cage.
Transforms and strokes take the result from the side with greater effective
falloff influence and reflect it to its partner, preserving the full authored
strength of a one-sided edit. Equal influence averages the two results in reflected
space, so overlapping influence does not double strength. Self-paired vertices
remain on the plane. Relaxation uses reflected averaging inside its volume solve. Effective
mask/pin weights must match across each pair; incompatible constraints reject.
The represented result must meet the supplied symmetry tolerance.

The constraint persists when included in a replayable program edit. Calling the
operation does not install an automatically maintained global document constraint.
Subsequent unconstrained edits may break symmetry. Mapping IDs are revision scoped.

## Authored sculpt strokes

`sculpt` contains `1..128` sequential `strokes`, plus optional symmetry. Each stroke
has `seed_index`, positive finite `radius`, `falloff`, `strength`, and tagged `brush`.
Distances and area-weighted incident triangle normals are recomputed from the
current cage before each stroke. Vertex updates within one stroke are simultaneous.
There is no random sampling, pointer timing or hidden brush state.

| Brush | Authored parameters and displacement before influence |
| --- | --- |
| `grab` | `offset`; displacement is `offset * strength` |
| `inflate` | Unit area-weighted vertex normal times `radius * strength`; negative strength deflates |
| `crease` | `center`, `normal`; attraction to the plane through center, plus one-quarter of the tangential vector toward center, times strength |
| `smooth` | Vector to the mean edge-neighbor position times strength; this brush does not preserve enclosed volume |

Strength is finite and nonzero in `[-1,1]`; grab, crease and smooth require positive
strength. Final influence also multiplies masks and falloff. Crease is an explicit
plane-and-pinch deformation, not a persistent subdivision crease attribute. It
does not modify stored edge crease weights. Normals are geometric brush directions,
not replacements for shading normals. Use volume relaxation separately when its
closed-component contract applies.

## Bounds, fields and publication

Sources are limited to 4096 vertices, 8192 edges, 4096 faces and 16384 triangulated
source triangles; faces have `3..64` corners without holes. Selections, distinct
seeds, pins and total mask entries are bounded by 4096. At most 4096 nonempty mask
groups are accepted. Symmetry correspondence is a bounded deterministic search.
Selection and program wrappers additionally limit mask groups to 256.

All operations preserve entity IDs, topology, UV0/UV1, corner colors, materials,
shading policy, edge seams, edge crease weights, explicit quad diagonals and the
ID high-water mark. Ordinary polygons must remain planar. Author explicit curved
quad diagonals or triangulate before nonplanar organic edits. The operation never
silently triangulates or repairs topology.

Source and candidate edge lengths and triangle altitudes determine precision
bounds. Every affected original triangle must retain a positive normal dot product
against its source orientation, including after intermediate sculpt/relax steps.
Large rotations can therefore reject. Final f32 position error is bounded by
`2e-6` times the smallest source/candidate edge length or triangle altitude among
that vertex's incident triangles, including an audit against its final represented
incident geometry. A distant small feature does not set an unrelated vertex's
precision budget. Control operands use the same per-vertex conditioning. Tiny falloff tails may
round back to their original coordinates when they meet that same feature-relative
error bound; the `quantized` vertex role exposes these intended nonzero changes.
An edit whose entire intended movement quantizes away rejects as wholly ineffective.
Ill-conditioned operands, actual geometric feature loss and failed volume/symmetry
audits still reject. Full polygon, topology, attribute and intersection validation runs
before publication. This is a bounded position editor, not an unconstrained sculpt
remesher, collision solver or large-deformation simulator.

The face role `faces` contains all source faces incident to selected candidates and
retains identity provenance. Vertex roles are `selected`, `moved`, `pinned`,
`influenced` and `quantized`. Influence contains editable vertices reached by a positive falloff,
plus constrained symmetry partners; relaxation and symmetrization include their
editable candidates. `moved` records actual represented position changes. These
roles can be empty and their IDs remain revision scoped. A failed plan changes no
source data; document transactions and previews provide atomic publication.
