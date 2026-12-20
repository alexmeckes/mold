# Profile correspondence and rail-guided surfaces

Four bounded constructors extend [named profiles](reusable-curves-profiles.md)
and [sampled paths](path-shaping.md): explicit profile transitions, path-placed
lofts, two-rail sheets and open-section sweeps. Optimization remains paused.
Discover request shapes with `describe_operation` or `schema`; direct operations
and named-resource program actions have separate schemas.

## Immutable section resources

`resample_profile` is a program definition referencing an earlier local
`define_profile`. Its `outer` contains `edge_intervals` and `seam_offset`; each
entry in `holes` names a source hole and supplies its own `sampling` with those
fields. Name every source hole exactly once. Each authored edge, including the
closing edge, has an explicit positive interval count. Every authored corner
survives exactly in the f64 sampled report. Interior edge samples are linear;
there is no automatic corner matching, smoothing or adaptive sampling.

Loops contain 3–64 authored corners and at most 64 sampled points; individual
edge interval counts are 1–64. Profiles contain at most 16 uniquely named holes.
The outer loop is normalized counterclockwise and holes clockwise before each
sampled loop is rotated left by its `seam_offset`. The offset must be smaller
than that loop's sampled count. Named holes are sorted for correspondence.
Matching profiles require equal sampled counts for the outer boundary and every
matching hole, even when their source counts differ. For example, an eight-point
circle with one interval per edge can match a four-corner rectangle with two
intervals per edge. The author must align their seams explicitly.

The source definition is immutable. Resampling references a `define_profile`
directly; it does not chain through another resampling definition. Authored and
sampled f64 boundaries must be simple, have nonzero area, and contain disjoint,
strictly interior holes. Crossing, touching and collapsed edges reject.
Ordinary f32 conversion and represented profile validity are checked separately.

All existing authored profile shape forms are sampled in f64 for these resources,
including circles, regular polygons, slots and rounded rectangles. This differs
from obtaining a legacy represented profile and widening its f32 samples to f64.
A newly sampled circle need not have bitwise-identical vertices to the legacy
circle constructor. Do not pre-round Scalars to force agreement.

`define_open_section` stores 2–64 explicit f64 Scalar `[x,y]` points. It describes
an open chain, with no repeated closing endpoint. Authored and independently
lowered chains must pass the sampled-path collapse, reversal and intersection
guards; nonzero values that underflow at the ordinary boundary reject. Its
coordinates have different meanings in the two consumers below.

Definitions publish no mesh entities. References must name earlier definitions
in the same program or isolated body scope; bodies cannot capture outer
resources. Missing, forward and wrong-kind references reject. Unused definitions
also validate. Existing sampled-path dependency depth and 4096-visit work bounds
remain in force; no consumer silently reduces a resource's resolution.

## Closed transitions and path lofts

The direct `profile_transition` operation takes 2–32 explicit f64 sections, each
with a correspondence profile, `origin`, `axis_u` and `axis_v`. Axes must be
orthonormal within 1e-10. The program action `profile_transition_resources` uses
named resampling resources in otherwise equivalent sections. Both construct a
capped loft through matched outer and hole loops. Consecutive sections must
progress consistently through their oriented planes; invalid folds reject.

The direct `path_loft` takes `params.path`, `initial_up` and 2–32 `stations`.
Each station specifies a physical chord `distance`, `rotation_degrees` and
correspondence profile. The program action `path_loft_resources` names an earlier
sampled path and named resampling resource at every station. Distances must
strictly increase within the sampled path's length; they need not include its
endpoints. Rotation is bounded to +/-3600 degrees. Paths contain 2–513 points.

Path lofts project the initial up direction onto the first segment's normal
plane as local Y and transport it by minimal rotations. Local X is Y crossed
with the path tangent. Positive profile rotation turns local X toward local Y.
At an exact interior path knot, the outgoing segment frame is used; the last
endpoint uses its incoming segment frame. This differs from path inspection's
incoming-knot tangent and the averaged ring tangents of sheet sweeps. No fallback
axis repairs parallel up vectors or reversing paths.

These constructors retain the loft output roles: `faces`, `start_cap`, `end_cap`,
`outer_walls`, `hole_walls`, numbered edge surfaces (`surfaces.edge_I`) and named-hole surfaces
(`hole_walls.NAME`).
Discover the authoritative output-role spellings before naming downstream targets.

## Open sheets

`two_rail_sweep` takes two explicit sampled rails, 2–64 `stations` of matched
physical `[left_distance,right_distance]` pairs, and an open `section`.
`two_rail_sweep_resources` names two earlier sampled paths and an open-section
resource. Each input rail contains 2–513 points. Both distance columns must
strictly increase within their respective rails; correspondence is explicit,
with no nearest-point matching or normalized-length substitution.

Here a section point is `[width_fraction,normal_height]`: fractions strictly
increase from the exact endpoint `[0,0]` to `[1,0]`. Heights are physical model
units. Each row interpolates across the two sampled rail positions and adds the
height along the unit normal `across × progress`. Progress averages the two
rails' sampled row tangents, using averaged neighboring chord tangents internally.
Opposed rail progress, collapsed widths and crossing or inverted frames reject.
For +X across and +Y progress, positive height is +Z.

