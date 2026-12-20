# Bounded triangle patch remeshing

`Operation::RemeshTriangles` and `mesh_model::character_remesh::build` construct one
atomic local remesh plan from explicitly selected triangle faces, a target edge
length, an embedded [`ReferenceSurface`](character-topology.md#construction-on-an-explicit-reference-surface)
and optional vertex pins. The operation splits long edges, collapses short edges
when topology and geometry permit, and redistributes movable vertices tangentially
before reprojecting them onto the selected sampled reference triangles. Optimization
remains paused; this is a bounded modeling operation, with no performance claim.

The operation supports one edge-connected patch of 1..512 distinct ordinary
triangles. Polygon faces, holes, explicit quad diagonals, disconnected selections,
missing faces and invalid or duplicate pins reject. Direct model calls accept at
most 1024 distinct pins belonging to the patch. Program targets use the document
layer's smaller pin-target limit. Source and final meshes obey the existing
4096-face, 16384-vertex and 16384-triangle source budgets. Every source patch vertex,
including its fixed boundary, must already lie on the selected reference within
`2e-6 * min(target_length, local_feature_scale)`. The local scale includes incident
triangle edge lengths and minimum altitudes. This avoids moving a boundary merely
to establish reference correspondence.

`RemeshParams` has four required fields and an optional `quality` policy:

| Field | Contract |
| --- | --- |
| `target_length` | Positive finite world-space length, at most 1e6 |
| `iterations` | 1..16 complete split/collapse/optional-flip/redistribution passes |
| `max_edits` | 1..256 successful topology edits across all passes |
| `relaxation` | Finite 0..1 tangential averaging factor; zero disables redistribution |
| `quality` | Optional explicit policy: `edge_flips` and optional `curvature` settings described below; omission preserves the original algorithm and serialization |

Each pass considers edges in sorted vertex-ID endpoint order. An unprotected
interior edge longer than `4/3 * target_length` may split at its reprojected
midpoint. Each split adds one vertex and two triangles. A short interior edge below
`4/5 * target_length` may collapse to its reprojected midpoint only when both
endpoints are movable. Collapses satisfy the triangle link condition, preserve
surviving triangle orientation and cannot create an incident edge longer than the
split threshold. Short-edge lengths are checked again immediately before collapse.
At most 256 successful splits can grow the selected patch from 512 to 1024 faces;
resource checks can reject a final mesh exceeding the whole-mesh budget.

Redistribution computes one-ring averages from a frozen mesh at the start of that
stage, removes displacement along the selected reference triangle normal, scales
by `relaxation`, then reprojects. Vertex candidates are accepted in vertex-ID order
against the current candidate mesh. An iteration stops the operation early when it
makes no change. The topology-edit budget does not count redistribution: its work
is separately bounded by the face/vertex and iteration limits.

Patch-boundary edges and their vertices stay fixed. A patch vertex shared with an
unselected face is also fixed, including contact at only one vertex. Edges at a seam, a nonzero
crease, a material or shading boundary, or a UV0, UV1 or color discontinuity are
protected, along with both endpoints. Different membership in an optional corner
channel also counts as a discontinuity. User pins fix additional vertices. An
interior unprotected edge can split while retaining a pinned endpoint exactly;
protected edges themselves never split or collapse. Collapse and redistribution
never remove or move pinned vertices. These conservative rules can leave short or
long edges that the operation cannot resolve.

Split faces inherit material and shading. Old corner samples survive exactly;
new midpoint samples interpolate UV0, UV1 and colors separately in each incident
face. A permitted collapse averages the continuous endpoint corner fields and
installs that sample on all surviving incident corners. Redistribution changes
positions only. Unselected faces, their corner fields, and all vertices outside
the patch retain their original data. Existing surviving edges retain IDs and
metadata; new edges have default unmarked metadata. Final patch faces retain
source-face provenance, with the incident ancestral face union used after a
collapse.

Projection searches **only** the explicit selected reference faces, including
when a nearer unselected layer exists. Failed projection rejects the operation
atomically. Placement audits use anchored f64 midpoint/displacement values,
the selected hit triangle's minimum edge/altitude scale, and the resulting local
triangle features before publishing f32 positions. The last exact placement of
every surviving inserted or moved vertex is audited again against the final mesh,
so later neighboring edits cannot weaken this bound. Each accepted edit receives
whole-mesh structure, geometry and intersection checks, with explicit triangle
orientation checks. Unsafe topology or geometry candidates are skipped; they do
not authorize an implicit repair. Final publication is atomic through the ordinary
recipe executor and document validation path. The planner's CPU reference checks
do not constitute GPU execution.

`faces` names the final patch. Vertex outputs are `vertices.inserted` (surviving
new vertices), `vertices.moved` (surviving redistributed/collapse vertices whose
final position differs from the input, including redistributed new vertices), and
`vertices.pinned` (user pins plus protected boundary/discontinuity vertices).
`edges.patch` names all final patch edges and `edges.protected` names the unchanged
protected edges. Consume these revision-scoped named outputs or count-checked
program targets rather than generated numeric IDs. Clients must preserve u64 IDs
losslessly.

`build_with_report` returns `RemeshResult { plan, report }`;
`inspect_remesh` returns the same planning report without executing or publishing
its plan. `RemeshReport` records successful `splits`, `collapses`, distinct surviving
`moved_vertices`, passes performed in `iterations`, `protected_edges`,
`remaining_long_edges`, `remaining_short_edges`, `changed`, `converged` and
`budget_exhausted`. Remaining counts include protected edges. `converged` is true
only when **all final patch edge lengths** lie within the two thresholds; it is a
length criterion, not a smoothness or global mesh-quality guarantee.
`budget_exhausted` records reaching the successful topology-edit cap; it does not
imply convergence. A legal unchanged plan returns `changed: false`, with truthful
remaining counts and convergence. Iteration limits, fixed features, failed geometry
candidates and finite sampling can prevent the length target from being achieved.

An explicit `quality` value such as
`{"edge_flips":true,"curvature":{"min_target_length":0.05,"max_target_length":0.5,"max_normal_angle":0.15}}`
enables additional bounded stages. `edge_flips: true` considers unprotected shared
diagonals after collapse and before redistribution, in sorted endpoint order. A
candidate must be an oriented two-triangle disk with equal material/shading and
continuous UV0, UV1 and color fields, including optional-channel membership. Its
new diagonal must not already exist anywhere in the mesh and must satisfy the
current length thresholds. Both new triangles must agree with both original
oriented frames, and their local minimum interior angle must improve by more than
`1e-8` radians. Full structure, geometry and intersection validation still applies.
Each accepted flip consumes one topology edit from the same `max_edits` cap as
splits and collapses. Flips retain all vertex positions, corner samples and outer
disk edges exactly; both changed faces inherit the union of their ancestral faces.
They can change the sampled surface between vertices on a nonplanar disk.

The optional `curvature` settings derive a conservative material sizing field from
the **frozen selected reference triangles**. They require
`0 < min_target_length <= max_target_length <= 1e6` and `max_normal_angle` in
`[1e-4, pi/2]` radians. At each shared reference-triangle edge, the suggestion is
centroid spacing times `max_normal_angle` divided by normal angle, clamped to the
two length bounds. Planar neighborhoods use the maximum. One-ring vertex minima
and then triangle minima provide conservative support around a curved edge; each
remesh vertex samples only its selected projection-hit triangle. Boundary edges
of the reference domain have no inferred neighbor. Unselected reference faces
never contribute normals, spacing or sizing.

The effective target is the minimum of the carried uniform/authored target and
the curvature suggestion. Insertions and collapses carry endpoint-mean targets,
then may refine them at the projected position; redistribution can only refine
its carried target. Thus curvature never coarsens an authored value, including
values below `min_target_length`. The bounds constrain the curvature suggestion,
not the authored field. A target already refined in a curved neighborhood remains
refined when carried elsewhere. Normal variation is a sampled sizing heuristic;
`max_normal_angle` is not a certified surface-error or curvature bound. Existing
projection domains, coordinate audits, protection rules and resource caps apply.

When `quality` is present, `RemeshReport.quality` records `flips`,
`minimum_angle_before`, `minimum_angle_after` (radians over all patch triangles),
and final effective `target_lengths`. These angle measurements describe the whole
operation, which can also split, collapse and redistribute; only individual
accepted flips promise the stated local improvement. `converged` remains a length
criterion. A better minimum angle does not establish length convergence, and
length convergence does not establish global mesh quality. The quality report is
omitted when the policy is absent. Native checkpoints using the policy require
the `remesh_quality_v1` capability; earlier commands retain their existing replay
behavior.

This operation produces triangles. It does not create quad edge flow, infer loops,
solve poles, remesh an entire unselected component, fit an analytic surface, or
ensure that triangle interiors follow a curved reference between projected
vertices. Use the authored [retopology tools](character-retopology.md) for quad
construction and inspect the resulting sampled surface.

Focused CPU reference tests run from the workspace root:

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo test --release -p mesh-model --test character_remesh
```

See [agent recovery and transactions](agent-guide.md) and
[contributing checks](../CONTRIBUTING.md).

The retained remesh acceptance report (`artifacts/organic-character-tools/remesh-final/report.json`, archived)
records a frozen CLI run of curved split, collapse and redistribution fixtures on
both explicit CPU reference and actual Apple M5 Pro / Metal recipe execution.
Twelve mesh/prediction snapshots match across executors, including native reopen
and semantic continuation, and the three GLB pairs are byte-identical. Independent
projected-area, protected-edge, pinned-position and field checks pass. All three
fixtures truthfully remain unconverged under their fixed boundaries or edit cap.
The six GLB validation reports (`artifacts/organic-character-tools/remesh-final/glb-validation-summary.json`, archived)
have zero errors and zero warnings; each has three informational unused UV/tangent
notices. These are bounded correctness checks, with no performance claim.

The supplemental multipass report (`artifacts/organic-character-tools/remesh-multipass-final/report.json`, archived)
exercises three passes, 24 successful splits and 34 moved vertices on one curved
40-triangle patch, producing 88 triangles. The exact CPU/Metal meshes, prediction
and complete final ancestry maps match; all 40 source-face ancestries survive, with
up to four descendants per source face. Nineteen protected edges, 20 fixed vertices,
corner fields and projected area remain intact. The topology cap is reached with
58 long and 29 short edges remaining, so convergence is correctly false. Both
supplemental GLBs validate with zero errors and warnings.

## Reference reuse

Each remesh plan prepares the explicitly selected immutable reference once and
reuses its triangulation, normals and spatial index for projection and curvature
lookups. Hit queries and minimum-altitude placement audits share the same result.
The cache belongs to one operation; it cannot survive into a changed reference or
another document revision. Initial reference validation, selected-face restrictions,
canonical ambiguity, authored f64 placement checks and final mesh validation remain
unchanged. This accelerates CPU planning in either configured executor; it is not
a GPU remeshing implementation.
