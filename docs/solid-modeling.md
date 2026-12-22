# Loft, repetition, Booleans and subdivision

These are bounded modeling capabilities in the owned Rust polygon kernel. Optimization
remains paused. The default CLI executes GPU position recipes; profile/frame setup,
logical topology, Boolean clipping and final validation run on the CPU. No new GPU
performance or portability claim follows from this milestone.

## Loft

`Operation::Loft { sections, material }` appends a body from 2–32 explicitly placed
profiles. A `LoftSection` contains `profile`, `origin`, orthonormal `axis_u`/`axis_v`
and optional `seam_offsets`. Profiles can have named holes. Each section must have
identical ordered hole names and identical corner counts for corresponding rings.
Empty offsets mean zero; otherwise supply one valid cyclic corner offset per ring,
outer first. Offsets apply after profile winding normalization. There is no automatic
resampling or geometric correspondence inference.

Start/end caps retain their holes; corresponding edges produce logical quads with
stored triangulation diagonals. Reversing progression preserves the physical panel
diagonal. This is a sampled, piecewise planar surface, not a spline or bilinear patch.
Section origins must progress consistently through both endpoint frame planes.
Strong folds, global surface contact, invalid profiles and numerical loss reject.
Wall dimensions are defined at the sections; no constant thickness between sections
is promised. Section-relative frame evaluation error is bounded to `2e-6`; coordinates
outside the numerical audit range of `1e8` times section extent reject.

Face roles: `faces`, `start_cap`, `end_cap`, `outer_walls`, `hole_walls`,
`hole_walls.NAME`, and `surfaces.edge_i`. End cap UVs use profile coordinates;
side UVs use each corresponding edge and normalized cumulative section-origin distance.
New geometry has no fabricated source-face ancestry.

The program action uses `kind: "loft"`, `material`, and `sections`, each with
`outer`, `holes`, `origin`, `axis_u`, `axis_v`, and optional `seam_offsets`.
Profile dimensions and frame components accept bounded program scalars.

## Mirror and arrays

`Mirror`, `LinearArray`, and `RadialArray` operate on complete vertex-connected
components. Partial face selections reject. Mirror takes a plane `origin`, `normal`
and `keep_original`; reflection reverses winding and corresponding UV ordering so
outward solids remain outward. Existing declared quad diagonals retain their physical
meaning. Arrays take `count` in 1–16, including the original, plus a translation
`offset` or `axis_origin`, `axis_direction`, and `step_degrees` for radial copies.
Radial step magnitude is bounded to 3600 degrees.

Copies receive fresh IDs and source ancestry, with per-corner UVs, materials,
shading, seams and creases preserved. There is no implicit welding, joining, or solid
union. Global validation rejects surface crossings and contact; it is not a general
inside/outside classification of separate shells. Use an eligible Boolean operation
when a solid union is intended. Ordered f32 recipes are audited against f64 targets
within `1e-5` times the minimum selected source-edge length, with an additional
coordinate/edge scale limit of `1e8`.

Roles: `faces` includes retained originals, `copies` only new faces, and `instance_1`
through `instance_15` identify generated copies (the original is instance zero).
Program edits and named-selection operations expose the same fields except `faces`.

## Original convex-input Boolean contract

The newer [composable-solid operation](composable-solids.md) accepts validated concave
sources with convex cutters and introduces named edited-body program operands. The
legacy `Boolean` operation described here retains its original strict convex contract.

`Operation::Boolean { kind, operand }` replaces the current source mesh with union,
difference or intersection against a separately supplied operand mesh. Each input
must be a nonempty, closed, outward-oriented convex polyhedron with ordinary planar
faces. Declared quad surfaces reject, even if currently planar. This initial version
supports arbitrary eligible convex polyhedra, not just axis-aligned boxes.

The owned BSP clipping and plane classification use exact integers/rationals for
represented f32 input. Exact boundary conformity inserts shared T-junction points
before conversion to f32. Distinct exact vertices collapsing to the same f32 point
reject, and the reconstructed result must pass full topology and exact spatial
validation. Conservative rejection remains possible after reconstruction. These are
polygonal mesh Booleans, not exact CAD curves or surfaces.

Inputs are bounded to 256 vertices, faces and derived triangles per solid; output to
4096 polygons/vertices; intermediate fragments to 8192; polygon boundary corners to
64; rational size to 4096 bits; clipping/conformity work to 1,000,000 budgeted steps.
Existing validation rejects isolated vertices. Results may be
concave or contain an interior cavity; feeding such results into another Boolean is
currently unsupported because each new input must again satisfy convexity. Empty
results are supported. Arbitrary concave inputs, automatic quad remeshing and rounded
Boolean junctions remain future work.

Output roles: `faces`, `source_surfaces`, `operand_surfaces`, `cut_surfaces` (the latter
for difference). Source fragments retain source ancestry; operand fragments have no
source-document ancestry, even when numeric IDs happen to match. Face-local UVs
interpolate within clipping polygons; material and shading follow the originating
surface. Authored seam/crease flags survive exact edge subsegments; newly introduced
clipping edges default to zero crease. Discontinuous output UV charts mark seams.

