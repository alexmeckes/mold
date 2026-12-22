# Finishing authored surface paths

`surface_profile_paths_finished` extends the bounded [authored surface-path
construction](authored-surface-paths.md) with explicit interior rows and guides,
junction controls, ending profiles and shared boundary outlets. Discover the
operation with `describe_operation` before building requests. Optimization remains
paused: topology planning and publication validation run on the CPU, and the
configured executor constructs the recipe. Actual GPU execution requires an
adapter and never falls back to reference execution.

The direct operation uses
`{"kind":"surface_profile_paths_finished","parameters":{"faces":...,"params":...}}`.
A face-selection operation or program edit instead uses
`{"kind":"surface_profile_paths_finished","params":...}` and a separate named or
count-checked face target. Physical controls support Scalar program values with
f64 precision. Node indices and boundary-station indices are recipe-local, and
mesh entity references remain revision-scoped u64 values.

The parameters wrap the legacy path parameters as `base`:

```json
{
  "base": {"nodes": "...", "paths": "...", "section": "..."},
  "interior": null,
  "junction": null,
  "endings": [],
  "outlets": []
}
```

This fragment illustrates the wrapper shape; the strings are placeholders, so it
is not a runnable operation. An empty finishing wrapper preserves legacy geometry.
The [complete curved-panel example](examples/authored-path-finishing.jsonl) provides
an editable source, a concave border with a reinforcing branch, a recessed groove,
and derived directional shell and finite subdivision. In this example, the
`ending_tip` program parameter is a common width fraction: each endpoint scales
it by its own original half width to produce the physical `tip_width`.
`ending_depth` is the dimensionless depth fraction. The example
uses baseline physical ending length 1.6875; the acceptance parameter edit uses
1.40625, retaining dyadic stations on the original nine-unit incoming run.
The new example explicitly
authors all 25 source Y rows at their intended integer coordinates with
count-checked transforms before curvature. This corrects sub-microunit f32 grid
constructor placement differences (including the intended Y=2 rim station) so
outlet joins can be exact; it does not increase the welding tolerance. The legacy
example and its fixed physical quality targets remain unchanged. The integrated
recipe uses one explicit interior annulus plus its terminal quad fan so the full
cage has 1,024 quads, exactly the shell source-face ceiling with no remaining
face-budget margin; higher row counts remain
available within each operation's topology and resource bounds. The lower
border's floor collar is 0.1875, moving its flat floor support loop while keeping
the authored wall width, floor width and depth. The upper groove retains its
original 0.25 floor collar and original path and section dimensions. Save the authoring cage
alongside its full recipe; reopen the cage, restore the saved parameter map and
derive the finish. The native 64 MiB bound and the shell's independent 1,024-source-
face bound remain unchanged. Native recipes require `authored_path_finishing_v1`.

`interior` takes `rows`, a world-space `pole`, and optional guide controls. Each
guide selects a deterministic `boundary_station` and authors a world-space
`control`; the points are projected into the same directional chart as the paths.
Guides are quadratic controls: at row fraction `t = row/[2*(rows+1)]`, a
station follows `(1-t)^2*boundary + 2*t*(1-t)*control + t^2*pole`.
An omitted guide uses the boundary/pole midpoint. These rows occupy the outer half
of each guide curve; the remaining central disk uses the explicit terminal fan. Rows remain at zero profile
depth on the original represented source; the component of pole and control positions along the projection direction is ignored.
The positive coarse station order starts from the constructed inner-contour
origin. `vertices.interior_station_0`, `vertices.interior_station_1`, and subsequent
numbered semantic outputs expose each exact station, so clients need not infer
order from generated IDs or the sorted union `vertices.interior_stations`.
`vertices.interior_rows` and `vertices.interior_poles` expose the result.
The pole must lie strictly in the border's visibility kernel, and sampled guide
rows must remain nonfolding. Supported controls allow one through eight rows and
at most 64 coarse boundary stations and 64 distinct in-range station guides.
Structured radial rows remain bounded construction. A center pole can retain
high valence; adding quads or guides does not by itself guarantee uniform flow or
better subdivision quality.

