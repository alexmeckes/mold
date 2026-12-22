# Profiles following a curved source

Optimization remains paused. `surface_profile_network` constructs local profiled
runs, supported T/Y branches and closed profile circuits on an already curved
source patch. It projects the source into an authored directional chart, builds
the bounded extended profile there, then lifts every generated point onto the
original represented source and displaces it along an interpolated source normal.
The [curved shoulder example](examples/surface-profiles.jsonl) bends its source
**before** authoring a closed recessed border and a branching reinforcement with a
widened, tapered attachment arm. It then shells and subdivides the detailed cage.

Discover `surface_profile_network` with `describe_operation`; discover the complete
program and selection schemas with `schema`. Parameters have the form
`{profile: <extended profile parameters>, direction: [0,0,1],
max_normal_angle_degrees: 30, max_source_deviation: 0.25}`. `profile` contains the
`section` and `shoulder_spacing` fields described in
[extended profiles](extended-profiles.md). Named, count-checked face, graph-edge
and station-vertex targets resolve independently on regeneration. Keep f64 controls
and lossless u64 identifiers in clients; prior-revision references become stale.

Widths, taper distances and collar widths are measured in the base projected
chart before normal depth displacement. Normal displacement can change the final
projected footprint.
They are not geodesic distances along the source. Signed depth is measured along
the selected source's normal field: cross products of its represented triangles
accumulate at incident vertices, those vertex normals are normalized, and a
sample's barycentric normal is normalized again. This is a finite represented
surface construction, not an analytic offset or limit surface. `direction` must
produce a bounded, consistently oriented, single-valued patch. The normal-angle
bound rejects excessive source-triangle inclination; it does not restrict the
intentional steepness of generated profile walls. The independent physical
`max_source_deviation` bound limits the zero-depth remeshed source's departure
from the original represented surface along the normalized projection direction;
intentional profile depth is excluded. Its represented triangle overlay uses a
`1e-7` relative area tolerance for coverage, rather than an exact rational
coverage certificate. Adding source curvature can require a
larger explicit bound even when the generated cage remains valid.

The underlying extended topology, precision, source-field, patch, graph, station
and output budgets still apply. The fixture uses planar strips and explicit warped
quads, which retain the model's independent fold bounds. Closed circuits preserve
both source rims and the unselected island. Original source boundaries and
supported fields stay fixed. Source overlaps, folds, excessive slope/deviation,
unsupported graphs and unrepresentable small features reject atomically. The
contract is authoritative for exact limits and output roles. Native programs and
history require `surface_profile_networks_v1`. Downstream directional shell and
subdivision have their own independent budgets and represented-precision checks.
Scalar parameter ranges do not guarantee that every combination is geometrically
feasible. Prepare an edit before committing it; narrow collars, distant coordinates
or some end-control combinations can still fail the unchanged precision guards.

The example uses 64 explicitly triangulated quads on a regular 16-by-16 footprint.
Its X rows and the oblique central vertex are set to `z = curvature*x*x` before
detailing. Most source faces are planar cylindrical strips; quads incident to the
oblique central vertex are explicitly warped and retain their represented triangle
diagonal. Curvature starts at `1/128`; regeneration changes it to `1/64` together
with rib dimensions and end-pole placement. Binary-exact coordinates and
deliberately broad physical collars keep the existing f32 publication and
subdivision bounds meaningful. The recessed border occupies an annulus around the
central Y patch; both operations share a fixed rim in one connected sheet. The Y's
widened attachment arm has a local depth station and a finite tapered termination;
it does not imply arbitrary intersecting patches or unrestricted graph topology.

The recipe count-checks the 909-face authoring cage, within the directional shell's
independent 1,024-face source limit. The centered shell has 1,850 faces and the
finite subdivided finish has 7,400 faces. Directional thickness is paired separation
along the authored direction, including on sloping walls.

Run the already built CLI from the workspace root:

```sh
python3 scripts/verify_surface_profiles.py --mode both \
  --out artifacts/local/my-surface-profile-check
python3 scripts/verify_surface_profile_quality.py --mode reference \
  --out artifacts/local/my-surface-profile-quality
```

Both directories must be new. The acceptance driver explicitly selects CPU
reference and actual GPU executors and compares complete mesh fields and GLB bytes.
It separately checks oriented quad incidence, connectedness, Euler characteristic,
curvature before detailing, the exact original perimeter and retained island,
normal-depth witnesses against independently reconstructed source triangle normals,
shell volume and finite subdivision counts. Rejection compares the entire saved
native payload except the allocator watermark. Private preview/discard, replay,
undo/redo and ID-independent regeneration are checked separately.

Persist the authoring cage and the complete recipe JSONL together. Following the
[previous 64 MiB checkpoint lesson](extended-profiles.md), the finished shell and
subdivision are derived assets. The driver reopens baseline and changed cage
checkpoints, copies their saved parameter maps into the full recipe, and derives
the finish with `replace_program`; the derived baseline must match the recorded
finished geometry and GLB exactly. No native size bound is relaxed.

The quality driver compares two pole-control choices after one actual finite
Catmull–Clark pass on the same already curved source. It samples identical physical
regions in the same authored upper-arm frame against one fixed source-normal
Hermite fade, including floor, walls,
root and both shoulders. Mean, RMS and worst height/normal errors are reported,
with positive deltas retained as regressions. Extra rows or different pole controls
do not promise a generic improvement. These finite samples do not prove continuous
extrema, analytic tangent continuity, general retopology or a performance advantage.

The recorded curved shoulder verification (`artifacts/surface-profiles/verification.md`, archived)
includes complete CPU/Metal agreement, persistence checks, finite termination
quality measurements and the root visual review. Optimization remains paused.
