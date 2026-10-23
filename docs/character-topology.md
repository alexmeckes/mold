# Character cages, retopology and derived detail

The `mesh-model::character_topology` module supplies bounded cage edits and explicit
reference-surface construction. These are local authored tools, not a general
automatic retopologizer or remesher. Modeling uses the ordinary transaction and
recipe publication path; read-only derived evaluations retain the coarse cage.
Optimization remains paused.

## Local quad flow and density

`rotate_quad_edge(mesh, edge, rotation)` replaces the shared diagonal of exactly two
quads spanning an oriented six-vertex disk. `rotation` is 1 or 2 and chooses one of
the two alternative opposite-vertex connections around its directed boundary,
starting at the selected edge's first stored endpoint and following face winding.
This removes one incident edge from both old endpoints and adds one to each new
endpoint: authors can move valence irregularities and redirect a local flow strip.
The unchanged outer ring remains attached to its existing neighbors.

The shared edge must have no seam or crease; the faces must agree on material and
shading. UV0, UV1 and corner colors are transferred by their retained vertex;
optional channels must exist on both faces or neither, and shared-vertex samples
must match exactly. Discontinuous charts reject rather than being blended. Outer
edge metadata survives, and the new diagonal has default unmarked edge metadata.
The output `faces` contains the two replaced face IDs and `edges.rotated` contains
exactly one new edge. Both faces record both input faces as provenance.

Curved input quads may carry explicit diagonals. Outputs choose the first legal
stored diagonal in deterministic ZeroTwo/OneThree order. Strict corner turns,
consistent patch orientation, triangle geometry and whole-mesh intersection checks
bound acceptance. Straight corners, reversed or collapsed triangles and invalid
folds reject. Position and corner *samples* survive; replacing the internal edge
changes the interpolated interior of a curved patch, and may change its UV/color
interpolation. This is a topology edit with an explicit surface change. A planar
patch retains its geometric planar surface. Two rectangular side-by-side quads can
have collinear corners under the alternative connections and therefore reject;
reshape the six-corner disk before rotating instead of publishing degenerate quads.

`subdivide_density(mesh, faces, segments)` delegates to the existing
[conforming face subdivision](face-subdivision.md) implementation, including its
attribute transfer and budgets. It supplies authored local density construction;
[boundary resampling](quad-resample-boundary.md) and
[quad transitions](quad-transition-bridge.md) remain the appropriate bounded tools
for changing collar counts. No automatic density optimization is implied.

## Construction on an explicit reference surface

`ReferenceSurface` embeds an immutable reference `mesh`, an explicit nonempty list
of distinct `faces`, and positive finite `max_distance` at most 1e6. Every projection
builds its query over **only those faces**. Nearby unselected layers cannot win a
nearest-surface query. Selection membership is checked before projection; a miss
rejects the operation atomically. All projection uses nearest points on sampled
reference triangles. It does not solve an analytic smooth surface.

`inspect_retopo_projection(reference, points)` returns the existing projection
report, including original reference FaceIds, selected-target triangle indices,
barycentric coordinates, hit position, oriented triangle normal and feature
ambiguity metadata. Triangle indices refer to triangulation of the *filtered*
reference, not its original full triangulation. Feature ties use the deterministic
canonical frame; hard normal disagreement remains visible in the report.
Reference IDs are scoped to the embedded reference mesh. Serialize all u64 IDs
losslessly, including IDs above JavaScript's safe integer range.

- `draw_quad(mesh, points, reference, material)` projects four ordered authored
  points, adds an independent quad and assigns a deterministic unit UV0 chart.
  Its vertices are new; it performs no implicit welding. UV1 and colors are absent
  on this new disconnected chart. `faces` and `vertices.projected` identify it.
- `extrude_boundary_quad(mesh, edge, points, reference)` attaches one quad to a
  single boundary edge. The two authored frontier points correspond to the source
  owner's directed boundary endpoints. Source endpoints must already lie on the
  selected reference within an edge-relative 2e-6 tolerance. The operation retains
  these endpoints, adds two projected vertices and publishes `edges.frontier`.
  Material/shading inherit from the owner. The generated unit chart uses UV1 when
  the owner has UV1; colors sample the owner edge. Generated side seams are explicit.