`open_section_sweep` takes a 2–64 point sampled `path`, a physical local X/Y
`section`, and `initial_up`. `open_section_sweep_resources` names a sampled path
and open section. Projected up defines initial local Y; local X is Y crossed with
the tangent. Frames use averaged chord tangents at interior stations and minimal
rotation transport. Section coordinates stay in physical units. Parallel up,
collapsed or reversing frames reject.

Both sheets remain uncapped and open across the section; they add two explicit
triangles per grid cell. They generate normalized grid UV0 and the requested
material while preserving existing source topology and attributes. Face roles
are `faces` and `surface`; vertex and edge roles are `left`, `right`, `start` and
`end`. These describe section endpoints and first/last rows, including for an
open-section sweep. Cells must pass authored fold and represented-mesh validity
guards. Local checks are not a general global collision or self-intersection proof.

## Precision, execution and recovery

Authored Scalar arithmetic, source coordinates and distance domains remain f64.
The ordinary mesh boundary remains f32 with explicit precision rejection. Sheet
placement uses the smallest neighboring physical grid spacing; transition
placement uses each loop's extent. Coordinate range is bounded to 1e8 times that
scale and placement error to 2e-6 times that scale. Nonzero coordinate underflow
rejects. Topology, existing triangle budgets and the 100000 vertex/face budget
remain enforced. Rejection never rounds a source, loosens a target or changes the
requested resolution to make a model fit.

`inspect_program_profile` takes a complete `program` and `name`. It accepts raw
profile definitions or resampling definitions and returns `report.source` plus
`report.loops` containing f64 points and names (the outer loop has an empty name).
A raw definition uses one interval per edge and seam zero. `inspect_program_open_section`
returns its f64 point list in `report`. Both validate the complete program,
report `published:false` and `executor:"cpu_diagnostic"`, and leave the document
unchanged. They do not certify GPU execution or analytic surface quality.

CPU code plans correspondence, frames, topology and geometric guards. The
configured executor constructs position recipes, followed by publication
validation. GPU execution has no silent CPU fallback. Native usage requires
`rail_guided_surfaces_v1`, including definitions, operation history and replay
ledgers. Existing atomic regeneration, revision guards, previews, undo/redo and
full/current-state checkpoint rules apply.

## Widening canopy fixture

The [program fixture](examples/rail-guided-surfaces/program.json) composes a
widening two-rail roof sheet, open rail-following gutters and a separate closed
support that transitions from a sampled circle to a rectangle along a path.
Width, rail curvature, roof arch, gutter section and support profile dimensions
are editable controls. The roof's final matched physical distance is 6 on each
rail; each gutter follows its full authored rail, whose length can exceed 6.
These are deliberate distinct domains, so the gutter endpoints need not coincide
with the roof's final row.

The [driver](../scripts/verify_rail_guided_surfaces.py) checks baseline and changed
controls against independent f64 positions, represented
sheet areas, open boundary topology and closed support volume, alongside recovery
and configured-executor comparisons. Run it with a fresh output directory:

```sh
python3 scripts/verify_rail_guided_surfaces.py --mode both --out artifacts/local/my-canopy
```

The fixture contains separate assembly components. It does not establish welded
contact, collision clearance, structural behavior, analytic continuity or a
production closed roof shell.

## Recorded acceptance

The retained verification (`artifacts/rail-guided-surfaces/README.md`, archived) and
paired workflow summary (`artifacts/rail-guided-surfaces/workflow/summary.json`, archived)
record passing baseline and changed controls on explicit CPU reference and actual
Apple M5 Pro / Metal. Meshes, IDs, assemblies and GLB bytes agree exactly across
executors. Maximum vertex error is 3.662109378410605e-6 under the frozen 2e-5
bound; maximum sheet-area error is 5.608142558788387e-6 under 0.0002; maximum
closed-volume error is 1.4327228315957896e-6 under 2e-5. The support cap-centroid
anchor error is at most 1.433978208874639e-6. Each open sheet has one boundary
loop; the support remains closed. The unrelated component retains exact geometry,
connectivity and attributes under fresh allocation IDs.

The workflow records read-only path inspection, private preview/commit,
recipe replacement with changed controls, live replay and undo/redo, current-state native recovery
with retired-request rejection, and five-part GLB export. A post-run audit
verifies all 956 frozen source hashes and the executable hash. Focused checks pass:
13 model tests (8 transition/path-loft and 5 rail), 25 document tests, 134 native
tests, 20 CLI tests, one schema test and two GPU-crate tests (one explicit
reference and one actual Metal, both exercising `SetParameters`). Quick integration passes formatting, strict
workspace Clippy, release build, reference smoke and 325 Python tests.

Visual review was unavailable because local browser use is disabled in Work
settings; no visual acceptance is claimed. The full workspace runtime suite was
not rerun. No performance result is claimed; optimization remains paused.