The program action uses `kind: "boolean"`, `mode`, a primitive-constructor `operand`,
3×3 `matrix`, `offset`, and operand `material`. Primitive dimensions and affine inputs
accept program scalars. The operand is prepared in a CPU scratch mesh; the result uses
GPU literal construction. Nested Boolean/edit/loft operand actions reject. The low-level
operation can accept any supplied mesh satisfying the input contract.

## Catmull–Clark subdivision and support loops

`Subdivide { faces }` performs one Catmull–Clark pass on complete components. Each input
face must have one boundary (holes reject). Repeating explicit program steps requests
additional passes. The result consists of logical quads with persistent diagonals, original-corner
IDs, new edge/face-point IDs, and parent-face ancestry. Child quads prefer
`zero_two`; when it fails the valid-quad audit at the planned represented
positions, the planner tries `one_three`. If both fail, subdivision rejects.
Existing accepted preferred diagonals stay unchanged; fold, contact and full-mesh
validation still apply. The same diagonal policy applies to semi-sharp passes.
The CPU planner evaluates affine masks of at most 64 source terms using anchored
f64 arithmetic. Each target rounds to f32 once and must remain within `1e-5` times
the minimum selected source-edge length; the source coordinate/edge ratio is at
most `1e8`. The configured executor constructs literal position recipes from these
audited targets. This is CPU geometry planning with configured recipe publication,
not an execution fallback. Mesh, triangulation and full-validation budgets still apply.

Boundaries use hard-edge masks. Crease values must be exactly zero or one; fractional
semi-sharp creases reject. Two hard neighbors use the `3/4, 1/8, 1/8` vertex mask;
three or more hold the corner fixed; a single hard edge is a smooth dart. Hard edge
points are midpoints; ordinary interior edges include their adjacent face points.
Material, shading and face-local UV charts follow their parent faces, and edge seams
and binary creases propagate to descendants. UV interpolation is per parent face;
it is not a separate smooth face-varying subdivision scheme.

Use existing loop cuts and slides on planar control cages before subdivision to add
support loops. For already curved explicit-diagonal cages, use the opt-in
`curved_loop_cut_reprofile` and `curved_edge_slide` contracts described in
[quad editing](quad-and-hard-surface-modeling.md#curved-control-cage-editing-explicit-reprofile);
these explicitly change the represented interior rather than preserving its old
triangles. Set smooth face shading when smooth rendered normals are desired.
Legacy topology edits that require planar faces can reject the resulting declared
quad surfaces. This is finite refinement, not exact limit-surface evaluation, adaptive
subdivision, or general quad remeshing. Roles are `faces` and `quads`.

## Document integration

All six operations participate in transactions, preview/commit, undo/redo, named
outputs, native persistence and typed parameterized programs. The `solid_tools_v1`
capability is required by relevant current programs, command history and deduplication
request records, including abandoned branches. Old checkpoints without these features
migrate. Regeneration gets fresh IDs; stable intent is expressed by named outputs and
count-checked queries. Invalid parameters or geometry reject atomically.

Native files retain the editable program and all logical metadata. OBJ and standalone
HTML viewers are derived exports. Explicit quad surfaces export their chosen triangles;
OBJ is not a lossless substitute for native construction history.

## Acceptance workflows

- [`artifacts/loft-duct/`](../artifacts/loft-duct/): three-section hollow rectangular
  duct, independent straight tapered volume, bent/twisted smaller outlet regeneration,
  named bore materials, invalid frame/hole/progression edits, native reopen and OBJ checks.
- [`artifacts/repetition-subdivision/`](../artifacts/repetition-subdivision/): mirrored
  six-block linear pattern, four-block radial pattern, contact rejection, a support
  loop followed by subdivision, parameter changes and editable native recovery.
- `artifacts/solid-booleans/` (`artifacts/solid-booleans`, archived): pocket, interior cavity,
  union, intersection and non-box convex examples, independent volume checks and
  native/OBJ/HTML exports.

Each directory contains a Python JSONL protocol driver; drivers use the built release
CLI with its default actual GPU backend and retain command/response logs. They refuse
to overwrite completed attempts. Model tests additionally check independent masks,
signed volumes, exact contact rejection, lineage and attribute propagation. CLI tests
exercise the public protocol; CPU reference tests are explicitly labeled.

Recorded validation on Apple M5 Pro / Metal: **259 passed, 0 failed, 1 ignored**
(pre-existing manual Metal diagnostic), strict workspace all-target Clippy, formatting
and release build passed. All three recorded GPU drivers passed; the duct driver
issued 62 requests with four intentional rejections, and repetition/subdivision issued
43 with three intentional rejections. Fixed-view browser review covered the open duct,
Boolean pocket, mirrored linear/radial patterns and 40-quad subdivided cage.
See verification report (`artifacts/solid-modeling-verification/report.json`, archived),
workspace log (`artifacts/solid-modeling-verification/workspace-tests.log`, archived), and the
workflow reports. An initial CLI capabilities macro compile failure is retained;
factoring the JSON limits object resolved it before the successful complete suite.