- `relax_on_surface(mesh, vertices, reference, factor, iterations)` computes
  synchronous one-ring averages, removes the displacement along the selected
  reference triangle normal, then reprojects each candidate. `factor` is in (0,1],
  `iterations` in 1..32, and there are 1..256 distinct moving vertices. Boundary
  vertices move if explicitly selected; pin vertices by omitting them. Other
  positions and all existing corner fields remain unchanged. Affected quads retain
  or acquire explicit diagonals. Original triangle inversions, geometric
  intersections and failed projection reject.

Reference meshes are limited to 4096 faces, 16384 vertices and 16384 source
triangles; selected reference faces are limited to 1024 and their triangulation to
2048 triangles. Projection batches contain 1..1024 points. Mutating source meshes
use the same 4096-face/16384-vertex/16384-triangle source budget. Represented hit and
movement placement is audited against local edge scale and f32 precision. Final
meshes receive ordinary structural, geometry and intersection validation.

This contract constrains construction **vertices** to the selected sampled surface.
An edge or quad interior spans its projected vertices and can cross away from a
curved reference between them. It does not imply collision conformity of the whole
retopology patch, global surface coverage, automatic loop placement or a general
pole solver. Use explicit small patches, appropriate sampling and inspection.

## Nondestructive subdivision and multiresolution residuals

`evaluate_subdivision(cage, levels)` returns `SubdivisionEvaluation { cage, levels,
mesh }`. Levels are 0..4. It applies the existing Catmull–Clark operation repeatedly
to the complete cage, retaining all its regular topology/crease/precision contracts.
The result contains the unchanged coarse input. This is a finite sampled
refinement, not a limit-surface evaluator. Each refinement input must have
1..4096 faces and at most 16384 vertices; the existing subdivision operation also
checks derived capacity and affine-stencil precision. Subdivision evaluates affine
masks on the CPU in anchored f64, audits one final f32 conversion against the
existing source-edge-relative error bound, and emits literal position recipes for
the configured executor. UV0, UV1, colors, material,
shading and edge masks use its existing transfer rules. It runs the explicit CPU
reference recipe evaluator; a read-only result is not a GPU execution claim.

`MultiresHierarchy { version: 1, cage, levels, detail, correspondence }` is versioned serializable derived state; unsupported versions reject. `correspondence` separately freezes vertex IDs, rings,
fields, masks and allocation cursor; evaluation checks that deserialized cage state
still matches it. Each
`DetailDisplacement { level, vertex, displacement }` stores a sparse **world-space**
residual on a vertex of one derived level, starting at level 1. Residuals apply after
that level's refinement and before its next refinement, so lower-level detail
propagates to higher levels. Fine levels may add independent residuals. They do
not modify the coarse cage. This is an explicit residual hierarchy, not tangent
frame transport, normal displacement, brush sculpting or topology-changing detail
transfer.

`new(cage, levels)` validates the base refinement. `set_detail(level, vertex,
displacement)` replaces one residual and validates a private candidate before
updating the hierarchy. `evaluate()` revalidates the full hierarchy, including
state received from deserialization, every derived vertex correspondence, finite
residuals, duplicate entries, geometry and intersections. There are at most 16384
residuals, each component bounded in magnitude by 1e6, with local f32 placement
checks. Use a separately evaluated level to identify its revision-scoped vertices.

`rebuild(new_cage)` accepts position edits with exactly the same vertex IDs, face
rings/corner fields, allocation cursor, edge topology, seam/crease masks, material,
shading and optional channels. It replays every residual and returns a validated
new hierarchy; the original hierarchy survives on failure. Residual vectors remain
in world coordinates. Thus translating a cage preserves detail as the same
world-space offsets; rotating or stretching it does not rotate or scale residuals.
Topology, mask and field changes explicitly reject rather than guessing a new
correspondence. Keep a frozen cage hierarchy per document revision and rebuild it
from an ID-preserving cage edit. Generated numeric IDs must never become unchecked
program dependencies.