`junction` takes physical chart `radius` and `support_spacing`, a chart
`pole_offset`, and two through eight finite `segments`. Nonstraight branch sectors receive
sampled tangent-circle transitions at each section band. Two support stations on the authored open branch use the physical
`support_spacing`; the first retains the junction section, while the second
restores the original interpolated incoming section. Existing border stations and
rounded turns remain in place. The neighboring border sections must equal the
junction section; unsupported varying border sections reject. The branch must
leave a supported run beyond the fillet. The pole offset is bounded to one quarter of the blend radius. Its two components
use the projection chart axes: normalize the authored direction to `n`, choose
the least-aligned global reference axis (ties prefer Y, then Z, then X), set
`chart_x = normalize(reference × n)` and `chart_y = n × chart_x`.
For direction `[0,0,1]`, these are world X and Y. This offset moves the pole
in the chart; source-normal profile depth is a separate control. Authored node,
guide and hard-pole positions remain world-space points.
`vertices.junction_support` and `vertices.junction_poles` expose those controls.
The incoming authored width, floor width and
depth remain the dimensional targets outside the blend. `endings` identify leaf
`node` indices and choose `style:"rounded"` or `style:"tapered"`, with physical
`length` and `tip_width`, dimensionless `depth_fraction`, and two through eight
finite `segments`.
Length controls both the inward transition distance from the authored leaf to the
original variable section and the outward outer-wall cap reach from that leaf.
Each sampled section is the original incoming linear section plus the tip's
section delta times `1-fade(distance/length)`. Rounded style uses cubic
`smoothstep`; tapered style uses linear fade. The rounded correction has zero
derivative at its ends; the complete section retains the original variable-section
slope outside that correction. A rounded request with two segments uses four
longitudinal fade intervals so its finite cubic samples differ from a two-interval
linear taper; cap contours have `2*segments` intervals. For two segments the normalized ellipse
samples are `(0,1)`, `(-sqrt(7)/4,3/4)`, `(-1,0)`,
`(-sqrt(7)/4,-3/4)`, `(0,-1)` in the inward-axis/transverse frame.
These intentionally nonuniform samples lie on the exact authored ellipse and
retain dyadic transverse latitudes. Three through eight segments use uniform
half-angle ellipse samples; none of these midpoint stations are chord averages. `tip_width` is a positive chart half width; floor
width retains the incoming floor/section ratio and must leave room for the
physical floor collar. Depth fraction is strictly positive and at most one.
Both use sampled half-ellipse cap contours. Their longitudinal semiaxis at the
outer wall is `length`; each other band uses `length + band_half_width - tip_width`.
The two styles differ in longitudinal section fade, and both retain a finite
nonzero tip section, without a collapsed pointed pole. Every generated section
must retain separated section widths and collars, with bounded depth of the
original sign. At most two leaf endings are supported; length must leave
more than 20 percent of the incoming expanded graph run, which an adjacent
rounded turn can shorten from the authored run. The innermost cap longitudinal
semiaxis must remain positive, and opposite ending extents on one original run
must not overlap.
`vertices.ending_tips` identifies the authored tip center stations.
`outlets` identify a
leaf `node` and a matching `tolerance` for the source boundary. Outlets participate
in the indexed sheet topology; a coincident separate cap is not a shared outlet.
One outlet may reach a straight actual source boundary with no unselected face
owner. Its two outer zero-depth collar joins must coincide exactly with existing
coarse perimeter stations; tolerance cannot move them or permit a loose weld.
Original join IDs remain exact. Original perimeter stations strictly inside that
physical mouth interval retire and are replaced by the indexed profiled mouth.
Retired mouth edges must be unmarked, and retired mouth vertices cannot touch
unselected faces, including at a vertex alone.
All other perimeter points and unselected exterior faces remain exact. Named
`vertices.outlet_joins`, `vertices.outlet_mouth` and `edges.outlet_mouth` expose
these connections. An endpoint cannot simultaneously be an ending and outlet.
Consult the discovered contract for exact supported geometry, resource limits,
station ordering and output roles.

All legacy source requirements still apply: a consistently oriented bounded quad
disk, supported fields, directional projection, representable offset sections and
finite f32 placement bounds. The selected interior is replaced. Use named outputs
instead of persisting generated interior IDs. Native replay and parameter edits
resolve semantic face targets again; parameter ranges alone cannot guarantee a
valid combined footprint. Invalid guide placement, overlapping controls,
unsupported outlets and exhausted resource or precision bounds reject atomically.

Run acceptance against an already built, frozen release CLI, from the workspace
root, into a new ignored directory:

```sh
python3 scripts/verify_authored_path_finishing.py --mode reference --probe \
  --out artifacts/local/my-path-finishing-probe
python3 scripts/verify_authored_path_finishing.py --mode both \
  --out artifacts/local/my-path-finishing
python3 -m unittest discover -s scripts -p test_authored_path_finishing.py
```

The focused downstream probe evaluates both baseline and changed full recipes
before retaining acceptance evidence. The paired workflow checks complete meshes
and GLB bytes on explicit CPU reference and actual GPU execution. Independent
oracles inspect oriented manifold topology, exact exterior geometry and fields,
source curvature and authored section witnesses. Native preview/discard, replay,
undo/redo, failed-edit payload preservation and cage reopen/derive remain explicit.

Finite quality comparisons retain the original five physical XY grids, with the
same legacy represented-cage target before and after finishing. Additional
independent straight-section, analytic local constant-section T-blend, authored
ending fade/ellipse and zero-depth interior targets use the original
represented source triangles and normal field. Reports retain every mean, RMS and
worst height and normal deviation, including regressions. There is no alignment,
region shrinkage or uncovered-sample removal. The additional ending regions and
continuous authored targets are frozen from the baseline recipe for all variants;
they supplement the unchanged original five regions. These finite measurements do not
establish continuous extrema, analytic fillets, tangent continuity, limit-surface
quality, geodesic accuracy or a performance advantage.

The retained verification report (`artifacts/authored-path-finishing/verification.md`, archived)
records the frozen inputs, actual executors, complete comparison and quality
regressions for this milestone.
