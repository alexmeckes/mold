# Openings and fitted panels verification

Three Sol 6.1 agents implemented isolated slices. The orchestrator integrated the
native capability chain, reviewed the geometry/attribute contracts, and exercised
the cosmetic receiver. Optimization remained paused.

## Accepted workflow

[Attempt02](verified/attempt02/report.json) passes with **488 vertices, 452 logical
faces, seven assembled parts and 940 triangles**. It combines a complete rounded
rectangular opening, two fitted curved panels, four projected fasteners, and a rail
beveled after UV1/color authoring with the explicit generated-chart policy.

Replay changes body length 5 to 5.4, depth 0.45 to 0.5, rim width 0.07 to 0.08, and
sampled panel clearance 0.04 to 0.05. GPU/reference maximum position difference is
`1.7881393432617188e-7` under the unchanged `2e-6` policy. UV0 and UV1 match exactly,
as do all remaining mesh fields. No GPU fallback is used.

The verifier checks closed parts, no authoring-mesh intersections, the open port,
all-face UV1/color presence, parameter failure atomicity, undo/redo, native reopening
and continued replay. A [reversed projection](verified/attempt02/projection-miss-proof.json)
reaches the fitted-panel geometry step, produces a projection-miss cause, and leaves
the published mesh and revision unchanged.

## Independent geometry and attribute evidence

[Default contacts](verified/attempt02/panel-proof-default.json) and
[resized contacts](verified/attempt02/panel-proof-resized.json) check 196 source
vertex contacts across the two panels and two variants. Read-only inspection leaves
the prefix document unchanged. Near/far coordinates map to actual output vertices;
front corner channels remain exact and target faces, geometry and channels remain
unchanged. Matching uses geometry/contact correspondence because replay intentionally
allocates fresh IDs.

The [independent distance audit](verified/attempt02/independent-distance-audit.json)
uses point/triangle and segment/segment closest features on the final meshes,
separately from the kernel's interval projection certificates. It checks every
panel skin and wall against its entire selected closed base, on both backends:

| Panel | Default minimum gap | Resized minimum gap | Required |
| --- | ---: | ---: | ---: |
| Side panel | 0.0338379742 | 0.0438341465 | 0.02 |
| Grip pad | 0.0358633594 | 0.0458499698 | 0.02 |

Each panel and base has 192 triangles. The independently measured minima lie within
the reported conservative bounds. These are distances between represented triangle
surfaces; there is no unsampled smooth-surface, solid-membership or removal-motion
claim.

The [opening audit](verified/attempt02/independent-rim-audit.json) independently
integrates oriented ring boundaries and polygonal aperture cross-sections. Signed
volume differs from the analytic sampled-profile result by at most `1.34e-7`; the
maximum circular cross-section radius error is below `6.53e-8`. All 20 shared miter
ring vertices are checked for each backend and variant.

[Chart checks](verified/attempt02/chart-proof-gpu-default.json) verify retained
receiver/rail UV1 against its independently evaluated projection, all 12 new rail
strip charts against their explicit UV0 charts, and generated rail colors against
one source chart. Kernel tests additionally cover varying within-face RGBA,
including alpha, discontinuous adjacent charts, seam descendants and mixed-channel
rejection.

## Export and visual review

The [binary export audit](verified/attempt02/independent-export-audit.json) checks
all 2,820 exported position/UV0/UV1/color tuples against source corners, material parameters,
triangle counts and normal/tangent frames. Both UV channels have no collapsed
exported triangles. This is not an overlap-free atlas or uniform-density claim.

[Khronos validation](verified/attempt02/receiver.glb.validation.json) reports **zero
errors and zero warnings**, with 25 informational notices. [Actual Godot 4.7 import](verified/godot-receiver/report.json)
passes all seven meshes, 940 triangles, transforms, bounds, material names, corner
channels and shading frames.

The orchestrator inspected [isometric](verified/attempt02/isometric.png),
[front](verified/attempt01/front.png) and [top](verified/attempt01/top.png) views of
actual GLB buffers. The [byte-identity proof](verified/attempt02/prior-export-identity.json)
connects the accepted output to the same asset imported into Godot and inspected
from all three views. The [viewer](verified/attempt02/receiver-viewer.html) uses
material-group colors for geometry inspection; it is not a PBR beauty render.
Separate assembled parts may overlap intentionally and are not Boolean-unioned.

## Source, API and review

The [full workspace suite](verified/source-checks/report.json) passes **504 tests,
zero failures and one existing ignored manual GPU diagnostic**. Strict workspace
Clippy and formatting pass, followed by five fitted-model tests and the real GPU
fitted-panel test on the final source. The [API audit](verified/schema-final2/report.json) covers
19 schemas, 58 operation contracts, 36 game contracts, 81 recorded/documented
requests and four new documented JSON examples. The [final source build replay](verified/attempt02/current-build/report.json)
recomputes the resized mesh exactly, regenerates matching default geometry/channels/edge
policies, and exports a byte-identical GLB after the lint-only iterator/conditional edits. The [prior forearm checkpoint](verified/legacy-reopen/report.json) loads
with its mesh unchanged and the new native capabilities added.

Independent review found that a projection-distance-relative rounding check could
accept a requested thickness of 0.04 as 0.0625 near coordinates of one million.
The final implementation audits all near/hit, far/hit and far/near coordinate
differences relative to `min(clearance, thickness)` and rejects uncertain precision;
the concrete case is retained as a regression test.

Attempt01 passed default geometry/export but its resized verifier compared fresh
prefix IDs to regenerated IDs. Attempt02 corrects that verifier assumption using
contact/geometry matching. Geometry tolerances and validators were not loosened.
Opening-rim corner joins remain miters, and arbitrary opening shapes or subdivided
bore neighborhoods remain unsupported. See the [contracts](../../docs/openings-fitted-panels.md).