See the [agent guide](agent-guide.md) for transaction recovery, named outputs and
API layer distinctions. The module's focused CPU reference tests are
`cargo test --release -p mesh-model --test character_topology` from the workspace
root (with `CARGO_PROFILE_RELEASE_LTO=off` for the documented verification setting).

`sculpt_level(level, vertices, seeds, pins, masks, params)` applies the bounded
[character shaping](character-shaping.md) planner to one evaluated level and adds
its positional delta into that level's unique residuals. Existing finer-level
residual vectors survive unchanged. The coarse cage and other stored levels remain
intact. The method checks the source hierarchy, enforces unchanged evaluated level
correspondence, rejects unresolved residual components and validates the complete
candidate before returning it. The evaluated level inherits the shaping planner's
4096-vertex/8192-edge/4096-face source budgets, even when a larger derived preview
is valid. This composes the existing discrete edge-distance brush semantics; it does not introduce a separate continuous sculpt surface.

## Explicit frame transport and replacement-topology fitting

`character_detail::transport_detail(hierarchy, new_cage)` adds an explicit alternative
to v1 `rebuild`: it rotates residual vectors between local frames of the old and new
cage refinements and returns an ordinary version-1 world-residual hierarchy. The
input hierarchy is unchanged. Existing `rebuild` and serialized v1 semantics remain
world-space. No persistent frame state or automatic remapping is introduced.

At each level, the frame uses the sampled area-weighted oriented incident triangle
normal and the projected edge toward the lowest-ID topological neighbor. Its second
tangent completes an orthonormal frame. Both meshes include previously transported
lower-level detail before the next frame is computed. Frames have no preferred
world axis, so transport commutes with a rigid rotation up to the audited f32
placement tolerance. Nonuniform cage changes rotate detail without scaling residual
lengths. Frames do not encode a deformation gradient or material stretch.

Frozen vertex/face identities, fields, masks, allocation cursor and topology must
still match exactly. A missing/isolated vertex, collapsed or cancelling incident
normal (relative cancellation at most 1e-8), or nearly normal frame edge (projected
length at most 1e-8 of edge length) rejects. Ordinary hierarchy validation also
rejects invalid refined geometry. Rotated displacements and their reconstructed
positions receive source-edge-relative f32 placement checks (2e-6), and all existing
hierarchy budgets apply. A meaningful rotated component that disappears when the
new base position and stored residual reconstruct in f32 rejects, including a
whole residual lost after a cage translation. Only component magnitudes within
`128 * f64::EPSILON * L1(input residual)` are exempt from this disappearance check;
this bounds arithmetic noise from the two three-term orthonormal basis products,
which can produce a tiny numerical component for an exactly zero rotated axis.
The exemption does not relax the local placement-error bound. Symmetry is inherited only when the chosen topological
frames are correspondingly symmetric; there is no anatomy-aware frame matching.

`character_detail::reproject_detail(hierarchy, new_cage, levels, target_level,
source_faces, max_distance)` explicitly fits a replacement subdivision level onto
**only** the selected faces of the final evaluated detailed source. The returned
`DetailReprojection` contains a new ordinary v1 hierarchy, the original selected-face
projection diagnostics, and maximum/RMS distances from each unmodified target-level
vertex to its selected source hit. These distances measure fitting mismatch before
applying the residuals; they do not certify global surface coverage.

The replacement may have different topology. Every vertex of `target_level` must
hit the selected surface within the positive finite distance bound (at most 1e6),
and there must be 1..1024 such vertices. Reference budgets and explicit face selection
limits are the same as retopology projection above. The fit records residuals only
at `target_level`; lower/finer residual decomposition and tangential authored detail
are not preserved. Further requested refinement propagates that fitted level. No
unselected layer participates, no source face is silently selected, and a miss
rejects the whole fit. Representation is audited against both the target vertex's
incident edge scale and the hit triangle's minimum edge/altitude scale; the final
reconstructed sample must remain within 2e-6 of that local scale of the mathematical
hit. Whole derived meshes still require hierarchy geometry/intersection validation.

Focused CPU checks: `CARGO_PROFILE_RELEASE_LTO=off cargo test --release -p mesh-model
--test character_detail` from the workspace root.
