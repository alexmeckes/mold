# Sampled branch networks

`branch_network` appends one capped, connected Y solid with a genuinely shared
junction. Discover the exact request with `describe_operation`. This bounded
constructor supports one three-arm junction, planar multi-station centerlines
and polygonal circular sections. It does not infer botanical growth, join
arbitrary existing tubes, or produce a general recursive branch graph.
Optimization remains paused.

## Authored controls

`BranchNetworkParams` contains `junction: [x,y,z]`, positive
`junction_radius`, `radial_segments`, `collar_segments`, three `arms`, and a
material. Each arm contains 2–32 `stations`, each with a world `[x,z]` `center`
and positive `radius`. All stations lie on the plane Y = junction.y. Arm zero
is the trunk; arms one and two are branches. Use an ordinary assembly transform
for other construction planes.

`radial_segments` is an even integer from 4 through 16; eight is a useful
starting point. Every station uses that same polygonal section and deterministic
corner correspondence. `collar_segments` is 1–8. A station is an authored sample,
not a cubic control point: successive rings are connected by triangulated linear
panels. Additional stations permit bends and changing positive radii (including a widening trunk root), without promising a
smooth or analytic swept surface.

Each first station has radius exactly equal to `junction_radius`, and lies at
least twice that radius from the junction. The first-to-second span must point
exactly radially away from the junction; a nearly radial span is rejected rather
than projected or snapped. Subsequent nonzero centerline segments may bend, but
successive segment directions must have positive dot product. The three initial
rays must enclose three distinct angular sectors, each strictly below 180 degrees.
These conditions alone do not establish surface validity: intersection and
precision audits can still reject a candidate.

## Shared junction and closure

Two common poles lie at junction ± radius along Y. Three sampled semicircular
seams connect these poles, bulging toward the angular bisectors between neighboring
arm rays. Each arm's central ring contains two neighboring half-seams. Adjacent
collars reference the same seam vertex and edge IDs with opposite orientations.
The rings interpolate to each arm's first circular port, then continue along its
authored station sequence. Every end is capped with a triangle fan. Thus the
junction is one pair-of-pants surface, with three outer caps making one closed
solid; it is not three independent intersecting cylinders.

The station tangent uses the first radial span, the final span at an end, and
the neighboring-station chord at intermediate samples. A ring starts in positive
Y; its second direction is the counterclockwise perpendicular to its tangent in
XZ. The final trunk root ring therefore supports explicit count-checked alignment
with a separately authored root flare, without claiming that assembly contact
fuses two bodies.

Authored controls and ideal generated positions remain f64 until representation.
Both the authored and f32 surfaces undergo full intersection checks, including
nonadjacent contact and coplanar overlap. Every represented triangle must preserve
its authored orientation, and distinct generated vertices may not collapse to
one represented position. Collapsed features reject; no tolerance snapping or
control adjustment occurs. This operation certifies represented validity, not a
dimension-relative fidelity tolerance. An initial prototype borrowed an extrusion
operation's displacement bound; that unrelated bound is not part of this new
constructor's contract, and existing extrusion guards remain unchanged.
Generated edges must have exactly two opposite oriented incidences. The complete
result must also satisfy ordinary mesh validation.

## Roles, attributes and bounds

Face roles are `faces`, `trunk`, `branch_0`, `branch_1`, `junction`, `root`, and
`tips`. `root` is the cap on arm zero and `tips` contains the other two caps.
`junction` contains the three connecting collars, including their shared seams.
Vertex roles `arm_I.station_J` identify every authored ring. `root` and `tips`
vertex roles identify end rings; `junction_ends` identifies the two shared poles.
Edge roles `junction_seam_I` identify the three central half-seams in angular
order. Consume named, count-checked roles instead of generated numeric IDs.

Generated faces use the requested material. Collar and arm UV0 charts use radial
fraction and longitudinal station distance (collars use normalized distance).
Caps have explicit local fan UVs. Existing source positions, faces and attributes
remain unchanged; generated UV1/color channels and provenance are not invented.
The source budget is 8192 vertices and faces; the combined result is bounded by
16384 vertices and faces. Source/result surfaces may not touch or intersect.
This is an append operation, with no volumetric containment or Boolean union guarantee.

Topology and ideal geometry are planned on the CPU. Standard explicit recipes
construct geometry on the configured executor, followed by publication validation.
Reference execution is a diagnostic executor, not evidence of GPU execution.
